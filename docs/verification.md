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

## Sidecar Windows pinnati per packaging (verificati 2026-12-23)
| Strumento | Versione/build | Fonte ufficiale | SHA-256 | Licenza |
|---|---|---|---|---|
| FFmpeg/ffprobe | n9.1-55-g7b14643730 win64 GPL static | FFmpeg-Builds (BtbN), release `autobuild-2026-12-22-12-44`, indicata da ffmpeg.org | `09f222b108e971bc9da1b045fb288b42067df26727a74ca68e6897b4a14357bd` (checksums.sha256 della release) | GPL-3.0-or-later, sidecar separato |
| ExifTool | 13.70 64-bit | exiftool.org via SourceForge | `e57d6ad01bbfe958f42fecdf9d5ff9aaa8ab6307910fc7a9fef0a34454fabd77` (exiftool.org/checksums-13.70.txt) | Artistic-1.0/GPL |

Scelte: variante LGPL di FFmpeg esiste ma senza libx264 il preset social
H.264 non funzionerebbe; gyan.dev essentials (GPLv3, hash pubblicati) non ha
libsvtav1 (solo nella full .7z), quindi preset AV1 rotto. FFmpeg-Builds GPL
ha libx264+libsvtav1+libopus in un unico zip; CI verifica hash, assenza di
`--enable-nonfree` ed encoder richiesti. Retention FFmpeg-Builds: 14 build
giornaliere + mensili 2 anni; pin scaduto = workflow rosso esplicito, da
ri-pinnare. Dettaglio e sorgenti in `packaging/THIRD-PARTY.md`.
Nessuna nuova dipendenza Rust in questo passo (serde/serde_json/thiserror
gia' in workspace).

## Test visivo con screenshot (2026-12-23)
Nessuna dipendenza nuova: cattura via `egui::ViewportCommand::Screenshot`
(eframe/egui 0.38.1 già pinnati, backend glow, framebuffer reale) in
modalità `--screenshot-dir`, fixture sintetica FFmpeg, verifica PNG con
script stdlib. Alternative valutate: egui_kittest 0.38.1 (ufficiale egui,
crates.io nato 2024-12-16, 3,5M download, MIT OR Apache-2.0) rimandato
perché headless senza finestra/sidecar reali; FlaUI/WinAppDriver scartati
(canvas egui, UI Automation quasi vuota); cattura OS scartata per
fragilità su runner. Dettaglio in `docs/visual-testing.md`.
Runner Windows: OpenGL Microsoft 1.1, egui_glow richiede 2.0+ (evidenza
run CI 51341016895). In CI si affianca all'eseguibile Mesa llvmpipe
software da mmozeiko/build-mesa 26.3.3 (repo nato 2021-12-15, 157 stelle,
build statiche; Mesa MIT), asset `mesa-llvmpipe-x64-26.3.3.7z` pinnato
SHA-256 `4c4480b7378bc82658dcc7c78a8e0a2cff74490f7738e06771678b3f897fae47`
(calcolato sul download, nessun checksum pubblicato a monte). Solo CI,
mai nel pacchetto distribuito. Linux Xvfb richiede `libxkbcommon-x11-0`.

## Azioni CI adottate nell'audit ambiente 2026-12-23
Verifica via API GitHub 2026-12-23 (stelle, nascita, ultimo push, licenza):
| Azione | Stelle | Nata | Ultimo push | Licenza | Uso |
|---|---|---|---|---|---|
| Swatinem/rust-cache v2 | 2.001 | 2020-09-25 | 2026-12-21 | LGPL-3.0 (solo CI, non distribuita/linkata) | Cache cargo |
| EmbarkStudios/cargo-deny-action v2 | 200 | 2019-12-14 | 2026-11-27 | Apache-2.0 | Advisory/licenze/ban/sorgenti |
| github/codeql-action v4 | 1.696 | 2020-04-27 | 2026-12-22 | MIT | CodeQL Rust (build-mode none) + Actions, gratuito su repo pubblici |
| actions/checkout v4 | 9.088 | 2019-07-19 | 2026-12-04 | MIT | Checkout |
| actions/upload-artifact v4 | 4.286 | 2019-06-18 | 2026-10-07 | MIT | Artifact screenshot/pacchetto |
| dtolnay/rust-toolchain | 1.619 | 2020-05-02 | 2026-12-10 | MIT | Toolchain Rust |
Aggiornamenti azioni e crate: Dependabot settimanale raggruppato.

## Audit ricerca 2026-12-23 (docs/research-2026-12-23.md)
Adozioni immediate, verificate via API GitHub 2026-12-23:
| Azione | Stelle | Nata | Ultimo push | Licenza | Uso |
|---|---|---|---|---|---|
| zizmorcore/zizmor-action | 192 | 2025-05-18 | 2026-12-14 | MIT | Sicurezza workflow, gate reale |
| rhysd/actionlint | 4.505 | 2021-05-25 | 2026-07-16 | MIT | Correttezza workflow, binario v1.7.12 |
| actions/attest-build-provenance | 1.068 | 2024-02-20 | 2026-08-21 | MIT | Provenance SLSA L2 zip Windows |
Nessuna dipendenza runtime nuova, nessun MCP/skill globale installato.

## Picker nativo e arsenale Windows (2026-12-23)
| Candidato | Link | Nato | Stelle | Licenza | Ultimo rilascio/push | Verdetto |
|---|---|---|---|---|---|---|
| rfd | https://github.com/PolyMeilex/rfd | 2020-10-10 | 859 | MIT | 0.18.0, 2026-11-07 | ADOTTATO =0.18.0: dialog nativi Esplora file, API sync, MSRV 1.92 |
| egui_kittest | https://github.com/emilk/egui/tree/main/crates/egui_kittest | repo egui 2019-01-13 | 33.004 (repo) | MIT OR Apache-2.0 | 0.38.1 su docs.rs | Rimandato: in-process, non prova finestra/dialog reali |
| FlaUI | https://github.com/FlaUI/FlaUI | 2016-04-13 | 3.251 | MIT | 6.0.0, 2026-08-13 | Non adottato: progetto .NET, egui canvas/AccessKit da validare |
| WinAppDriver | https://github.com/microsoft/WinAppDriver | 2016-03-20 | 4.052 | MIT (repo; core chiuso) | v1.2.1 | Scartato: vecchio, servizio+Developer Mode |
| pywinauto | https://github.com/pywinauto/pywinauto | 2015-05-25 | 6.517 | BSD-3-Clause | 0.6.9 stabile 2025-01-06 | Alternativa futura per dialog nativo |
| AutoHotkey | https://github.com/AutoHotkey/AutoHotkey | 2009-11-25 | 13.692 | GPL-2.0 | attivo dic 2026 | Solo fallback: coordinate fragili, falsi positivi AV |
| SikuliX | https://github.com/oculix-org/SikuliX1 | 2018-03-07 (trasferito) | 3.251 | MIT | archiviato, congelato 2.0.5 | Scartato: archiviato, pesante |
| image-compare | https://github.com/ChrisRega/image-compare | non verificato | non verificato | MIT | 0.5.0 | Non necessario: gate pixel stdlib esistente |
Adottati senza dipendenze: screenshot OS PowerShell/System.Drawing
(CopyFromScreen, API Microsoft), input user32 mouse_event/SendInput,
enumerazione finestre per assenza console, verifica subsystem PE
(scripts/check_pe_subsystem.py). Dettaglio in docs/visual-testing.md.

## Player Stadio 1 (2026-12-23)
Verifica su fonti primarie (API crates.io + GitHub) il 2026-12-23:
| Candidato | Link | Nato | Stelle | Licenza | Ultimo rilascio | Verdetto |
|---|---|---|---|---|---|---|
| cpal | https://github.com/RustAudio/cpal | 2014-12-11 | 4.070 | Apache-2.0 | 0.18.2, 2026-08-16 (crates.io, MSRV 1.85, 36,4M download) | ADOTTATO =0.18.2 solo in app-desktop: WASAPI/ALSA/CoreAudio diretti, clock dai campioni consumati |
| rodio | https://github.com/RustAudio/rodio | — | — | MIT OR Apache-2.0 | — | Non adottato: clock/buffer meno diretti, decode comunque via sidecar |
| Symphonia | https://github.com/pdeljanov/Symphonia | — | — | MPL-2.0 | — | Esclusa: licenza non nella allowlist del progetto |
| kira / SDL2 / miniaudio-binding | — | — | — | varie | — | Esclusi: scope, peso o licenze |
Video e decode audio: FFmpeg sidecar gia' pinnato (nessuna nuova
dipendenza, nessun linking GPL). Su Linux cpal richiede libasound2-dev
a build-time (job CI aggiornati); a runtime senza device audio il
player degrada a wall clock in muto, dichiarato in UI. Architettura in
docs/adr/0003-player-sidecar-cpal.md, limiti in docs/player.md.

