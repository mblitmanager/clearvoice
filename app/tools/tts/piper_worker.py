# -*- coding: utf-8 -*-
"""Voix Piper Siwis (fr_FR-siwis-medium) — worker JSON lines sur stdin/stdout.

Lancé avec le Python du venv Piper (app/tools/piper/venv). Le modèle est chargé
une seule fois ; chaque requête « say » écrit un WAV 22,05 kHz 16 bits.
"""
import argparse
import json
import os
import sys
import time
import wave

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_MODEL = os.path.normpath(
    os.path.join(HERE, "..", "piper", "voices", "fr_FR-siwis-medium.onnx")
)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", default=DEFAULT_MODEL)
    args = parser.parse_args()
    if not os.path.isfile(args.model):
        print(
            json.dumps(
                {
                    "ok": False,
                    "error": "Voix Piper introuvable : " + args.model,
                }
            ),
            flush=True,
        )
        return 2
    from piper_tts import PiperVoice, SynthesisConfig

    started = time.perf_counter()
    voice = PiperVoice.load(args.model)
    load_ms = int((time.perf_counter() - started) * 1000)
    sample_rate = int(voice.config.sample_rate)
    print(
        json.dumps(
            {
                "ok": True,
                "ready": True,
                "voices": ["Siwis"],
                "sample_rate": sample_rate,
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
            speed = float(request.get("speed") or 1.0)
            syn_config = SynthesisConfig(length_scale=(1.0 / speed) if abs(speed - 1.0) > 1e-3 else None)
            started = time.perf_counter()
            with wave.open(out, "wb") as handle:
                voice.synthesize_wav(text, handle, syn_config=syn_config)
            synth_ms = int((time.perf_counter() - started) * 1000)
            with wave.open(out, "rb") as handle:
                seconds = handle.getnframes() / float(handle.getframerate() or 1)
            print(
                json.dumps(
                    {
                        "ok": True,
                        "out": out,
                        "sample_rate": sample_rate,
                        "seconds": round(seconds, 2),
                        "synth_ms": synth_ms,
                        "voice": "Siwis",
                    }
                ),
                flush=True,
            )
        except Exception as error:
            print(json.dumps({"ok": False, "error": f"{type(error).__name__}: {error}"}), flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
