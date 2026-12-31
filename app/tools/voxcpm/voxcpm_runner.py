# -*- coding: utf-8 -*-
"""VoxCPM2 local voice worker, low-memory edition.

The stock `VoxCPM.from_pretrained` builds the model on CPU in anonymous RAM
(~5 GB peak for VoxCPM2) and then copies the checkpoint into it. On a 16 GB
laptop that fails when the browser is open. This loader builds the modules on
the `meta` device, then assigns memory-mapped checkpoint tensors directly
(`load_state_dict(assign=True)`) so the 4.6 GB of weights stay file-backed and
reclaimable by Windows.

Modes:
    voxcpm_runner.py --check
    voxcpm_runner.py --say "Bonjour" --out bonjour.wav [--control "..."] [--ref ref.wav]
    voxcpm_runner.py --serve          (JSON lines on stdin, one answer per line)

Imprimable en JSON sur stdout pour le worker Rust.
"""
from __future__ import annotations

import argparse
import json
import os
import sys
import threading
import time
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_MODEL_DIR = os.path.join(HERE, "models", "VoxCPM2")
DEFAULT_MAX_LEN = 1400


def rss_mb() -> float:
    try:
        import psutil

        return psutil.Process().memory_info().rss / (1024 * 1024)
    except Exception:
        return 0.0


def trim_silence(samples, rate, threshold=0.003, keep_ms=60):
    """Coupe le silence trop long en tête et en queue, sans toucher au souffle utile."""
    import numpy as np

    if samples.size == 0:
        return samples
    idx = np.flatnonzero(np.abs(samples) >= threshold)
    if idx.size == 0:
        return samples
    keep = int(rate * keep_ms / 1000)
    start = max(0, int(idx[0]) - keep)
    end = min(samples.size, int(idx[-1]) + keep)
    return samples[start:end]


