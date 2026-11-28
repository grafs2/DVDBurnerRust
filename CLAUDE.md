# DVDBurnie (Repo DVDBurnerRust) – Projektkontext für Claude Code

Privates Hobbyprojekt: eigene Brennsoftware in Rust für
1. **Daten-Discs** (CD/DVD/BD, ISO 9660 + Joliet bzw. UDF)
2. **Video-DVDs**, die im normalen TV-DVD-Player laufen (DVD-Video, `VIDEO_TS`)
3. **Blu-ray-Video-Discs** für Standalone-BD-Player (`BDMV`, unverschlüsselt)
4. **Audio-CDs** (CD-DA) für normale CD-Player, mit CD-Text, ISRC, UPC/EAN

Ausführliche Anforderungen: `docs/PRD.md`. Architektur: `docs/architecture.md`.
Kommunikationssprache mit dem Nutzer: **Deutsch** (Schweizer Schreibweise, kein ß).
**App-Sprache: Englisch** (internationaler Markt, Entscheid 08.11.2026) – alle Texte in der
Oberfläche, Fehlermeldungen, CLI-Ausgaben und DVD-Menüs (z. B. «Play all») sind englisch.
Code, Identifier, Commit-Messages: Englisch.

## Leitprinzip

**Nicht das Rad neu erfinden – orchestrieren.** Das Brennen und das Encoding
übernehmen bewährte Werkzeuge bzw. Betriebssystem-APIs. Unser Mehrwert ist die
Pipeline, die Validierung (passt es auf die Disc? spielt es der Player ab?) und
eine einfache Bedienung.

| Aufgabe | Werkzeug |
|---|---|
| Video analysieren | `ffprobe` |
| Video transkodieren (MPEG-2 PAL / H.264) | `ffmpeg` |
| DVD-Video-Struktur (`VIDEO_TS`, einfache Menüs) | `dvdauthor` |
| Blu-ray-Struktur (`BDMV`, M2TS, MPLS/CLPI) | `tsMuxeR` |
| Image + Brennen unter **Windows** (Hauptplattform) | **IMAPI2** / IMAPI2FS (COM, via `windows`-Crate) |
| Image + Brennen unter Linux/macOS | `xorriso` |

Externe Tools werden über `burner_core::tools` gesucht (PATH oder `./tools/`).
`burner doctor` zeigt, was fehlt.

Bezug unter Windows (ohne Adminrechte):
- ffmpeg/ffprobe: `winget install Gyan.FFmpeg.Essentials` (landet im PATH)
- dvdauthor 0.7.2: aus dem DVDStyler-3.2.1-Installer (SourceForge, SHA256
  `99b74055…0e713`) mit `innoextract -I app\bin` den `bin`-Ordner nach
  `tools/dvdstyler/` entpacken (inkl. DLLs). Wird automatisch gefunden, ebenso
  eine normale DVDStyler-Installation unter `Programme\DVDStyler\bin`.
- dvdauthor ohne Menü braucht `VIDEO_FORMAT=PAL` (setzt die Pipeline selbst).
- tsMuxeR 2.7.0: `tsMuxer-2.7.0-win64.zip` von github.com/justdan96/tsMuxer/releases
  (SHA256 `e3cf117d…a301c`), einzelne `tsMuxeR.exe` direkt nach `tools/`.
- spumux (Menü-Tasten) kommt mit dvdauthor aus `tools/dvdstyler/`.
- Menü-Schriften: 11 Google Fonts (OFL bzw. Apache 2.0) als `.ttf` + Lizenztext in
  `tools/fonts/` (Press Start 2P, VT323, Monoton, Audiowide, Bungee, Russo One, Bangers,
  Share Tech Mono, Righteous, Yellowtail, Permanent Marker) – Quelle github.com/google/fonts.
  Fallback: System-Schrift (segoeuib/arialbd). Für den Store in THIRD_PARTY_NOTICES aufnehmen.

## Repository-Struktur

