# Verifica critica del Master Plan v2 — 2026-12-23

Metodo: API GitHub (stelle, nascita, ultimo push, licenza), ricerca web, verifica locale.

## Skill e MCP elencati nel piano
| Progetto | Esiste | Stelle | Nato | Licenza | Verdetto |
|---|---|---|---|---|---|
| iamaanahmad/everything-muse | sì | 75 | 2026-12-08 | MIT | Troppo giovane, non adottato |
| morganlinton/BeautifulRust | non verificato (rate limit API) | — | — | — | Da riverificare prima dell'uso |
| github/github-mcp-server | sì, ufficiale | — | — | MIT | Già attivo via connettore Muse |
| upstash/context7 | sì | — | — | — | Opzionale, docs.rs basta per ora |
| thedotmack/claude-mem | sì | 123.910 | 2025-08-31 | Apache-2.0 | Non necessario: memoria nativa Muse |
| DeusData/codebase-memory-mcp | sì | 50.294 | 2026-02-24 | — | Rimandato: codebase piccola |
| OpenMontageInc/OpenMontage | sì | 90.570 | 2026-03-29 | — | Solo riferimento v0.2 |
| LearnMuse | frammentato, max 19 stelle | 19 | 2026-11-09 | — | Scartato |

## Correzioni al piano
1. **Sicurezza GitHub**: niente PAT Administration su tutti i repo, niente Actions
   auto-approvanti. Repository privato dedicato, accesso via GitHub App Muse
   limitata a quel repository. La creazione repo via MCP è negata (403): serve
   creazione una tantum lato utente o via browser.
2. **Perimetro v0.1 ridotto**: CLI headless + asset browser + convertitore batch
   + MetaFix. Player e quick-trim dopo validazione del core.
3. **egui/eframe confermato con riserva**: supporta Windows e Android dallo
   stesso codice, MIT OR Apache-2.0, ma pre-1.0 con breaking change frequenti:
   versione pinnata esatta, aggiornamenti deliberati.
4. **FFmpeg**: LGPL di base, GPL con `--enable-gpl` (x264/x265), non
   ridistribuibile con `--enable-nonfree`. Sidecar via processo separato;
   distribuzione futura solo build pinnate con hash SHA-256, licenza e sorgenti.
   Build locale verificata: `--enable-gpl`, nessun `--enable-nonfree`.
5. **OpenTimelineIO**: esiste crate Rust puro `otio` (Apache-2.0, segue OTIO
   0.18.1, zero dipendenze): candidato per la compatibilità .otio in v0.2,
   da auditare prima dell'adozione.
6. **File di test**: solo sintetici FFmpeg o opere con licenza libera
   (Blender open movies CC-BY). Niente download di contenuti protetti da YouTube.
7. **Android**: core senza dipendenze desktop, CI `cargo check` per
   `aarch64-linux-android` fin dal bootstrap; UI Android via eframe o nativa
   con UniFFI decisa in v0.3.

## Environment verificato (VM Linux)
rustc/cargo 1.100.1, target windows-msvc e aarch64-linux-android installati,
FFmpeg/ffprobe 9.1, ExifTool 12.76, yt-dlp 2026.12.12 (venv dedicato),
gh 2.102.0 (non autenticato: si usa il connettore GitHub), git 2.43.0.
Build Windows reale via GitHub Actions `windows-latest`.

## Dipendenze UI adottate 2026-12-23
| Crate | Versione pinnata | Download crates.io | Nato | Aggiornato | Licenza |
|---|---|---|---|---|---|
| eframe/egui | =0.38.1 | 30,3M / 38,4M | 2021 / 2020 | 2026-12-15 | MIT OR Apache-2.0 |
| image (solo jpeg/png) | =0.25.10 | 308,7M | 2014 | 2026-03-10 | MIT OR Apache-2.0 |
