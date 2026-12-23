# Editor essenziale (Stadio 2)

Editor tipo CapCut per creator singolo: navigazione **Libreria |
Player | Editor**. Dalla griglia o dal player, **Aggiungi a timeline**
su un video; **Audio editor / Imposta audio editor** su un audio per la
traccia separata.

## Funzioni reali

- Timeline clip video in sequenza: trim inizio/fine con slider e campo
  numerico (anteprima frame reale esattamente al punto di trim, dal
  core), **Dividi al playhead**, riordino Su/Giu', duplica, rimuovi,
  durata totale calcolata dal modello.
- Testo/titolo per clip e globale: testo, posizione alto/centro/basso,
  dimensione (px riferiti a 1080p), colore base. In export disegnato
  con `drawtext` FFmpeg (clip prima del concat, globale dopo) usando un
  font di sistema in percorso noto (Windows: `C:\Windows\Fonts\arial.ttf`
  e alternative; Linux: DejaVu/Noto/Liberation). Nessun font trovato o
  sidecar senza libfreetype: export con testo **bloccato con errore
  esplicito**, mai testo scartato in silenzio.
- Audio: volume e muto per clip video; traccia audio separata opzionale
  con volume/muto propri, tagliata o riempita di silenzio alla durata
  totale e mixata con `amix`/`volume`. Clip senza traccia audio:
  silenzio generato della durata giusta, concat allineato.
- Export preset social MP4 1080p e 720p: `filter_complex` con
  trim/setpts per clip, fps 30, scale/pad 16:9, concat audio+video,
  H.264 + AAC 48 kHz, faststart. Comando FFmpeg completo mostrato in UI
  prima dell'export; file di destinazione con dialog nativo (rfd);
  progresso percentuale dal protocollo `-progress` di FFmpeg e stato
  in corso/completato/errore umano (coda stderr). Output parziale
  rimosso su errore.
- Progetto salvabile/caricabile in JSON versionato
  (`schema_version` 1: clip, trim, testo, volumi, audio), validato in
  salvataggio e caricamento; versioni future rifiutate.
- Architettura: modello puro, operazioni timeline, costruzione
  argomenti export (funzione pura testata) ed export sidecar in
  `core-media::editor`; UI solo presentazione (selezione, playhead,
  texture). Zero dipendenze nuove, nessuna libreria GPL linkata:
  FFmpeg resta processo esterno.

## Limiti onesti

- **Anteprima frame-based, non composizione in tempo reale**: si vede il
  frame reale al playhead o al punto di trim con il testo disegnato da
  egui sopra. Non c'e' riproduzione della timeline montata, ne' audio
  di anteprima del mix: per verificare il risultato si esporta (o si
  guarda la sorgente nel Player).
- **Niente transizioni, effetti, filtri colore, velocita' clip,
  keyframe, sottotitoli animati**: tagli netti in sequenza, testo base
  statico per clip/globale.
- Una sola traccia video in sequenza e una sola traccia audio separata;
  niente sovrapposizioni picture-in-picture, niente waveform.
- Trim e split precisi al decimo di secondo circa (minimo clip 0,1 s);
  export sempre ricodifica H.264 (niente stream copy), 16:9 con bande
  nere per sorgenti verticali/quadrate: preset verticali 9:16 non
  ancora presenti.
- Il font di export e' quello di sistema trovato, non scelto
  dall'utente: resa tipografica diversa tra Windows e Linux.
- Percorsi sorgente nel JSON sono assoluti come aggiunti: spostare i
  file rompe il progetto (errore esplicito in export, nessuna
  rilocalizzazione automatica in questo stadio).

## Test

- Unit test modello puro (operazioni, durata, split, validazione, JSON
  roundtrip, builder argomenti con escape drawtext e percorso font
  Windows) in `core-media::editor`.
- Integrazione su fixture sintetiche
  (`crates/core-media/tests/editor_integration.rs`): 2 clip con trim,
  split al playhead, testo clip+globale, audio separato, export 720p
  reale verificato con ffprobe (durata, H.264/AAC, 1280x720) e pixel
  bianchi del testo nel frame esportato. Gira in CI Linux (job test,
  FFmpeg + fonts-dejavu) e Windows (job visual, sidecar pinnato +
  Arial di sistema); dichiarato saltato dove FFmpeg manca.
- Screenshot CI deterministico `04-editor.png`: timeline con 2 clip,
  anteprima frame, testo, controlli export; gate pixel in
  `scripts/verify_screenshot.py`. Vedi `docs/visual-testing.md`.