```
Cargo.toml                 Workspace
crates/burner-core/        Bibliothek: Job-Modell, Pipeline, Tool-Erkennung, Burner-Backends
crates/burner-cli/         CLI (`burner`) – erster Frontend, für Tests und Power-User
app/src-tauri/             Tauri-v2-GUI (Crate `burner-gui`, Binary `dvdburnie`): dünne
                           #[tauri::command]s über burner-core (Laufwerke, Tools, Analyse-Cache, DVD-Summary)
app/ui/                    Statisches Frontend (kein Bundler): theme.css ("Neon Horizon"),
                           index.html, app.js (window.__TAURI__, sonst Mock-Daten).
                           Browser-Vorschau: launch.json-Konfiguration "ui-mockup" (Port 8765)
docs/                      PRD, Architektur
```

## Befehle

```powershell
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo run -p burner-cli -- doctor
start.bat                                                 # ohne Argumente: App (GUI) starten
start.bat <args>                                          # = cargo run -q -p burner-cli -- <args>
start-gui.bat                                             # = cargo run -q -p burner-gui (Tauri-Fenster)
powershell -ExecutionPolicy Bypass -File packaging\msixuild-msix.ps1   # signiertes Test-MSIX → target\msix\DVDBurnie-Test\ncargo run -p burner-cli -- dvd --sort date -o f.iso intro.mp4 "C:\Videos\Tag*.mp4"   # Platzhalter, Sortierung name|date
cargo run -p burner-cli -- drives
cargo run -p burner-cli -- data   --label FOTOS   --out fotos.iso  C:\Bilder\2025
cargo run -p burner-cli -- data   --label FOTOS   --out fotos.iso  --burn D: --verify C:\Bilder\2025
cargo run -p burner-cli -- burn   --drive D: fotos.iso
cargo run -p burner-cli -- erase  --drive D:            # CD-RW / DVD-RW
cargo run -p burner-cli -- dvd    --title Ferien  --out ferien.iso --dry-run video1.mp4 video2.mov
cargo run -p burner-cli -- bluray --title Ferien  --out ferien_bd.iso --dry-run video.mp4
cargo run -p burner-cli -- bluray --title Ferien --media bd25 --chapters 5 -o f.iso --burn E: a.mp4 b.mov
cargo run -p burner-cli -- dvd --title Ferien --menu-theme vhs [--menu-bg foto.jpg] -o f.iso a.mp4 b.mp4   # mit Menü
cargo run -p burner-cli -- menu-preview --list                      # Designs auflisten
cargo run -p burner-cli -- menu-preview --title Ferien -o out a.mp4  # menu_<id>.png je Design
cargo run -p burner-cli -- audio --upc 4006381333931 --pause 0 -o album.cue C:\Musik\Album   # BIN/CUE + .cdt
cargo run -p burner-cli -- audio --title "Mix" --performer "Various" --burn E: a.mp3 b.flac   # Audio-CD brennen
```

`--dry-run` gibt nur die geplanten externen Befehle aus – ideal zum Testen ohne
Rohlinge und ohne installierte Tools.

## Konventionen

- Rust stable, Edition 2021. Fehler: `thiserror` in core, `anyhow` in der CLI.
- Externe Prozesse **nie** direkt in Business-Logik starten: Schritte erzeugen
  `PlannedCommand`s (Programm + Argumente), ein `Runner` führt sie aus. So bleibt
  die Pipeline unit-testbar (Tests prüfen die erzeugten Argumente).
- Windows-spezifischer Code hinter `#[cfg(windows)]`, xorriso-Backend hinter
  `#[cfg(not(windows))]`; beide implementieren den Trait `Burner`.
- Keine echten Brennvorgänge in Tests. Brennen nur nach expliziter Bestätigung.
- Testmedien: DVD-RW / BD-RE. Images vorab mit VLC prüfen (ISO mounten / öffnen).

## Fachliche Eckwerte (nicht vergessen)

