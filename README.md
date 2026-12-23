# Ancora Media Suite

Suite media locale-first per creator, in Rust. Core headless pilotabile
da CLI e app desktop con navigazione **Libreria | Player | Editor |
Strumenti**: asset browser locale, player integrato, editor essenziale,
convertitore batch, MetaFix e pulizia privacy dei metadati.
Windows prioritario; core senza dipendenze desktop, pronto per app Android.

## Stato v0.2.0-alpha.1 (prerelease)

Fatto e verificato (locale e CI, evidenze nei run GitHub Actions):
- **Libreria**: apertura cartella con dialog nativo, file sfusi,
  drag-and-drop di file/cartelle, miniature, hover-preview animata
  dei video, azioni contestuali per scheda (Riproduci, Aggiungi a
  timeline, Audio editor, Strumenti). Niente finestra console su Windows.
- **Player** integrato: playlist dagli asset correnti, play/pausa,
  seek, volume/muto, velocita' 0.5-2x, schermo intero, scorciatoie
  (Spazio, frecce +-5 s, M, F, Esc). Video e audio via FFmpeg
  sidecar, output audio nativo cpal. Dettaglio e limiti: `docs/player.md`.
- **Editor** essenziale: timeline clip con trim/split/riordino/
  duplica/rimuovi, testo per clip e globale, traccia audio separata
  con volumi, export social MP4 1080p/720p via sidecar con comando
  FFmpeg mostrato e progresso, progetto JSON. Dettaglio e limiti:
  `docs/editor.md`.
- **Strumenti**: convertitore batch sugli asset selezionati (preset
  remux / AV1+Opus / social, cartella destinazione, conferma per la
  sovrascrittura), MetaFix Social Clean con avviso, conferma e
  backup `.orig`, preset JSON export/import (uso solo dopo conferma
  di fiducia), manifest progetto JSON export/import con report delle
  licenze mancanti. Progresso e report per-file. Dettaglio e limiti:
  `docs/tools.md`.
- **Core/CLI**: `core-project` (manifest JSON con registro licenze),
  `core-media` (probe, scan, thumbnail/hover-strip con cache, player,
  editor, batch, Tool Manager), `ancora-cli` (`inspect`, `convert`,
  `clean`, `scan`, `tools`, `thumb`, `preset list|export|import`,
  `manifest export|import`). Zero logica media nella UI.
- **Sidecar**: FFmpeg/ffprobe ed ExifTool esterni pinnati con
  SHA-256 verificato nel pacchetto Windows (`tools/` accanto
  all'eseguibile) o nel PATH; mai linkati, mai build `--enable-nonfree`.
- **CI**: test Windows + Ubuntu, check Android del core, screenshot
  deterministici griglia/hover/player/editor/strumenti con gate
  pixel, test OS Windows reale (assenza console, hover mouse),
  CodeQL, hygiene workflow, cargo-deny. Workflow `Package Windows`
  con attestazione provenance: artifact su avvio manuale, release
  prerelease solo su tag `v*` con trattino.

## Limiti onesti

- Sincronia audio/video del Player best-effort: lip-sync non garantito.
- Anteprima Editor frame-based (frame reale al playhead/trim), non
  riproduzione della composizione; niente transizioni, effetti o
  preset verticali 9:16.
- Batch Strumenti sequenziale, progresso per-file; licenze manifest
  da compilare nel JSON.
- Validazione su fixture sintetiche e runner CI: GPU, DPI, device
  audio e file reali del PC restano da verificare sul campo.
  SmartScreen puo' avvisare all'avvio (eseguibile non firmato).

## Comandi

```sh
cargo run -p ancora-cli -- tools
cargo run -p ancora-cli -- scan <cartella>
cargo run -p ancora-cli -- inspect <file>
cargo run -p ancora-cli -- convert <file> remux|av1|social|preset.json
cargo run -p ancora-cli -- preset list
cargo run -p ancora-cli -- preset export social social.json
cargo run -p ancora-cli -- manifest export <cartella> progetto.json
cargo run -p ancora-cli -- manifest import progetto.json
cargo run -p ancora-cli -- clean <file>
cargo run -p ancora-cli -- thumb <file>
cargo run -p app-desktop
```

Requisiti: Rust stable, FFmpeg/ffprobe ed ExifTool nel PATH oppure in
`tools/` accanto all'eseguibile (sidecar esterni, mai linkati). Vedi
`docs/verification.md` per la verifica critica delle dipendenze e
`docs/adr/` per le decisioni architetturali.

Licenza: Apache-2.0 OR MIT.
