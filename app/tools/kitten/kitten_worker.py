# -*- coding: utf-8 -*-
"""KittenTTS 2 (nano ou mini, ONNX int8) — worker JSON lines sur stdin/stdout.

Lancé avec le Python du venv Kitten (app/tools/kitten/venv). Le cache Hugging Face
reste dans app/tools/kitten/hf-cache : seuls les fichiers français sont téléchargés.
"""
import argparse
import json
import os
import sys
import time
import wave

HERE = os.path.dirname(os.path.abspath(__file__))


def write_wav(path, samples, rate):
    import numpy as np

    pcm = np.clip(np.asarray(samples, dtype=np.float32), -1.0, 1.0)
    pcm = (pcm * 32767.0).astype("<i2")
    with wave.open(path, "wb") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(int(rate))
        handle.writeframes(pcm.tobytes())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", choices=["nano", "mini"], default="nano")
    args = parser.parse_args()
    os.environ.setdefault("HF_HOME", os.path.join(HERE, "hf-cache"))
    os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
    started = time.perf_counter()
    try:
        from kittenml import KittenTTS

        model = KittenTTS("KittenML/kitten-tts-2-" + args.model)
    except Exception as error:
        print(
            json.dumps(
                {
                    "ok": False,
                    "error": f"KittenTTS 2 {args.model} indisponible : {type(error).__name__}: {error}",
                }
            ),
            flush=True,
        )
        return 2
    load_ms = int((time.perf_counter() - started) * 1000)
    raw = model.available_voices.get("fr") or []
    voices = []
    for item in raw:
        if isinstance(item, dict):
            voices.append(str(item.get("name", "")))
        else:
            voices.append(str(item))
    voices = [voice for voice in voices if voice]
    rate = int(model.sample_rate)
    print(
        json.dumps(
            {
                "ok": True,
                "ready": True,
                "voices": voices,
                "sample_rate": rate,
                "load_ms": load_ms,
            }
        ),
        flush=True,
    )
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except Exception as error:
            print(json.dumps({"ok": False, "error": f"Requête illisible : {error}"}), flush=True)
            continue
        command = request.get("cmd", "say")
        if command == "quit":
            break
        if command != "say":
            print(json.dumps({"ok": False, "error": f"Commande inconnue : {command}"}), flush=True)
            continue
        text = (request.get("text") or "").strip()
        out = request.get("out") or ""
        if not text or not out:
            print(json.dumps({"ok": False, "error": "Texte ou fichier de sortie manquant."}), flush=True)
            continue
        try:
            voice = (request.get("voice") or "").strip() or (voices[0] if voices else None)
            speed = float(request.get("speed") or 1.0)
            started = time.perf_counter()
            audio = model.generate(text, voice=voice, language="fr", speed=speed)
            synth_ms = int((time.perf_counter() - started) * 1000)
            write_wav(out, audio, rate)
            seconds = len(audio) / float(rate)
            print(
                json.dumps(
                    {
                        "ok": True,
                        "out": out,
                        "sample_rate": rate,
                        "seconds": round(seconds, 2),
                        "synth_ms": synth_ms,
                        "voice": voice or "",
                    }
                ),
                flush=True,
            )
        except Exception as error:
            print(json.dumps({"ok": False, "error": f"{type(error).__name__}: {error}"}), flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
