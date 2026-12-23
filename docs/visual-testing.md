# Test visivo con screenshot

Obiettivo: verificare la parte visiva in CI, così sul PC reale restano
solo i bug minori e le cose legate alla macchina specifica.

## Come funziona

`app-desktop --folder <fixture> --screenshot-dir <out>` entra in modalità
test visivo deterministica:

1. scansiona la cartella fixture (core `scan`, thumbnail dal core);
2. dopo 10 frame di assestamento cattura `01-grid.png`;
3. forza lo stato hover sul primo video con frame strip avanzato
   (1,9 s simulati = frame al 75%) e cattura `02-hover.png`;
4. apre il player sul primo video in pausa a 3,5 s (segmento giallo,
   frame reale dal sidecar FFmpeg, nessun device audio coinvolto) e
   cattura `03-player.png`;
5. imposta l'editor deterministico (2 clip con trim dalla fixture,
   testo globale, traccia audio, playhead 1 s, anteprima frame reale,
   controlli export) e cattura `04-editor.png`;
6. imposta Strumenti deterministico (tutti gli asset selezionati,
   preset social, report manifest reale dal core) e cattura
   `05-tools.png`;
7. chiude con codice 0. Errore o timeout 60 s: codice 2, mai appesa.

La cattura è `egui::ViewportCommand::Screenshot` (eframe 0.38.1, backend
glow): legge il framebuffer reale dell'app, non lo schermo del sistema
operativo. Nessuna dipendenza nuova, nessuna logica media nella UI.

La fixture (`scripts/visual_fixture.py`, solo file sintetici FFmpeg) è un
video con 5 segmenti di colore distinto (rosso, verde, blu, giallo,
magenta) più immagine e audio: thumbnail al 50% = blu, hover al 75% =
giallo, distinguibili a occhio e via script.

`scripts/verify_screenshot.py` (solo stdlib) fallisce il job se uno
screenshot è sotto 1000x600, quasi monocromatico (schermo nero/bianco),
senza colori saturi (miniatura assente) o se hover e griglia sono
identici (hover-preview non cambiata). Con il terzo argomento verifica
anche il player: area satura > 5% (frame colorato grande) e diverso
dalla griglia; con il quarto l'editor: area satura > 3% (anteprima
frame) e diverso dalla griglia; con il quinto Strumenti (vista
testuale): dimensioni, non monocromatico, diverso dalla griglia.

## Dove guardare

Ogni run CI produce due artifact scaricabili dalla pagina del run:

- `screenshot-windows`: app reale su runner `windows-latest`, sidecar
  FFmpeg pinnato con SHA-256 (stesso pin del packaging) in `tools/`
  accanto all'eseguibile. ExifTool non è incluso in questo job: nella
  barra strumenti risulta MANCANTE, è atteso.
- `screenshot-linux`: stessa cattura sotto Xvfb, controllo rapido.

## Strade valutate e scartate

- **egui_kittest** (ufficiale egui, 0.38.1, crates.io dal 2024-12-16,
  MIT OR Apache-2.0): snapshot headless con rendering software/wgpu.
  Utile per test di widget, ma non esercita finestra reale, backend glow,
  sidecar FFmpeg né il percorso Windows: è esattamente ciò che qui va
  verificato. Rimandato a quando serviranno test di interazione fine.
- **Cattura schermo OS** (PowerShell/System.Drawing, FlaUI, WinAppDriver):
  egui disegna su canvas, l'albero UI Automation è quasi vuoto, quindi
  FlaUI/WinAppDriver aggiungerebbero manutenzione senza copertura utile.
  La cattura OS sul runner è più fragile (sessione desktop, DPI, focus)
  e meno deterministica del framebuffer.
- **Macchina virtuale Windows locale**: licenza e peso non giustificati
  finché il runner GitHub copre avvio, rendering e sidecar reali.

## Limiti dichiarati

- Il runner Windows non è il PC dell'utente: GPU/driver, DPI, font di
  sistema e tema possono differire; bug legati a quel hardware restano
  da vedere sul PC.
- SmartScreen e firma digitale non sono testabili in CI.
- L'hover è forzato da flag di test, non da mouse reale: verifica il
  cambio frame, non la sensibilità del puntamento.
- Screenshot degli stati principali (griglia, hover, player, editor, strumenti): nuove schermate vanno
  aggiunte alla macchina a stati in `crates/app-desktop/src/main.rs`.

## Resta manuale sul PC

Avvio dello zip estratto, SmartScreen, hover con mouse vero, file reali
del workflow, comportamento a DPI diversi da 100%.

## Arsenale Windows reale (dal 2026-12-23)
Oltre alla cattura framebuffer, il job `visual-windows` ora:
1. verifica il subsystem PE: app-desktop=2 (GUI, niente console),
   ancora-cli=3 (console) — `scripts/check_pe_subsystem.py`;
2. avvia l'app come l'utente (nessun flag screenshot) con
   `scripts/windows_os_visual_test.ps1`: attende la finestra, enumera le
   finestre visibili del processo e fallisce se esiste una
   `ConsoleWindowClass`, massimizza, cattura lo schermo reale con
   System.Drawing `CopyFromScreen` (`03-os-grid.png`), simula hover mouse
   con user32 `mouse_event` sulla prima scheda e ricattura
   (`04-os-hover.png`);
3. applica lo stesso gate pixel a entrambe le coppie di screenshot.
Ricerca candidati con evidenza in docs/verification.md: adottati rfd per i
dialog e API Microsoft per test; scartati WinAppDriver/SikuliX (vecchi/
archiviati), FlaUI/pywinauto/AutoHotkey non necessari finche' canvas egui
+ input OS coprono gli stati; egui_kittest rimandato a test widget fini.
Limiti: coordinate hover relative al layout noto, DPI runner 100%,
dialog nativo rfd non pilotato in CI (modale, richiede desktop/focus:
candidato pywinauto se servira'), SmartScreen/GPU reali restano sul PC.
