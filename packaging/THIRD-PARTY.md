# Componenti di terze parti nel pacchetto Windows

Ancora Media Suite (Apache-2.0 OR MIT, testi in `licenses/`) esegue i
seguenti strumenti come **processi sidecar separati** in `tools/`: nessuna
libreria di terze parti e' linkata negli eseguibili del progetto.

## FFmpeg / ffprobe 9.1

- Build: `ffmpeg-n9.1-55-g7b14643730-win64-gpl-9.1.zip`, variante GPL
  statica x86_64 di FFmpeg-Builds (BtbN), una delle due fonti Windows
  indicate da ffmpeg.org.
- URL pinnato: https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-22-12-44/ffmpeg-n9.1-55-g7b14643730-win64-gpl-9.1.zip
- SHA-256: `09f222b108e971bc9da1b045fb288b42067df26727a74ca68e6897b4a14357bd`
  (verificato in CI a ogni packaging; checksum pubblicato dalla fonte in
  `checksums.sha256` della stessa release).
- Licenza: GPL-3.0-or-later (testo in `licenses/FFmpeg-LICENSE.txt`, dal
  pacchetto originale). Mai build `--enable-nonfree` (controllo in CI).
- Perche' GPL e non LGPL: esiste una variante LGPL della stessa build, ma
  senza libx264 il preset `social` (H.264/AAC) non funzionerebbe. Il sidecar
  resta un eseguibile separato e sostituibile.
- Sorgenti corrispondenti: FFmpeg commit `7b14643730` (ramo n9.1),
  https://github.com/FFmpeg/FFmpeg ; script di build
  https://github.com/FFmpeg-Builds/FFmpeg-Builds (tag
  `autobuild-2026-12-22-12-44`).
- Nota retention: FFmpeg-Builds conserva le ultime 14 build giornaliere e
  l'ultima di ogni mese per due anni; se il pin scade, il workflow fallisce
  in modo esplicito e va aggiornato il pin con nuovo hash.

## ExifTool 13.70

- Pacchetto ufficiale 64-bit di Phil Harvey: `exiftool-13.70_64.zip`
  (`exiftool(-k).exe` rinominato `exiftool.exe`, con `exiftool_files/`).
- URL pinnati (mirror diretti SourceForge, fallback in CI):
  https://master.dl.sourceforge.net/project/exiftool/exiftool-13.70_64.zip?viasf=1
  https://downloads.sourceforge.net/project/exiftool/exiftool-13.70_64.zip?viasf=1
- SHA-256: `e57d6ad01bbfe958f42fecdf9d5ff9aaa8ab6307910fc7a9fef0a34454fabd77`
  (checksum ufficiale https://exiftool.org/checksums-13.70.txt, verificato
  in CI a ogni packaging).
- Licenza: Artistic License 1.0 / GPL (stessi termini di Perl), come da
  distribuzione ufficiale https://exiftool.org ; sorgenti
  `Image-ExifTool-13.70.tar.gz` dalla stessa pagina.
