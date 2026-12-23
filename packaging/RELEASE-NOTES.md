# Ancora Media Suite v0.1.0-alpha.1 (prerelease)

Prima prerelease pubblica, per prova su PC Windows. Non e' una release stabile.

## Contenuto

- `app-desktop.exe`: asset browser locale con miniature e hover-preview animata dei video.
- `ancora-cli.exe`: CLI headless (`inspect`, `convert`, `clean`, `scan`, `tools`, `thumb`, `preset`, `manifest`).
- `tools/`: sidecar FFmpeg/ffprobe ed ExifTool pinnati con verifica SHA-256 in CI, mai linkati al codice Rust.
- Licenze del progetto (Apache-2.0 OR MIT) e attribuzioni di terze parti in `THIRD-PARTY.md`.

## Funzioni v0.1

- Scansione locale di asset video/audio/immagini/sottotitoli.
- Conversione batch con preset remux, AV1+Opus, social MP4; preset JSON esportabili/importabili.
- MetaFix Social Clean: rimozione GPS, numeri di serie e commenti con backup `.orig`.
- Manifest progetto JSON esportabile/importabile con registro licenze asset.

## Limiti noti

- Hover-preview non ancora verificata in GUI reale: questa prerelease serve anche a questo.
- Validazione finora su file sintetici, non su workflow reali.
- Player e quick-trim non inclusi: previsti in v0.2.
- Pacchetto Windows x64 da circa 154 MB per i sidecar statici.

## Uso

Estrai lo zip ed esegui `app-desktop.exe`, oppure da terminale:

```text
ancora-cli.exe tools
ancora-cli.exe scan <cartella>
ancora-cli.exe convert <file> social
ancora-cli.exe clean <file>
```
