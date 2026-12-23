# ADR 0004 — Editor: modello puro nel core, export filter_complex sidecar

Data: 2026-12-23. Stato: adottato (Stadio 2).

## Contesto
Editor essenziale tipo CapCut per creator singolo (timeline, trim,
split, testo, audio separato, export social) senza linkare GPL, core
headless pronto per Android, zero logica media nella UI.

## Alternative valutate
- Rendering composizione in-process (wgpu/skia) con anteprima realtime:
  peso e complessita' non giustificati per tagli netti + testo base;
  rimandato a quando serviranno effetti/transizioni veri.
- Melt/MLT o GStreamer come motore timeline: dipendenze native pesanti,
  licenze e packaging Windows critici; FFmpeg sidecar gia' pinnato copre
  trim/concat/drawtext/amix in un unico filter_complex.
- Testo renderizzato in Rust (fontdue/ab_glyph + overlay PNG): nuove
  dipendenze e font da impacchettare; drawtext del sidecar con font di
  sistema in percorso noto basta per il testo base, con errore esplicito
  se font o libfreetype mancano (mai degrado silenzioso).

## Decisione
- `core-media::editor`: modello timeline puro serializzabile (JSON
  versionato), operazioni testate, `build_export_plan` funzione pura
  che produce argomenti FFmpeg completi (mostrati in UI), export via
  sidecar con progresso `-progress`.
- Anteprima frame-based dichiarata: frame reale al playhead/punto trim
  dal core + testo disegnato egui; nessuna promessa di realtime.
- Zero dipendenze nuove; font di sistema non impacchettato.

## Conseguenze
Limiti in docs/editor.md: niente transizioni/effetti/realtime, una
traccia video + una audio, export 16:9 ricodificato. La strada
realtime/GPU resta aperta senza buttare il modello: il progetto JSON e'
la sorgente di verita' indipendente dal motore di rendering.