- DVD-Video PAL: 720×576, 25 fps, MPEG-2 bis ~9.8 Mbit/s total, Audio AC3 48 kHz
  (oder MP2). 4:3 oder 16:9 (anamorph). Dateisystem UDF 1.02 + ISO 9660 Bridge.
- Kapazität: DVD-5 4.7 GB (≈ 4 482 MiB), DVD-9 8.5 GB, BD-25 ≈ 23.3 GiB, BD-50.
  Bitrate so wählen, dass Gesamtdauer × Bitrate + Overhead passt.
- Blu-ray: H.264 (High@4.1) oder HEVC (nur UHD-Player!), 1920×1080, Audio AC3 /
  E-AC3 / LPCM. Dateisystem UDF 2.50. Kein AACS für eigene Inhalte nötig.
- Player-Kompatibilität: DVD-R ist am verlässlichsten; ältere Player mögen
  DVD+R teils nur mit Booktype DVD-ROM. Manche BD-Player lesen kein BD-R LTH.
- Kopierschutz (CSS/AACS) umgehen ist **nicht** Teil des Projekts.

## Ziel: Microsoft Store

Das Produkt soll später im **Microsoft Store** erscheinen. Bei allen Entscheidungen
mitdenken:

- **Externe Tools mitliefern**, nicht vom Nutzer installieren oder zur Laufzeit
  herunterladen lassen (Store-Richtlinien; App muss nach Installation sofort laufen).
  Was genau ins Paket kommt, steht in `packaging/tools-manifest.json` (Datei + SHA256,
  Version, Lizenz, Quelle); `packaging/msix/build-msix.ps1` kopiert nur diese Dateien
  nach `tools\` neben der Exe – dort sucht `Toolbox`. Lokal liegen ffmpeg/ffprobe dafür
  in `tools\` (Kopie des winget-Builds). Von DVDStyler nur dvdauthor/spumux + 8 DLLs
  (`packaging/msix/pe_deps.py`). Kein Code darf auf winget/PATH als einzige Quelle
  angewiesen sein, keine Netzwerkzugriffe (UI-Schriften liegen in `app/ui/fonts/`).
- **Lizenzen (Entscheid 07.11.2026):** Die App ist **GPL-3.0-or-later** (`LICENSE`), damit
  x264 für Blu-ray und der fertige GPL-Build von ffmpeg (gyan.dev) mitgeliefert werden
  dürfen – kein eigener LGPL-Build nötig. Tools trotzdem nur als separate Prozesse
  aufrufen. dvdauthor = GPL-2+, tsMuxeR = Apache 2.0, Schriften OFL/Apache.
  `app/ui/THIRD_PARTY_NOTICES.md` (erzeugt mit `python packaging/make_notices.py .` aus
  Manifest + `cargo metadata`) und `app/ui/LICENSE.txt` zeigt der «ⓘ»-Dialog in der App.
  Nach Tool-/Crate-Updates: `make_tools_manifest.py` und `make_notices.py` neu laufen lassen.
- **Patente:** MPEG-2/AC3 frei. H.264/HEVC-Decoding bzw. H.264-Encoding vor einem
  kostenpflichtigen Verkauf prüfen lassen.
- Keine Adminrechte voraussetzen, keine Konsolenfenster (CREATE_NO_WINDOW), alle
  Texte englisch (Zahlen/Datum im Format der Systemsprache); Mehrsprachigkeit später möglich halten.

## Roadmap (Stand: Start)

1. ✅ Projektgerüst, CLI, Tool-Erkennung, Dry-Run-Pipelines
2. ✅ Daten-Disc: Image bauen + brennen (Windows: IMAPI2 in `imapi2.rs` – Laufwerke,
   ISO-Build, Brennen, Löschen). Echter Brenntest erfolgreich (ThinkPad Ultraslim
   DVD, Stand d877d54). Offen: Brenn-Fortschritt (IMAPI2-Events) auf Rohling
   testen; xorriso-Backend für Linux/macOS noch TODO
3. 🟡 Video-DVD ohne Menü (Autoplay, Titel hintereinander, Kapitel alle 5 min) –
   ffprobe-Analyse, Auto-Aspect, Letter-/Pillarbox, dvdauthor-XML, VIDEO_TS-Image
   via IMAPI2FS (UDF 1.02) implementiert und unit-getestet; echter Lauf mit
   ffmpeg/dvdauthor und Player-Test offen
4. ✅ Bitrate-/Kapazitätsrechner + Validierung vor dem Brennen (DVD + BD), dazu
   Speicherplatz-Check für Arbeitsordner/ISO (`disk.rs`)
5. 🟡 Blu-ray ohne Menü: `bluray.rs` – alle Titel auf 1920×1080 (Pillar-/Letterbox),
   Format nach Mehrheit der Laufzeit (1080p23,976 / 1080i50 mit 25p / 1080i59,94),
   x264 `bluray-compat` High@4.1 + AC3 → MKV, tsMuxeR-Meta (eine Playlist, Kapitel,
   `--label`) schreibt direkt die ISO (UDF 2.50). Echter ISO-Lauf per CLI ok (3 gemischte
   Clips → eine Playlist, CLPI 1080i 29,97, Kapitel an Titelanfängen, Ton-Ersatz bei
   stummem Clip); **Test im BD-Player bzw. Brennen auf BD-RE offen**
6. 🟡 Tauri-GUI: Stufe 1–3 ✅ – echte Laufwerke/Medium, Tool-Status; Video-DVD (Drag & Drop,
   ffprobe-Analyse + Vorschaubild, Umsortieren, Live-Kapazität); Daten-Tab (Dateien/Ordner,
   Grösse); «Nur ISO» (Speichern-Dialog) und «Brennen» (Bestätigungsdialog) mit Schritt-
   Fortschritt, Restzeit und Abbrechen (ausser während des Brennens). Jobs laufen in
   `app/src-tauri/src/job.rs`, Arbeitsordner `%TEMP%\DVDBurnie\job-*` wird immer entfernt.
   ISO-Lauf + Abbrechen in der echten App getestet; **Video-DVD aus der installierten
   MSIX-App auf Rohling gebrannt und am TV abgespielt** (privater PC, 07.11.2026). Layout
   passt sich dem Fenster an (min. 900×560, nie Seiten-Scrollen; zu kleiner Bildschirm →
   Fenster wird beim Start maximiert, sonst zentriert). Neu: Blu-ray-Tab, ISO-Tab (fertige .iso brennen), «Löschen»-Knopf
   für RW-Medien (schnell/vollständig, Bestätigung), Speicherplatz-Check vor dem Start.
   Blu-ray-Zusammenfassung, ISO-Tab und DVD-Regression in der echten App geprüft;
   Löschen nur im Browser-Mock getestet.
   Hinweise: Frontend wird beim Kompilieren eingebettet → nach UI-Änderungen neu bauen.
   GUI-Test ohne Klicken: `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`
   setzen, dann per CDP (`/json` → WebSocket) `runJob(jobRequest({...}))` auswerten.
7. 🟡 Video-DVD mit Menü: `menu.rs` (Layout, 8 Titel/Seite + «Alle abspielen», Blättern,
   ffmpeg-Standbild 4:3 → spumux-Tasten → dvdauthor VMGM, Rücksprung auf zuletzt gewählten
   Titel via g1, «Alle abspielen» via g0) und `menu_theme.rs` (11 Designs: classic + 10
   Retro-80er/90er wie outrun, vhs, arcade, memphis, videotext …). Optional eigenes Foto als
   Hintergrund. GUI: «Start: Sofort abspielen / Mit Menü» im Disc-Panel, Knopf «Menü …» in
   der Listen-Leiste öffnet den Menü-Editor (grosse Vorschau mit Seiten, Überschrift, Design,
   Foto, Titelnamen), Design-Galerie; Titel umbenennen auch direkt in der Liste (✎,
   Doppelklick, F2) → `JobRequest.names`; «Prüfen» ist jetzt im Brenn-Bestätigungsdialog.
   Brenn-Musik (backlog CHG-008): Mini-Player im Header (▶ ■ ⏭, Laufschrift, Equalizer via
   Web Audio), Lieder in `app/ui/mp3/` (eingebettet; Playlist = alle .mp3 dort, `build.rs` liest den Ordner), startet zufällig beim Brennen und
   blendet am Jobende aus; nicht bei «Nur ISO»/Löschen – beim echten Brennen getestet ✅. ISO mit Menü per CLI
   und GUI erzeugt und Menübild geprüft; **Navigation im Player/VLC noch nicht getestet**.
8. ⬜ (Optional) Blu-ray-Menüs – bewusst zurückgestellt, sehr aufwändig
10. 🟡 Audio-CD: `audio_cd.rs` (ffprobe-Tags → Titel/Interpret/Album/ISRC, ffmpeg → PCM 44,1 kHz/16 bit,
   Sektor-Layout: Standard 2-s-Pausen oder lückenlos/eigene Pausen als Stille am Ende des Vortitels,
   Rote-Buch-Grenzen 99 Titel / min. 4 s / 74 bzw. 80 min, BIN/CUE-Export mit CATALOG/ISRC/FLAGS/INDEX 00
   + binärer CD-Text-Datei `.cdt`) und `cdtext.rs` (CD-Text-Packs mit CRC, Grösseninfo, Genre-Codes).
   Brennen unter Windows: `imapi2/audio.rs` – DAO via `IRawCDImageCreator` + `IDiscFormat2RawCD`
   (MCN, ISRC, Kopier-/Pre-Emphasis-Flag, `DisableGaplessAudio` = TRUE heisst lückenlos!),
   CD-Text wird beim Lesen des IMAPI-Rohimages (P-W roh, 2448 Byte/Sektor) in die R-W-Bits der
   Lead-in-Sektoren geschrieben; Fallback TAO (`IDiscFormat2TrackAtOnce`, 2-s-Pausen, ohne CD-Text).
   GUI: Tab «Audio CD» (Drag & Drop, Umsortieren, Titel-Dialog ✎/Doppelklick/Enter, Album-Dialog,
   Pausen, CD-Text an/aus, «Save BIN/CUE», ▶/■ zum Reinhören je Titel über den Header-Player –
   Chromium-taugliche Formate direkt per Asset-Protokoll (Scope nur für freigegebene Dateien),
   WMA/AIFF/ALAC … via ffmpeg als WAV in `%TEMP%\DVDBurnie\listen-<pid>`). CLI + GUI-BIN/CUE getestet;
   **Brennen auf CD-R und Anzeige des CD-Texts im Player noch nicht getestet**
9. ✅ Paketierung für den Microsoft Store (Details: `backlog/`): MSIX mit Tools aus dem
   Manifest ✅, GPL-Entscheid ✅, Notices + «Über»-Dialog ✅, Schriften lokal ✅;
   **Version 1.0.0 live im Microsoft Store** (28.11.2026, Identität `SteveStar.DVDBurnie`
   aus `packaging/msix/store-identity.json`): `build-msix.ps1 -Store -Version 1.0.0.0` →
   `.msixupload`; Store-Texte, runFullTrust-Begründung, Screenshots in `packaging/store/`
   (Screenshots neu: `make_scenes.py` + `make_screenshots.py`, echte Menü-Vorschauen via
   `burner menu-preview --durations`). Datenschutz als Text im Partner Center (`docs/privacy.md`).
   Jede neue Einreichung braucht eine höhere Version (Cargo-Version + `-Version x.y.z.0`).
   Repo github.com/grafs2/DVDBurnerRust ist public (28.11.2026). Offen: Quellcode der GPL-Tools
   spiegeln/verlinken (CHG-005), Support-Kontakt (CHG-006),
   Rest-Tests aus dem Paket (CHG-001/004), optional WACK vor dem nächsten Update
