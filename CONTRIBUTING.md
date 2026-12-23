# Contribuire

Leggi prima `AGENTS.md`: contiene le regole non negoziabili e il protocollo
di verifica anti-allucinazione. In sintesi: ogni affermazione di stato deve
citare evidenza riproducibile (commit, run CI, output di test), e "verde"
si dichiara solo dopo verifica effettiva, mai per presunzione.

## Prima di proporre una modifica

1. `scripts/check.sh` verde in locale (fmt, clippy `-D warnings`, test;
   cargo-deny se installato).
2. Nessun segreto, nessun file media protetto: test solo su sintetici o
   opere con licenza libera.
3. Dipendenze nuove: licenza, manutenzione, stelle e data di nascita
   verificate e registrate in `docs/verification.md`.
4. Decisioni architetturali: ADR in `docs/adr/` con pro e contro.
5. Core headless, zero logica di business nella UI; FFmpeg/ExifTool solo
   sidecar esterni, mai linkati, mai `--enable-nonfree`.

## Evidenze richieste in issue e PR

Usa i template: ambiente e versioni, passi di riproduzione, output
effettivo contro atteso, link a run CI o screenshot quando pertinenti.
Affermazioni senza evidenza vengono chieste in integrazione, non assunte.
