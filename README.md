# ClearVoice Local

Application de bureau locale (Rust / egui) de réduction de bruit du microphone en temps réel, de notes de réunion et d'assistant IA compatible OpenAI — le tout sur la machine, sans envoyer l'audio ni les notes dans le cloud.

> Portage Rust d'un concept inspiré de Krisp : capture micro → débruitage RNNoise → sortie enceinte, complété par un espace de travail de réunions et un banc d'essai audio.

![Accueil](app/shots/home_final.png)

## Fonctionnalités

- **Réduction de bruit temps réel** (`nnnoiseless` / RNNoise) : micro sélectionné → mono → 48 kHz → trames RNNoise de 480 échantillons → mix humide/sèche piloté par l'intensité (40–100 %) → **boost de la voix** + limiteur doux → enceinte sélectionnée. Démarrage explicite depuis l'Accueil ou les Réglages ; statistiques mesurées (niveau micro, % de bruit retiré, activité vocale).
- **Boost de la voix** : réglage `Normal` / `+12 dB` (défaut) / `+24 dB` dans Réglages → Audio, appliqué en direct au moteur temps réel ; dans le Banc d'essai, mode `Auto` (normalisation des prises faibles jusqu'à +40 dB), `Normal`, `+12 dB`, `+24 dB`, modifiable pendant l'écoute, avec limiteur anti-saturation.
- **Notes de réunion** : enregistrement de démonstration, import de transcription (`Locuteur : texte`), résumés extractifs hors ligne (points clés, actions à mener, décisions, risques), recherche, réponses IA.
- **Assistant IA local** : moteur extractif intégré bilingue (français/anglais) qui répond à partir des notes sélectionnées ; connexion facultative à une API **compatible OpenAI** en boucle locale (`/v1/models`, `/v1/chat/completions`) avec repli automatique sur le moteur intégré.
- **Banc d'essai** : enregistrement micro 15/30/60 s (30 s par défaut), débruitage RNNoise hors ligne en mémoire, comparaison A/B original vs sortie débruitée, stats mesurées, boost vocal. Aucun fichier audio n'est écrit sur le disque.
- **Correction des accents français (orthographe)** : restauration déterministe et hors ligne des accents, élisions et participes passés dans les transcriptions importées, résumés et réponses IA (le texte anglais reste intact). Ce module agit sur le **texte** et non sur la prononciation.
- **Interface entièrement en français**, thème clair/sombre, données stockées localement.

| Notes de réunion | Assistant IA |
| --- | --- |
| ![Notes](app/shots/notes_final.png) | ![Assistant](app/shots/ai_final.png) |

| Banc d'essai | Réglages |
| --- | --- |
| ![Banc d'essai](app/shots/bench_take_final.png) | ![Réglages](app/shots/settings_final.png) |

## Démarrage rapide

Prérequis : Windows 10/11, [Rust](https://rustup.rs/) (édition 2021) et un microphone/haut-parleur.

```powershell
cd app
cargo build --release
target\release\clearvoice-local.exe
```

Options de ligne de commande :

```text
clearvoice-local [OPTIONS]
  --page <PAGE>         Page de départ : home | notes | ai | bench | settings
  --dark                Démarre en thème sombre
  --screenshot <FILE>   Rend la fenêtre, enregistre un PNG et quitte
  -h, --help            Aide
```

Les données (réglages, réunions, résumés) sont enregistrées dans
`%LOCALAPPDATA%\ClearVoice\state.json` (dossier modifiable avec la variable
d'environnement `CLEARVOICE_DATA_DIR`).

## Configuration de l'API compatible OpenAI

Dans **Réglages → IA locale** :

| Champ | Défaut | Exemples |
| --- | --- | --- |
| API BASE | `http://127.0.0.1:31415/v1` (FreeLLMAPI) | LM Studio `http://localhost:1234/v1`, llama.cpp `http://127.0.0.1:8080/v1` |
| CLÉ API | vide | jeton Bearer si le serveur en exige un (FreeLLMAPI : jeton `ANTHROPIC_AUTH_TOKEN`) |
| MODÈLE | `auto` | nom exact d'un modèle découvert via `/v1/models` |

Seules les URL en **boucle locale** (`127.0.0.1`, `localhost`, `::1`) sont acceptées. Si l'API est injoignable ou désactivée, l'assistant répond avec le moteur extractif intégré.

## Tests

```powershell
cd app
cargo test
```

- 35 tests passent (0 échec), 4 ignorés : sondes matérielles (`probe_audio_devices`,
  `probe_noise_engine`, `probe_bench_capture`) et test réseau optionnel
  (`live_endpoint_models_and_chat`, nécessite un serveur local et
  `CLEARVOICE_TEST_API_KEY`).
- Les sondes matérielles se lancent avec `cargo test probe_bench_capture -- --ignored --nocapture`.

## Architecture (`app/src`)

| Fichier | Rôle |
| --- | --- |
| `main.rs` | Point d'entrée, options CLI, icône/fenêtre eframe |
| `app.rs` | État global, navigation, import, chat, persistance, hooks QA (debug) |
| `home.rs` | Page Accueil (état du moteur, visualiseur, appareils) |
| `notes.rs` | Liste des réunions, transcription, résumé, recherche |
| `assistant.rs` | Page Assistant IA (périmètre de notes, chat, API) |
| `bench_page.rs` | Banc d'essai : enregistrement, A/B, boost vocal |
| `settings_page.rs` | Réglages (apparence, audio, notes, IA, données) |
| `noise.rs` | Moteur RNNoise temps réel, `Recorder`, `Playback`, `analyze_take`, limiteur/boost |
| `accents.rs`, `accents_lex_a.rs`, `accents_lex_b.rs` | Correction orthographique des accents français |
| `llm.rs` | Moteur extractif local (résumés, réponses, e-mail) |
| `llm_client.rs` | Client OpenAI-compatible (découverte des modèles, chat) |
| `ollama.rs` | Ancien client Ollama (déprécié, conservé pour ses tests) |
| `audio.rs` | Énumération des périphériques audio |
| `model.rs` | Structures de données, réglages, exemples, dates FR |
| `theme.rs`, `widgets.rs` | Thème et composants graphiques dessinés à la main |

Documentation technique détaillée : [`app/MECHANICS.md`](app/MECHANICS.md).

## Limites connues

- La transcription des réunions en direct est une démonstration scriptée : l'application n'intègre pas de moteur de reconnaissance vocale (ASR).
- Elle n'analyse ni ne corrige la **prononciation** de la voix : le traitement audio se limite au débruitage RNNoise et au boost de gain avec limiteur.
- La correction des accents porte sur l'orthographe du texte français (imports, résumés, réponses IA).
- Windows est la cible principale (audio WASAPI via `cpal`).

## Licence

Distribué sous licence [MIT](LICENSE) © 2026 MBL IT Manager.
