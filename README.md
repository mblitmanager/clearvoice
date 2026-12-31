# AlloPro Écoute

Application de bureau locale (Rust / egui) de réduction de bruit du microphone en temps réel, de notes de réunion et d'assistant IA compatible OpenAI. L'audio et les notes restent sur la machine.

L'interface reprend la charte de l'application installée AlloPro Ecoute : bleu `#2d6cb0`, ardoise `#1c2733`, fond `#f6f7f9`, police Instrument Sans, et le monogramme AP.

![Accueil](app/shots/home_final.png)

## Fonctionnalités

- **Réduction de bruit temps réel** (`nnnoiseless` / RNNoise) : micro sélectionné → mono → 48 kHz → trames RNNoise de 480 échantillons → mélange avec le signal sec aligné sur le retard d'une trame de RNNoise → gain automatique piloté par la détection de voix → limiteur à anticipation → file de sortie. L'intensité (40–100 %) règle le mélange. Les changements d'intensité et de contournement sont lissés sur 20 ms. Le démarrage est explicite depuis l'Accueil ou les Réglages.
- **Gain automatique** : le niveau de parole n'est mesuré que lorsque la voix est détectée. La cible est d'environ −20 dBFS, avec un gain entre −6 et +24 dB. Hors parole, le gain reste fixe. Le limiteur anticipe 3 ms et plafonne la sortie à −1 dBFS. La file de sortie se pré-remplit sur 30 ms, reste plafonnée vers 100 ms et compte les coupures.
- **Sortie vers les appels** : si un câble audio virtuel réel est installé (VB-CABLE, Virtual Audio Cable, VoiceMeeter), il peut servir de sortie vers les applications d'appel. L'écoute locale reste séparée. Steam Streaming Microphone n'est pas une sortie d'appel. S'il est le seul périphérique virtuel présent, l'application indique qu'un câble tel que VB-CABLE est requis et conserve l'écoute locale. Aucun logiciel n'est installé par l'application.
- **Notes de réunion** : import de transcription (`Locuteur : texte`), résumés extractifs hors ligne (points clés, actions à mener, décisions, risques). Il n'y a pas d'enregistrement de réunion en direct ; la reconnaissance vocale locale sert uniquement au mode direct Voix française.
- **Assistant IA local** : moteur extractif intégré bilingue (français/anglais) ; connexion facultative à une API **compatible OpenAI** en boucle locale (`/v1/models`, `/v1/chat/completions`) avec repli automatique sur le moteur intégré.
- **Banc d'essai** : enregistrement micro 15/30/60 s, même chaîne de traitement qu'en direct, comparaison A/B original vs sortie traitée. Aucun fichier audio n'est écrit sur le disque.
- **Studio voix** : cinq moteurs de synthèse vocale locale (Hortense, Piper Siwis, KittenTTS 2 Nano et Mini, VoxCPM2), texte libre, choix de la voix ou description du timbre, écoute du rendu, export WAV, temps de synthèse et facteur temps réel. Tout reste sur le poste.
- **Mode direct « voix française »** : chaque phrase terminée par une pause est transcrite localement par Whisper (`base`), puis relue par la voix Windows Hortense. Mode séparé du débruitage RNNoise, avec un délai correspondant à l'attente de fin de phrase.
- **Correction des accents français** : restauration hors ligne des accents, élisions et participes passés dans les transcriptions importées, résumés et réponses IA. Le texte anglais reste intact. Ce module agit sur le texte, pas sur la prononciation.
- **Interface en français**, thème clair/sombre, données stockées localement.

| Notes de réunion | Assistant IA |
| --- | --- |
| ![Notes](app/shots/notes_final.png) | ![Assistant](app/shots/ai_final.png) |