def write_wav(path, samples, rate):
    import numpy as np

    pcm = np.clip(samples, -1.0, 1.0)
    pcm = (pcm * 32767.0).astype("<i2")
    with wave.open(path, "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(int(rate))
        handle.writeframes(pcm.tobytes())


def map_safetensors(path):
    """Vue mmap en lecture seule des tenseurs safetensors, zéro copie.

    `safetensors.torch.load_file` recopie chaque tenseur dans un buffer
    anonyme (4,6 Go pour VoxCPM2) ; ici on ne crée que des vues numpy/torch
    sur le fichier mappé, que Windows peut libérer sous pression.
    """
    import json as _json
    import mmap as _mmap
    import struct

    import numpy as np
    import torch

    handle = open(path, "rb")
    size = os.fstat(handle.fileno()).st_size
    header_len = struct.unpack("<Q", handle.read(8))[0]
    header = _json.loads(handle.read(header_len))
    base = 8 + header_len
    mapping = _mmap.mmap(handle.fileno(), 0, access=_mmap.ACCESS_READ)
    dtypes = {
        "BF16": (np.uint16, torch.bfloat16),
        "F16": (np.uint16, torch.float16),
        "F32": (np.float32, torch.float32),
        "F64": (np.float64, torch.float64),
        "I32": (np.int32, torch.int32),
        "I64": (np.int64, torch.int64),
        "I16": (np.int16, torch.int16),
        "I8": (np.int8, torch.int8),
        "U8": (np.uint8, torch.uint8),
        "BOOL": (np.bool_, torch.bool),
    }
    tensors = {}
    for name, info in header.items():
        if name == "__metadata__":
            continue
        np_dtype, torch_dtype = dtypes[info["dtype"]]
        start, end = info["data_offsets"]
        count = (end - start) // np.dtype(np_dtype).itemsize
        array = np.frombuffer(mapping, dtype=np_dtype, count=count, offset=base + start)
        view = torch.from_numpy(array).view(torch_dtype).reshape(info["shape"])
        tensors[name] = view
    return mapping, tensors, size


def load_model(model_dir=DEFAULT_MODEL_DIR, max_len=DEFAULT_MAX_LEN, threads=None):
    """Charge VoxCPM2 en mémoire virtuelle mappée (poids en lecture seule)."""
    import warnings

    import torch
    from accelerate import init_empty_weights
    from transformers import LlamaTokenizerFast
    from voxcpm.core import VoxCPM
    from voxcpm.model.voxcpm2 import VoxCPM2Model, VoxCPMConfig
    from voxcpm.model.utils import get_dtype, mask_multichar_chinese_tokens
    from voxcpm.modules.audiovae import AudioVAEV2

    if threads:
        torch.set_num_threads(int(threads))
    started = time.perf_counter()
    with open(os.path.join(model_dir, "config.json"), "r", encoding="utf-8") as handle:
        config = VoxCPMConfig.model_validate_json(handle.read())
    config.max_length = int(max_len)
    config.device = "cpu"
    tokenizer = LlamaTokenizerFast.from_pretrained(model_dir)

    with init_empty_weights(include_buffers=False):
        audio_vae = AudioVAEV2(config=config.audio_vae_config)
        model = VoxCPM2Model(config, tokenizer, audio_vae, None, device="cpu")

    print(
        json.dumps({"stage": "allocated_meta", "rss_mb": round(rss_mb()), "t": round(time.perf_counter() - started, 1)}),
        file=sys.stderr,
        flush=True,
    )

    t0 = time.perf_counter()
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        mapping, state, ckpt_bytes = map_safetensors(os.path.join(model_dir, "model.safetensors"))
    vae_path = os.path.join(model_dir, "audiovae.pth")
    checkpoint = torch.load(vae_path, map_location="cpu", weights_only=True, mmap=True)
    vae_state = checkpoint.get("state_dict", checkpoint)
    for key, value in vae_state.items():
        state[f"audio_vae.{key}"] = value
    del checkpoint, vae_state
    print(
        json.dumps({"stage": "mapped", "rss_mb": round(rss_mb()), "t": round(time.perf_counter() - t0, 1)}),
        file=sys.stderr,
        flush=True,
    )

    result = model.load_state_dict(state, strict=False, assign=True)
    missing = [key for key in result.missing_keys if "lora" not in key.lower()]
    unexpected = list(result.unexpected_keys)
    del state
    if missing:
        raise RuntimeError("poids manquants dans le checkpoint: " + ", ".join(missing[:8]))

    # Le VAE est chargé en float32 dans le checkpoint : .to() ne copie rien.
    model.audio_vae = model.audio_vae.to(torch.float32)
    for name, module in (("base_lm", model.base_lm), ("residual_lm", model.residual_lm)):
        module.setup_cache(1, int(max_len), "cpu", get_dtype(config.dtype))

    meta = [n for n, p in model.named_parameters() if p.is_meta] + [
        n for n, b in model.named_buffers() if b.is_meta
    ]
    if meta:
        raise RuntimeError("tensiles restés sur meta: " + ", ".join(meta[:8]))
    model.eval()

    pipe = object.__new__(VoxCPM)
    pipe.tts_model = model
    pipe.text_normalizer = None
    pipe.denoiser = None
    pipe.voxcpm_model_path = model_dir
    print(
        json.dumps(
            {
                "stage": "loaded",
                "rss_mb": round(rss_mb()),
                "t": round(time.perf_counter() - started, 1),
                "unexpected": len(unexpected),
                "sample_rate": int(model.sample_rate),
                "dtype": config.dtype,
            }
        ),
        file=sys.stderr,
        flush=True,
    )
    return pipe


def synthesize(pipe, text, out, control=None, ref=None, prompt_wav=None, prompt_text=None,
               cfg=2.0, steps=10, max_len=4096, seed=None):
    import numpy as np
    import torch

    if seed is not None:
        torch.manual_seed(int(seed))
    final = (f"({control.strip()}){text}" if control and control.strip() else text)
    started = time.perf_counter()
    with torch.inference_mode():
        wav = pipe.generate(
            text=final,
            reference_wav_path=ref,
            prompt_wav_path=prompt_wav,
            prompt_text=prompt_text,
            cfg_value=cfg,
            inference_timesteps=steps,
            max_len=max_len,
            normalize=False,
            denoise=False,
            retry_badcase=True,
        )
    elapsed = time.perf_counter() - started
    wav = np.asarray(wav, dtype=np.float32).reshape(-1)
    raw_seconds = wav.size / float(pipe.tts_model.sample_rate)
    trimmed = trim_silence(wav, pipe.tts_model.sample_rate)
    trimmed_seconds = trimmed.size / float(pipe.tts_model.sample_rate)
    write_wav(out, trimmed, pipe.tts_model.sample_rate)
    return {
        "ok": True,
        "out": out,
        # Durée réellement écrite dans le WAV (silences de tête et de queue rognés).
        "seconds": round(trimmed_seconds, 2),
        "raw_seconds": round(raw_seconds, 2),
        "trimmed_seconds": round(trimmed_seconds, 2),
        "synth_seconds": round(elapsed, 1),
        "synth_ms": int(elapsed * 1000),
        "rss_mb": round(rss_mb()),
        "sample_rate": int(pipe.tts_model.sample_rate),
        "text": final,
    }


def main(argv=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("--model-dir", default=DEFAULT_MODEL_DIR)
    parser.add_argument("--max-len", type=int, default=DEFAULT_MAX_LEN)
    parser.add_argument("--threads", type=int, default=None)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--say", default=None)
    parser.add_argument("--out", default=None)
    parser.add_argument("--control", default=None)
    parser.add_argument("--ref", default=None)
    parser.add_argument("--prompt-wav", default=None)
    parser.add_argument("--prompt-text", default=None)
    parser.add_argument("--cfg", type=float, default=2.0)
    parser.add_argument("--steps", type=int, default=10)
    parser.add_argument("--gen-max-len", type=int, default=4096)
    parser.add_argument("--seed", type=int, default=None)
    parser.add_argument("--serve", action="store_true")
    args = parser.parse_args(argv)

    t0 = time.perf_counter()
    try:
        pipe = load_model(args.model_dir, args.max_len, args.threads)
    except Exception as error:  # noqa: BLE001
        print(json.dumps({"ok": False, "stage": "load", "error": f"{type(error).__name__}: {error}"}, ensure_ascii=False))
        return 2

    if args.check:
        print(
            json.dumps(
                {
                    "ok": True,
                    "loaded": True,
                    "load_seconds": round(time.perf_counter() - t0, 1),
                    "rss_mb": round(rss_mb()),
                    "sample_rate": int(pipe.tts_model.sample_rate),
                },
                ensure_ascii=False,
            )
        )
        return 0

    if args.say:
        if not args.out:
            print(json.dumps({"ok": False, "error": "--out est requis avec --say"}))
            return 2
        try:
            result = synthesize(
                pipe, args.say, args.out, args.control, args.ref, args.prompt_wav, args.prompt_text,
                args.cfg, args.steps, args.gen_max_len, args.seed,
            )
        except Exception as error:  # noqa: BLE001
            import traceback

            traceback.print_exc()
            print(json.dumps({"ok": False, "stage": "synth", "error": f"{type(error).__name__}: {error}"}, ensure_ascii=False))
            return 1
        print(json.dumps(result, ensure_ascii=False))
        return 0

    if args.serve:
        # Une synthèse à la fois ; le worker Rust envoie une ligne et attend la réponse.
        ready = {
            "ok": True,
            "ready": True,
            "voices": [],
            "sample_rate": int(pipe.tts_model.sample_rate),
            "load_ms": int((time.perf_counter() - t0) * 1000),
            "load_seconds": round(time.perf_counter() - t0, 1),
        }
        print(json.dumps(ready), flush=True)
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                request = json.loads(line)
            except Exception as error:  # noqa: BLE001
                print(json.dumps({"ok": False, "error": f"Requête illisible : {error}"}), flush=True)
                continue
            if request.get("cmd") == "quit":
                break
            if request.get("cmd", "say") != "say":
                print(json.dumps({"ok": False, "error": "Commande inconnue"}), flush=True)
                continue
            try:
                result = synthesize(
                    pipe,
                    request.get("text", ""),
                    request["out"],
                    request.get("control") or request.get("voice") or None,
                    request.get("reference") or request.get("ref"),
                    request.get("prompt_wav"),
                    request.get("prompt_text"),
                    float(request.get("cfg", 2.0)),
                    int(request.get("steps", 10)),
                    max(64, min(int(request.get("max_len", 512)), int(args.max_len))),
                    request.get("seed"),
                )
                result["voice"] = request.get("control") or request.get("voice") or ""
            except Exception as error:  # noqa: BLE001
                import traceback

                traceback.print_exc()
                result = {"ok": False, "error": f"{type(error).__name__}: {error}"}
            print(json.dumps(result, ensure_ascii=False), flush=True)
        return 0

    parser.print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
