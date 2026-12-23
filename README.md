# Ancora Media Suite

Suite media locale-first per creator, in Rust. Core headless pilotabile da CLI,
asset browser locale, convertitore batch, MetaFix e pulizia privacy dei metadati.
Windows prioritario; core senza dipendenze desktop, pronto per app Android.

## Stato v0.1 (in costruzione)

Fatto e verificato in locale:
- `core-project`: schema manifest JSON con registro licenze asset
- `core-media`: probe ffprobe, convertitore batch (remux / AV1+Opus / social MP4),
  MetaFix Social Clean con backup, scansione asset ricorsiva,
  thumbnail e hover-strip con cache su disco, Tool Manager (rilevamento
  ffmpeg/ffprobe/exiftool con versioni)
- `ancora-cli`: comandi `inspect`, `convert` (preset integrati o file JSON),
  `clean`, `scan`, `tools`, `thumb`, `preset list|export|import`,
  `manifest export|import`
- preset di conversione e manifest progetto esportabili come JSON con schema
  versionato e validazione (import preset = fonte fidata: gli argomenti
  FFmpeg vengono eseguiti localmente)
- `app-desktop`: asset browser egui/eframe sopra il core (griglia, thumbnail,
  hover-preview animata dai frame hover-strip del core), player integrato
  (FFmpeg sidecar + cpal) ed editor essenziale (timeline trim/split/testo/
  audio, export social 1080p/720p via sidecar, progetto JSON; docs/editor.md)
- sidecar risolti anche da `tools/` accanto all'eseguibile (layout pacchetto)
- CI GitHub Actions: test Windows + Ubuntu, check Android del core;
  workflow `Package Windows` con sidecar pinnati e SHA-256 verificato
  (artifact su avvio manuale, release solo su tag `v*`)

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
`tools/` accanto all'eseguibile (sidecar esterni, mai linkati). Vedi `docs/verification.md` per la verifica critica del piano
originale e `docs/adr/` per le decisioni architetturali.

Licenza: Apache-2.0 OR MIT.
