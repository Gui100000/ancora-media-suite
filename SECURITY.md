# Sicurezza

Ancora Media Suite è software locale-first: nessun dato lascia la macchina
dell'utente per impostazione predefinita. FFmpeg ed ExifTool sono sidecar
esterni pinnati con verifica SHA-256 in CI, mai linkati al codice Rust.

## Segnalare una vulnerabilità

Non aprire una issue pubblica per vulnerabilità sfruttabili. Usa la
segnalazione privata di GitHub: tab **Security** del repository,
**Report a vulnerability**. Se non è disponibile, apri una issue generica
senza dettagli tecnici e chiedi un canale privato.

## Regole del progetto

- Nessun segreto in repository, issue, log o artifact. Se un segreto viene
  esposto, va revocato e ruotato prima di qualsiasi altra azione.
- Preset JSON importati sono codice eseguibile localmente: importare solo
  da fonti fidate.
- Ogni dipendenza nuova è verificata (licenza, manutenzione, provenienza)
  in `docs/verification.md`; la CI esegue cargo-deny (advisory, licenze,
  ban, sorgenti) e CodeQL su Rust e workflow.
- Le release si creano solo da tag `v*` con sidecar pinnati e hash
  verificato; mai build FFmpeg `--enable-nonfree`.
