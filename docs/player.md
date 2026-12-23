# Player integrato (Stadio 1)

Player essenziale tipo VLC dentro l'app: dalla griglia, doppio click o
pulsante **Riproduci** su video/audio apre la vista Player. Navigazione
**Libreria | Player** in alto; tornare alla griglia non perde gli asset
ne' lo stato del player (se stava riproducendo, continua).

## Funzioni reali

- Playlist = asset video/audio correnti in griglia, precedente/successivo,
  a fine brano avanza da solo (ultimo brano: si ferma in pausa a fine).
- Play/pausa, barra seek cliccabile e trascinabile, volume + muto,
  velocita' 0.5/1/1.25/1.5/2x (audio con `atempo`, niente effetto
  chipmunk), schermo intero (`ViewportCommand::Fullscreen`).
- Tastiera: spazio play/pausa, frecce +-5 s, M muto, F schermo intero,
  Esc esce da schermo intero o torna alla Libreria.
- Video: frame reali dal file via FFmpeg sidecar, pipe rawvideo RGBA,
  fps costante = min(sorgente, 30), lato lungo <= 1280 px, coda di
  3 frame con backpressure della pipe; i frame in ritardo vengono
  scartati invece di accumulare delay.
- Audio: secondo FFmpeg sidecar, PCM f32le stereo in ring buffer,
  output nativo cpal (WASAPI su Windows, ALSA su Linux). Clock master =
  campioni consumati dal device; il video si aggancia a quel clock.
- Pausa, seek e cambio velocita' terminano e riavviano i sidecar alla
  nuova posizione (kill + wait: niente processi zombie). Volume e muto
  agiscono sul gain condiviso senza riavvio.
- Codec: tutto cio' che il FFmpeg sidecar decodifica (H.264, HEVC, AV1,
  VP9, AAC, MP3, FLAC, Opus, ...). Nessuna libreria GPL/LGPL linkata.
- Logica in `core-media::player` (stato puro testabile + motore
  sidecar); l'UI disegna texture e controlli, zero logica media.

## Limiti onesti

- **Sincronia A/V best-effort, lip-sync non garantito.** Il clock audio
  e' quello dei campioni consumati, ma latenza del device, buffering
  WASAPI/ALSA e granularita' dei frame (fino a 1/30 s) introducono
  scarti tipici nell'ordine di decine di ms. Non misurato su hardware
  reale: da verificare sul PC dell'utente.
- **Fps limitati a 30 e lato lungo a 1280**: video 4K60 vengono
  riprodotti a 1280 px / 30 fps. E' un limite di CPU e banda pipe
  (RGBA grezzo), dichiarato nella riga di stato del player.
- **VFR convertito a CFR** dal filtro `fps`: sorgenti a frame rate
  variabile possono mostrare micro-scarti temporali.
- **Niente HDR**: conversione a RGBA 8 bit SDR senza tone mapping
  dedicato; i colori HDR risultano slavati.
- **Niente sottotitoli, tracce multiple, capitoli** in questo stadio:
  prima traccia video + prima traccia audio.
- **Seek = riavvio sidecar**: latenza tipica di riapertura file
  (decine-centinaia di ms, dipende da formato e posizione); niente
  scrubbing fluido frame-per-frame trascinando.
- **Senza device audio** (runner CI, VM): il player funziona in muto
  con wall clock e lo dichiara nella riga di stato; mai crash.
- Audio solo f32: device che non espongono un formato f32 risultano
  "nessun device" (muto dichiarato, non silenzio finto).

## Test

- Unit test logica pura (playlist, seek clamp, velocita', timestamp
  frame, gain/muto/clock del ring buffer) in `core-media::player`.
- Integrazione su file sintetico FFmpeg
  (`crates/core-media/tests/player_integration.rs`): probe, still frame
  del colore atteso, frame dal pipe in riproduzione, PCM nel ring,
  seek, velocita', pausa. Saltato con dichiarazione se ffmpeg manca.
- Screenshot CI deterministico `03-player.png`: player in pausa a 3,5 s
  sulla fixture (segmento giallo), frame reale dal sidecar, gate pixel
  (area satura > 5%, diverso dalla griglia). Vedi
  `docs/visual-testing.md`.