| Banc d'essai | Réglages |
| --- | --- |
| ![Banc d'essai](app/shots/bench_final.png) | ![Réglages](app/shots/settings_final.png) |

![Studio voix](app/shots/fr_studio_final.png)

## Démarrage rapide

Prérequis : Windows 10/11, [Rust](https://rustup.rs/) (édition 2021) et un microphone. Pour envoyer la voix traitée vers une application d'appel, un câble audio virtuel tel que VB-CABLE doit déjà être installé.

```powershell
cd app
cargo build --release
target\release\clearvoice-local.exe
```

Le binaire conserve le nom `clearvoice-local.exe`. Le nom affiché est AlloPro · Écoute.

Options de ligne de commande :

```text
clearvoice-local [OPTIONS]
  --page <PAGE>            Page de départ : home | notes | ai | bench | voice | settings
  --tts-say <ENGINE>       Rendu Studio voix puis sortie : hortense | piper | kitten-nano |
                           kitten-mini | voxcpm2
  --tts-text <TEXTE>       Texte à lire (avec --tts-say)
  --tts-out <FICHIER.wav>  WAV de sortie (défaut : dossier de données local)
  --tts-voice <NOM>        Voix (Piper : Siwis ; Kitten : Juliette, Camille…)
  --tts-control <TEXTE>    Description du timbre pour VoxCPM2
  --dark                   Démarre en thème sombre
  --screenshot <FICHIER>   Rend la fenêtre, enregistre un PNG et quitte
  -h, --help               Aide
```

Les données (réglages, réunions, résumés) restent dans
`%LOCALAPPDATA%\AlloPro Écoute\state.json` (dossier modifiable avec la variable
d'environnement `CLEARVOICE_DATA_DIR`). Si ce fichier n'existe pas encore, l'ancien
fichier `%LOCALAPPDATA%\ClearVoice\state.json` est lu. Au premier lancement sans
données, la liste des réunions est vide. Les réunions d'exemple des anciennes
versions sont retirées au chargement ; les transcriptions importées restent.

## Voix locale (Studio voix)

La page **Studio voix** (et le mode direct) s'appuie sur des outils Python placés dans
`app/tools` (dossier modifiable avec `CLEARVOICE_TOOLS_DIR`). Chaque moteur n'est lancé
qu'au premier rendu, puis reste chargé pour les phrases suivantes ; le bouton
**Libérer la mémoire** décharge VoxCPM2. Les journaux des workers sont dans
`%LOCALAPPDATA%\AlloPro Écoute\logs\voix-*.log`, les WAV générés dans
`%LOCALAPPDATA%\AlloPro Écoute\voix\` et les exports dans `…\voix\exports\`.

| Moteur | Technologie | Sortie | Voix françaises | Temps mesuré sur ce PC | Mémoire |
| --- | --- | --- | --- | --- | --- |
| Hortense | SAPI Windows | 22,05 kHz | 1 (Hortense) | ~50 ms par phrase | négligeable |
| Piper Siwis | Piper 1.9.3, ONNX `fr_FR-siwis-medium` | 22,05 kHz | 1 (Siwis) | ~1 s (3 s au chargement) | ~0,2 Go |
| KittenTTS 2 Nano | `kittenml`, ONNX int8, 17 M paramètres | 24 kHz | Juliette, Gabriel, Nicolas | 3–8 s par phrase | ~0,5 Go |
| KittenTTS 2 Mini | `kittenml`, ONNX int8, 82 M paramètres | 24 kHz | Camille, Chloe, Manon, Louis, Antoine, Julien, Mathis, Etienne | 7–14 s par phrase | ~0,9 Go |
| VoxCPM2 | `voxcpm` 2.0.3, 2 Md paramètres, BF16 | 48 kHz | description libre | ~5 min 50 s pour 2,55 s (×138), ~1 min de démarrage | jusqu'à ~4,6 Go pendant la génération |

Mesures : la phrase « Bonjour à tous, merci d'être présents pour cette réunion. » est
transcrite correctement par Whisper `base` pour les cinq moteurs. Un second rendu
VoxCPM2 plus court (« Bonjour à tous. », 0,83 s après rognage du silence) a pris 119 s de
synthèse plus ~1 min de démarrage du worker depuis l'application. VoxCPM2, très lent sans
GPU, est réservé au hors-ligne (rendu final) ; Hortense, Piper et KittenTTS 2 Nano
conviennent au direct.

### Mise en place des moteurs (une fois)

Prérequis : [uv](https://docs.astral.sh/uv/) pour créer les environnements Python 3.11.
Hortense et le mode direct utilisent un Python système avec `openai-whisper`, `torch`
(CPU), `numpy` et `pywin32` ; le Studio le cherche dans `ALLOPRO_PYTHON`,
`%LOCALAPPDATA%\Python\bin\python.exe` puis `%LOCALAPPDATA%\Programs\Python\Python3xx`.

```powershell
$t = "app\tools"

# Piper Siwis : voix fr_FR-siwis-medium.onnx + .onnx.json (rhasspy/piper-voices) dans $t\piper\voices
uv venv --python 3.11 "$t\piper\venv"
uv pip install --python "$t\piper\venv\Scripts\python.exe" piper-tts

# KittenTTS 2 (Nano / Mini) : le cache Hugging Face reste dans $t\kitten\hf-cache
uv venv --python 3.11 "$t\kitten\venv"
uv pip install --python "$t\kitten\venv\Scripts\python.exe" kittenml

# VoxCPM2 : poids openbmb/VoxCPM2 (~5 Go) dans $t\voxcpm\models\VoxCPM2
uv venv --python 3.11 "$t\voxcpm\venv"
uv pip install --python "$t\voxcpm\venv\Scripts\python.exe" voxcpm accelerate psutil
```

Les environnements, poids et caches ne sont pas versionnés. KittenTTS télécharge à la
première génération les fichiers français dans `app/tools/kitten/hf-cache` (accès réseau
nécessaire une fois). VoxCPM2 passe par `voxcpm_runner.py`, un chargeur « lean »
(méta-device + safetensors mappés en lecture seule, zéro copie) qui évite le pic mémoire
du chargement standard sur une machine à 16 Go.

### Ligne de commande

```powershell
# Rendu Studio voix sans interface, puis sortie
target\release\clearvoice-local.exe --tts-say piper --tts-text "Bonjour à tous." --tts-out bonjour.wav
target\release\clearvoice-local.exe --tts-say kitten-nano --tts-voice Juliette --tts-text "Bonjour à tous." --tts-out bonjour.wav
target\release\clearvoice-local.exe --tts-say voxcpm2 --tts-control "Une voix féminine française, claire et chaleureuse" --tts-text "Bonjour à tous." --tts-out bonjour.wav
# Mode direct : transcrire un WAV terminé, puis le relire avec Hortense
# (exige un dossier de données isolé, par exemple un dossier temporaire)
$env:CLEARVOICE_DATA_DIR = "$env:TEMP\cv-verify"
target\release\clearvoice-local.exe --voice-fr-verify phrase.wav --voice-fr-out lecture.wav
```

## Configuration de l'API compatible OpenAI

Dans **Réglages → IA locale** :

| Champ | Défaut | Exemples |
| --- | --- | --- |
| API BASE | `http://127.0.0.1:31415/v1` (FreeLLMAPI) | LM Studio `http://localhost:1234/v1`, llama.cpp `http://127.0.0.1:8080/v1` |
| CLÉ API | vide | jeton Bearer si le serveur en exige un |
| MODÈLE | `auto` | nom exact d'un modèle découvert via `/v1/models` |

Seules les URL en **boucle locale** (`127.0.0.1`, `localhost`, `::1`) sont acceptées. Si l'API est injoignable ou désactivée, l'assistant répond avec le moteur extractif intégré.

## Tests

```powershell
cd app
cargo test
```

Résultat actuel : **54 tests réussis, 0 échec, 4 ignorés** (dont les sondes matérielles `probe_audio_devices`, `probe_noise_engine`, `probe_bench_capture` et le test réseau optionnel `live_endpoint_models_and_chat`, qui nécessite un serveur local et `CLEARVOICE_TEST_API_KEY`). Les tests dédiés aux voix couvrent les clés de moteurs, les chemins de rendu et la lecture WAV PCM 16 bits (`tts::tests`).

## Architecture (`app/src`)

| Fichier | Rôle |
| --- | --- |
| `main.rs` | Point d'entrée, options CLI, fenêtre |
| `app.rs` | État global, navigation, import, chat, persistance |
| `home.rs` | Accueil : moteur, périphériques, sortie d'appel, visualiseur |
| `notes.rs` | Liste des réunions, transcription, résumé |
| `assistant.rs` | Assistant IA |
| `bench_page.rs` | Banc d'essai : enregistrement et écoute A/B |
| `voice_fr_page.rs` | Studio voix (synthèse, écoute, export) et mode direct voix française |
| `voice_fr.rs` | Mode direct : capture micro 16 kHz, Whisper local, lecture Hortense |
| `tts.rs` | Workers de synthèse locaux (Hortense, Piper, KittenTTS 2, VoxCPM2), lecture WAV |
| `settings_page.rs` | Réglages (apparence, audio, notes, IA, données) |
| `noise.rs` | Moteur RNNoise, gain automatique, limiteur, files de sortie |
| `audio.rs` | Énumération des périphériques et détection des câbles virtuels |
| `accents.rs`, `accents_lex_a.rs`, `accents_lex_b.rs` | Correction orthographique des accents français |
| `llm.rs` | Moteur extractif local |
| `llm_client.rs` | Client compatible OpenAI |
| `theme.rs`, `widgets.rs` | Charte AlloPro et composants graphiques |
| `fonts/` | Instrument Sans (licence OFL) |
| `tools/` | Workers Python des voix locales (`tts/`, `piper/`, `kitten/`, `voxcpm/`) |

Documentation technique : [`app/MECHANICS.md`](app/MECHANICS.md).

## Limites connues

- Les notes de réunion viennent d'une transcription importée ; le mode direct voix française transcrit seulement des phrases courtes au fil du micro, il n'enregistre pas de réunion.
- Le traitement audio se limite au débruitage RNNoise, au gain automatique et au limiteur. Il ne corrige pas la prononciation.
- Le Studio voix et le mode direct nécessitent les environnements Python décrits plus haut ; sans eux, seules les fonctions sans voix restent disponibles.
- VoxCPM2 est très lent sans GPU (plusieurs minutes par phrase, ~5 Go de mémoire) et n'est pas utilisable en direct sur ce type de machine.
- Le mode direct attend la fin de chaque phrase (pause ~360 ms) avant de transcrire et de relire : le délai s'ajoute à celui de Whisper et de la voix.
- Sans câble audio virtuel réel, la voix traitée n'est écoutée que localement.
- Windows est la cible principale (audio WASAPI via `cpal`).

## Licence

Distribué sous licence [MIT](LICENSE) © 2026 MBL IT Manager.

Instrument Sans est distribué sous licence SIL Open Font License 1.1 (`app/fonts/OFL.txt`).
