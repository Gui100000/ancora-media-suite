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
- Perimetro: CLI headless + Libreria + convertitore batch + MetaFix (v0.1); player integrato Stadio 1 (docs/player.md), editor essenziale Stadio 2 (docs/editor.md), integrazione suite Strumenti/Aiuto Stadi 3-5 (docs/tools.md), prerelease v0.2.0-alpha.1 (2026-12-23).

## Protocollo anti-allucinazione (vincolante per umani e agenti)
- Ogni affermazione di stato cita evidenza: SHA commit, link/id run CI,
  output di test o misura datata. Senza evidenza si scrive "non verificato".
- Vietato dichiarare CI/test/release "verdi" senza averli letti da API o
  output reale nella stessa sessione. Un push riuscito non è una CI verde.
- Distinguere sempre: verificato / calcolato / presunto / non verificato.
  I limiti (GUI non vista, file reali non provati, impostazioni non
  leggibili col token) si dichiarano nel rapporto, non si omettono.
- Numeri (versioni, hash, stelle, dimensioni) si copiano da output o fonti
  primarie, mai a memoria. Dipendenze e azioni CI nuove: verifica
  licenza/manutenzione/provenienza in `docs/verification.md` prima dell'uso.
- Riproducibilità: versioni e sidecar pinnati con SHA-256; pin scaduto =
  workflow rosso esplicito e ri-pin documentato, mai fallback silenzioso.
- Segreti: mai in file, log, issue o rapporti. Token solo via archivio
  sicuro; se esposto, revoca immediata prima di tutto il resto.
- Checklist pre-push: `scripts/check.sh` verde, diff revisionato
  (`git diff --stat`), nessun file fuori perimetro, messaggio commit
  descrittivo. Checklist pre-release: CI e packaging verdi sullo stesso
  commit del tag, note con limiti noti, smoke test del pacchetto verde,
  prerelease per ogni tag con trattino.
- Registro decisioni: scelte architetturali in `docs/adr/`, scelte di
  processo/ambiente in `docs/environment.md` e `docs/verification.md`,
  con data ed evidenza.
- Se un controllo fallisce: riportare errore reale e causa diagnosticata
  dai log; mai ritentare alla cieca né dichiarare risolto senza riverifica.
