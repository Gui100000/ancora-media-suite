# Strumenti e integrazione suite (Stadi 3-5)

Navigazione unica **Libreria | Player | Editor | Strumenti** con
pulsante **Aiuto** (flusso, scorciatoie, limiti) e footer con stato
dei sidecar e scorciatoie principali. Ogni vista ha uno stato vuoto
con onboarding: nessuna schermata morta.

## Strumenti: funzioni reali

Dalla Libreria, il pulsante **Strumenti** su una scheda apre la vista
con quel solo asset selezionato; in vista Strumenti la selezione si
aggiusta con checkbox, Seleziona tutti / Deseleziona tutti.

1. **Convertitore batch** sugli asset selezionati video/audio (gli
   altri tipi sono dichiarati saltati): preset integrati remux
   (copia stream, MKV), AV1+Opus (WebM), social H.264+AAC (MP4),
   oppure preset importato da JSON. Cartella destinazione con dialog
   nativo (rfd) o stessa cartella di ogni file. Senza conferma
   esplicita gli output esistenti non vengono sovrascritti; i file
   sorgente non vengono mai sovrascritti. Progresso per-file e
   report finale con esito di ogni file: un errore non interrompe
   il batch.
2. **MetaFix Social Clean** sugli asset selezionati
   video/audio/foto: rimozione GPS, numeri di serie e commenti via
   ExifTool sidecar, conservando data/orientamento/spazio colore.
   Avviso e conferma esplicita prima di modificare; backup `.orig`
   accanto a ogni originale; su errore l'originale viene
   ripristinato. Progresso e report per-file come sopra.
3. **Preset JSON**: export del preset corrente (integrato o
   importato) e import validato (schema versionato, opzioni gestite
   dal core rifiutate). Un preset importato equivale a codice: i
   suoi argomenti FFmpeg sono mostrati in UI e l'uso richiede la
   conferma esplicita "mi fido di questo preset". Solo fonti fidate.
4. **Manifest JSON**: export degli asset selezionati con nome
   progetto (percorsi relativi alla cartella aperta quando
   possibile) e import validato con report delle **licenze
   mancanti** (asset con campo `spdx` vuoto, elencati per percorso).
   All'import, i file trovati accanto al JSON vengono caricati in
   Libreria; i mancanti sono elencati nel report, mai inventati.

Architettura: batch, preset/manifest su file, report e risoluzione
percorsi stanno in `core-media::suite` (headless, testato); la UI
presenta selezione, conferme, progresso e report. Zero logica media
nella UI, zero dipendenze nuove, FFmpeg/ExifTool solo sidecar.

## Coerenza UX

- Titoli e pulsanti in italiano chiaro; tipi asset Video/Audio/Foto/
  Sottotitoli; scorciatoie in footer e finestra Aiuto.
- Pulsanti e spaziatura più ariosi; colori del tema egui
  (chiaro/scuro di sistema).
- Finestra piccola: barra superiore e controlli a capo, griglia a
  colonne adattive, Editor impilato con scroll sotto i 920 px,
  Strumenti con scroll verticale.
- Operazioni distruttive o modificanti (sovrascrittura output,
  pulizia metadati, uso preset importato) sempre con conferma
  esplicita in due passi; i dialog di salvataggio JSON usano la
  conferma nativa del sistema operativo.

## Test

- Unit test `core-media::suite`: report batch con errori per-file,
  manifest relativo + licenze, scrittura JSON senza sovrascrittura,
  roundtrip preset/manifest, risoluzione file.
- End-to-end su fixture sintetiche
  (`crates/core-media/tests/suite_integration.rs`): scan -> frame
  player -> timeline editor -> export verificato con ffprobe;
  convertitore batch remux/social/AV1 con input rotto e rifiuto
  overwrite; MetaFix con GPS rimosso e backup `.orig` verificati
  (saltato dichiarato senza ExifTool); preset e manifest roundtrip.
  Gira in CI Linux (job test) e Windows (job visual, sidecar
  pinnato; lì ExifTool assente, parte pulizia dichiarata saltata).
- Screenshot CI deterministico `05-tools.png` con gate pixel
  (dimensioni, non monocromatico, diverso dalla griglia); arsenale
  Windows OS (assenza console + hover mouse reale) invariato.
  Vedi `docs/visual-testing.md`.

## Limiti onesti

- Il batch è sequenziale (un file alla volta): semplice e
  prevedibile, non sfrutta tutti i core su molti file.
- Il progresso di conversione/pulizia è per-file completato, non
  percentuale interna del singolo file (l'export Editor invece ha
  la percentuale FFmpeg).
- Il manifest esportato ha licenze vuote da compilare a mano nel
  JSON: nessun editor di licenze in UI in questo stadio.
- Import manifest carica solo i file esistenti accanto al JSON (o ai
  percorsi assoluti registrati): niente rilocalizzazione guidata.
