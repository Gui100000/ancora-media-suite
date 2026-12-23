# Ancora Media Suite v0.2.0-alpha.1 (prerelease)

Seconda prerelease pubblica, per prova su PC Windows. Non e' una
release stabile: contiene Player, Editor e Strumenti integrati in
un'unica app con navigazione Libreria | Player | Editor | Strumenti.

## Contenuto

- `app-desktop.exe`: app desktop (Libreria, Player, Editor, Strumenti).
- `ancora-cli.exe`: CLI headless (`inspect`, `convert`, `clean`,
  `scan`, `tools`, `thumb`, `preset`, `manifest`).
- `tools/`: sidecar FFmpeg/ffprobe ed ExifTool pinnati con verifica
  SHA-256 in CI, mai linkati al codice Rust.
- Licenze del progetto (Apache-2.0 OR MIT) e attribuzioni di terze
  parti in `THIRD-PARTY.md`. Zip con attestazione provenance SLSA.

## Novita' rispetto a v0.1.0-alpha.1

- **Correzioni**: niente finestra console accanto alla GUI su
  Windows; selettore cartella/file nativo (Esplora file); file sfusi
  e drag-and-drop di file/cartelle nella Libreria; hover-preview su
  tutta la scheda.
- **Player integrato**: playlist dagli asset correnti, play/pausa,
  seek, volume/muto, velocita' 0.5-2x, schermo intero, scorciatoie
  (Spazio, frecce +-5 s, M, F, Esc); audio nativo, frame via FFmpeg
  sidecar.
- **Editor essenziale**: timeline con trim (anteprima frame reale al
  punto di trim), split al playhead, riordino/duplica/rimuovi, testo
  per clip e globale, traccia audio separata con volumi, export
  social MP4 1080p/720p con comando FFmpeg mostrato e progresso,
  progetto salvabile/caricabile in JSON.
- **Strumenti**: convertitore batch sugli asset selezionati (remux,
  AV1+Opus, social MP4; cartella destinazione; sovrascrittura solo
  con conferma), MetaFix Social Clean con avviso, conferma e backup
  `.orig`, preset JSON export/import (uso dopo conferma di fiducia),
  manifest progetto JSON export/import con report licenze mancanti.
  Progresso e report per-file.
- **UX**: pulsante Aiuto con flusso/scorciatoie/limiti, footer con
  stato sidecar, stati vuoti con onboarding in ogni vista, layout
  adattivo a finestra piccola.

## Limiti noti (onesti)

- **Lip-sync best effort**: sincronia audio/video del Player non
  garantita (latenza device e granularita' frame); da verificare sul
  PC reale. Player max 30 fps / lato lungo 1280 px, niente HDR,
  sottotitoli o tracce multiple.
- **Anteprima Editor frame-based**: frame reale al playhead/trim con
  testo disegnato sopra, non riproduzione della composizione montata.
  Niente transizioni, effetti, filtri colore, preset verticali 9:16;
  export sempre 16:9 H.264 ricodificato.
- Batch Strumenti sequenziale con progresso per-file; licenze del
  manifest da compilare a mano nel JSON.
- Validazione su fixture sintetiche e runner CI Windows: GPU/driver,
  DPI diversi da 100%, device audio e file reali restano da provare
  sul PC.
- **SmartScreen possibile**: l'eseguibile non e' firmato, Windows
  puo' mostrare l'avviso "PC protetto da Windows" (Ulteriori
  informazioni -> Esegui comunque).
- Pacchetto Windows x64 di grandi dimensioni per i sidecar statici.

## Uso

Estrai lo zip ed esegui `app-desktop.exe`, oppure da terminale:

```text
ancora-cli.exe tools
ancora-cli.exe scan <cartella>
ancora-cli.exe convert <file> social
ancora-cli.exe clean <file>
```
