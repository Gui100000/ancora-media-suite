# Ambiente di sviluppo e verifica

Ultima verifica: 2026-12-23 (audit completo locale + GitHub). Le versioni
sotto sono quelle osservate, non quelle desiderate: aggiornarle solo dopo
misura reale.

## Locale (VM Linux)

| Componente | Osservato 2026-12-23 |
|---|---|
| OS | Ubuntu 24.04.5 LTS, kernel 7.0.0-58-generic x86_64 |
| CPU / RAM | 4 vCPU, 7,8 GiB RAM (circa 1,6 GiB disponibili durante audit) |
| Disco | 150 GB, 130 GB liberi; `target/` del progetto 4,7 GB, `~/.cargo` 505 MB |
| Rust | rustc/cargo 1.100.1, rustfmt 1.11.0-stable, clippy 0.1.100 |
| Target installati | x86_64-unknown-linux-gnu, x86_64-pc-windows-msvc, aarch64-linux-android |
| FFmpeg/ffprobe | 9.1 |
| ExifTool | ASSENTE in locale all'audit (apt lock occupato, pacchetto non installato): i test che lo richiedono si appoggiano alla CI/pacchetto Windows |
| git / gh / Python | 2.43.0 / 2.102.0 (non autenticato) / 3.12.3 |
| yt-dlp | 2026.12.12 in venv `~/workspace/venvs/media-tools` (solo test su contenuti liberi) |

Colli di bottiglia reali:
- RAM limitata: build parallele pesanti possono saturarla; la CI Windows è
  la verifica autorevole per build release.
- `~/.cargo/bin` non è nel PATH delle shell non-login: `scripts/check.sh`
  lo aggiunge da solo; in comandi manuali usare
  `export PATH="$HOME/.cargo/bin:$PATH"`.
- `/tmp` tmpfs da 512 MB: non usarlo per artifact o media di test grandi.
- ExifTool locale assente: non dichiarare verifiche MetaFix locali finché
  non è installato; evidenza valida = CI o pacchetto Windows.

## Ricreare l'ambiente

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
export PATH="$HOME/.cargo/bin:$PATH"
rustup component add rustfmt clippy
rustup target add x86_64-pc-windows-msvc aarch64-linux-android
# FFmpeg/ffprobe ed ExifTool dai gestori ufficiali della piattaforma,
# oppure sidecar pinnati del pacchetto Windows in tools/
scripts/install-hooks.sh
scripts/check.sh --full
```

`rust-toolchain.toml` dichiara canale stable, componenti rustfmt/clippy e
target Windows/Android: rustup li installa automaticamente al primo uso.

## GitHub (verificato via API 2026-12-23)

- Repository pubblico, default branch `main`, issues e projects attivi,
  wiki/discussions/pages disattivati.
- Actions: permessi workflow di default in sola lettura; CI dichiara
  `contents: read`, solo Package Windows su tag scrive la release.
- CI: test Windows/Ubuntu, core Android, screenshot Windows/Linux,
  supply-chain cargo-deny; CodeQL Rust+Actions; cache cargo; concurrency
  con cancellazione run obsoleti; timeout per job; artifact screenshot
  14 giorni, pacchetto 7 giorni (la release è permanente).
- Dependabot: aggiornamenti settimanali cargo e github-actions raggruppati,
  security updates attivi, alert dipendenze attivi (0 alert all'audit).
- Branch protection su `main`: NON attiva, scelta deliberata per non
  bloccare l'automazione 100% con push diretti; la rete di sicurezza è
  CI completa a ogni push + regole in `AGENTS.md`. Da rivalutare se
  arrivano contributori esterni.
- Secret scanning, push protection e segnalazione privata vulnerabilità:
  ATTIVI dal 2026-12-23 (verifica API);
  gratuiti per repository pubblici.

## Regola di evidenza

Ogni affermazione sullo stato di questo ambiente cita data e misura.
Versioni, run CI e impostazioni non verificate si dichiarano tali.
