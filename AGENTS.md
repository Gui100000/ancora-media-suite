# AGENTS.md — Ancora Media Suite

Lead architect e principal Rust engineer. Licenza Apache-2.0 OR MIT.
Windows prioritario, core pronto per Android (nessuna dipendenza desktop nel core).

## Regole non negoziabili
- Core Rust 100% headless, zero logica di business nella UI.
- Mai linkare codice GPL/AGPL nei crate: FFmpeg/ExifTool solo sidecar esterni via CLI/JSON.
- Mai committare token o segreti. Mai build `--enable-nonfree` di FFmpeg.
- Prima di ogni commit: `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`.
- Ogni dipendenza nuova: licenza, manutenzione, stelle e data di nascita verificate e registrate in `docs/verification.md`.
- Decisioni architetturali in `docs/adr/`. Se una strada migliore esiste, ADR con pro/contro, poi adozione.
- Test media solo su file con licenza libera (Blender open movies, CC) o sintetici generati da FFmpeg. Mai scaricare contenuti protetti.
- Perimetro v0.1: CLI headless + asset browser + convertitore batch + MetaFix. Player e quick-trim dopo la v0.1 validata.
