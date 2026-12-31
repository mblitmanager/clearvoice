# -*- coding: utf-8 -*-
"""Voix Windows Hortense (SAPI) — worker JSON lines sur stdin/stdout.

Protocole commun aux moteurs du Studio voix :
  requête  {"cmd":"say","text":"...","out":"...","voice":"Hortense"}
  réponse  {"ok":true,"out":"...","sample_rate":22050,"seconds":4.7,"synth_ms":850}
           {"ok":false,"error":"..."}
"""
import json
import sys
import time
import wave


def wav_info(path):
    try:
        with wave.open(path, "rb") as handle:
            rate = handle.getframerate()
            seconds = handle.getnframes() / float(rate or 1)
            return rate, seconds
    except Exception:
        return 0, 0.0


def pick_voice(tokens, name):
    wanted = (name or "").strip().lower()
    if wanted:
        for token in tokens:
            description = token.GetDescription()
            if description.lower() == wanted or wanted in description.lower():
                return token
    for token in tokens:
        if "Hortense" in token.GetDescription():
            return token
    for token in tokens:
        try:
            if int(token.GetAttribute("Language")) == 1036:  # fr-FR
                return token
        except Exception:
            pass
    return tokens[0] if tokens else None


def main():
    import pythoncom
    import win32com.client

    pythoncom.CoInitialize()
    probe = win32com.client.Dispatch("SAPI.SpVoice")
    tokens = list(probe.GetVoices())
    voices = [token.GetDescription() for token in tokens]
    default = pick_voice(tokens, "Hortense")
    if default is None:
        print(json.dumps({"ok": False, "error": "Aucune voix Windows (SAPI) n'est installée."}), flush=True)
        return 2
    print(
        json.dumps(
            {
                "ok": True,
                "ready": True,
                "voices": voices,
                "sample_rate": 22050,
                "default": default.GetDescription(),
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
            voice = win32com.client.Dispatch("SAPI.SpVoice")
            chosen = pick_voice(tokens, request.get("voice") or "Hortense")
            voice.Voice = chosen
            stream = win32com.client.Dispatch("SAPI.SpFileStream")
            stream.Open(out, 3)
            voice.AudioOutputStream = stream
            started = time.perf_counter()
            voice.Speak(text)
            synth_ms = int((time.perf_counter() - started) * 1000)
            stream.Close()
            rate, seconds = wav_info(out)
            print(
                json.dumps(
                    {
                        "ok": True,
                        "out": out,
                        "sample_rate": rate,
                        "seconds": round(seconds, 2),
                        "synth_ms": synth_ms,
                        "voice": chosen.GetDescription(),
                    }
                ),
                flush=True,
            )
        except Exception as error:
            print(json.dumps({"ok": False, "error": f"{type(error).__name__}: {error}"}), flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
