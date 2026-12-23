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
- `ancora-cli`: comandi `inspect`, `convert`, `clean`, `scan`, `tools`, `thumb`
- `app-desktop`: asset browser egui/eframe sopra il core (griglia + thumbnail)
- CI GitHub Actions: test Windows + Ubuntu, check Android del core

Da fare per chiudere la v0.1: packaging Windows con Tool Manager che scarica
i sidecar pinnati con hash, hover-preview animata nella UI, preset/manifest
esportabili, validazione su file reali.

## Comandi

```sh
cargo run -p ancora-cli -- tools
cargo run -p ancora-cli -- scan <cartella>
cargo run -p ancora-cli -- inspect <file>
cargo run -p ancora-cli -- convert <file> remux|av1|social
cargo run -p ancora-cli -- clean <file>
cargo run -p ancora-cli -- thumb <file>
cargo run -p app-desktop
```

Requisiti: Rust stable, FFmpeg/ffprobe ed ExifTool nel PATH (sidecar esterni,
mai linkati). Vedi `docs/verification.md` per la verifica critica del piano
originale e `docs/adr/` per le decisioni architetturali.

Licenza: Apache-2.0 OR MIT.