## Editor Stadio 2 (2026-12-23)
Nessuna dipendenza nuova (Rust o azioni CI): modello, builder export e
progetto JSON in `core-media::editor` con serde/serde_json gia' in
workspace; export via sidecar FFmpeg gia' pinnato (filter_complex
trim/concat/drawtext/amix, nessun linking GPL). Testo drawtext usa un
font di sistema in percorso noto (Windows Arial/Segoe UI/Calibri in
`C:\Windows\Fonts`, Linux DejaVu/Noto/Liberation): nessun font
impacchettato o scaricato; se font o filtro drawtext (libfreetype del
sidecar) mancano, export con testo bloccato con errore esplicito.
Prova reale in CI: job test Linux installa ffmpeg + fonts-dejavu-core
dai repository Ubuntu del runner; job visual-windows esegue
l'integrazione editor col sidecar pinnato e Arial di sistema.
Architettura in docs/adr/0004-editor-export-sidecar.md, limiti in
docs/editor.md.

## Integrazione suite Stadi 3-5 (2026-12-23)
Nessuna dipendenza nuova (Rust o azioni CI): batch convert/clean,
preset/manifest su file e report in `core-media::suite` con
serde/serde_json gia' in workspace; dialog destinazione via rfd gia'
adottato; FFmpeg/ExifTool sidecar gia' pinnati, nessun linking GPL.
Conferme UI per sovrascrittura, pulizia metadati e uso preset
importato; screenshot `05-tools.png` con gate pixel in
`scripts/verify_screenshot.py`; end-to-end
`crates/core-media/tests/suite_integration.rs` in CI Linux e Windows
(job visual, sidecar pinnato). Dettaglio in docs/tools.md.
