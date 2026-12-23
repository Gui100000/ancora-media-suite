# ADR 0003 — Player: FFmpeg sidecar (video+audio PCM) + cpal

Data: 2026-12-23. Stato: adottato (Stadio 1).

## Contesto
Player integrato tipo VLC essenziale senza linkare GPL/AGPL, core
headless pronto per Android, CI Windows/Linux senza device audio.

## Alternative valutate (verifica in docs/verification.md)
- rodio (MIT OR Apache-2.0): comodo, ma clock e controllo buffer meno
  diretti; il decode resterebbe comunque a FFmpeg sidecar.
- Symphonia: MPL-2.0, esclusa per politica licenze del progetto.
- kira, binding SDL2/miniaudio: esclusi (scope/licenze/peso).
- Decodifica video in-process (ffmpeg-next & co.): linka FFmpeg,
  vietato dalle regole non negoziabili.

## Decisione
- Video: FFmpeg sidecar, pipe rawvideo RGBA CFR fps=min(sorgente,30),
  lato lungo <=1280, thread lettore, coda 3 frame.
- Audio: secondo FFmpeg sidecar PCM f32le -> ring buffer nel core ->
  cpal (Apache-2.0) nell'app desktop. Clock master = campioni
  consumati; fallback wall clock senza device, mai unwrap su device.
- cpal solo in app-desktop: core-media resta senza dipendenze desktop
  (check Android invariato). Su Linux serve libasound2-dev in CI.
- Pausa/seek/velocita' = restart sidecar con kill+wait.

## Conseguenze
Limiti dichiarati in docs/player.md: lip-sync best-effort, niente
HDR/sottotitoli, 4K60 ridotto a 1280/30, seek con latenza di riavvio.
