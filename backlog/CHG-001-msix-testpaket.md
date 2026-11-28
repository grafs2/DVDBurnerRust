# CHG-001 – MSIX-Testpaket bauen und lokal testen

**Status:** ✅ erledigt – App läuft als MSIX aus dem Microsoft Store (live seit 28.11.2026);
Rest-Tests einzelner Disc-Arten im Container siehe unten

**Ergebnis privater PC (07.11.2026):** MSIX mit `install-test.ps1` installiert, App läuft im
Container inkl. Tools und IMAPI2 – Video-DVD gebrannt, spielt am TV. Gefunden: Layout am
Fensterrand abgeschnitten → behoben (Layout passt sich an, Fenster wird bei zu kleinem
Bildschirm maximiert).

## Stand (07.11.2026)
- `packaging/msix/`: Manifest, Logos, `build-msix.ps1` → `target\msix\DVDBurnie_0.1.0.0_x64.msix`
  (Release-Exe + `tools\` mit ffmpeg/ffprobe, dvdauthor/spumux, tsMuxeR, Schriften)
- `makeappx pack` ok (Windows SDK 10.0.26100 vorhanden)
- **Unsigniert installieren geht nicht:** `Add-AppxPackage -AllowUnsigned` → 0x80073D2B
  «ein unsigniertes Paket kann keine ausführbaren Aktivierungen enthalten». Unsigniert geht
  nur für Pakete ohne eigene Exe.
- Signiert braucht ein vertrautes Zertifikat (`LocalMachine\TrustedPeople` → Adminrechte)
  oder den Entwicklermodus (`Add-AppxPackage -Register layout\AppxManifest.xml`, Adminrechte
  zum Einschalten). Auf dem Firmen-PC ohne Admin beides nicht möglich.
- Wege: (a) privater PC mit Adminrechten bzw. Entwicklermodus, (b) IT schaltet
  Entwicklermodus ein, (c) Partner-Center-Konto + private Paket-Flight (Store signiert,
  Installation über den Store ohne Admin) – siehe CHG-007
- **Entscheid: (a) privater PC.** `build-msix.ps1` signiert jetzt mit einem Testzertifikat
  (`packaging/msix/.cert/`, gitignored) und legt `target\msix\DVDBurnie-Test\` an
  (msix 128.8 MB inkl. ffmpeg, .cer, `install-test.ps1`, `LIES-MICH.txt` mit Checkliste).
  Signatur geprüft (signtool: Kette ok, Root hier nicht vertraut → erwartet).

## Ziel
Früh klären, ob die App als MSIX-Paket technisch funktioniert, bevor Aufwand in
ffmpeg-Build und Lizenzen fliesst. Grösstes Risiko des Store-Vorhabens.

## Hintergrund
- MSIX (empfohlen): Microsoft signiert beim Einreichen, Updates über den Store.
- Alternative MSI/EXE: eigenes Code-Signing-Zertifikat (ca. 100–400 CHF/Jahr), eigenes
  Hosting, Updates selbst lösen. Tauri baut MSI/NSIS direkt, MSIX nicht.

## Aufgaben
- [x] `AppxManifest.xml` mit Capability `runFullTrust` (Win32-App), Versionsformat `1.0.0.0`
- [x] Icons in allen Grössen (44, 150, 310 px usw.)
- [x] Paket bauen mit `makeappx` (oder MSIX Packaging Tool), Inhalt: `dvdburnie.exe` + heutiger `tools\`-Ordner
- [x] Mit selbst signiertem Testzertifikat signieren und lokal installieren (privater PC) (ohne Store)
- [x] Testen im Container: Laufwerke erkennen, Medium lesen, Video-DVD bauen und brennen (07.11.2026)
- [ ] Rest-Test im Container: ISO für DVD mit Menü, Blu-ray, Daten, Audio-CD (siehe CHG-004)
- [x] Testen: Brennen über IMAPI2 (Video-DVD am TV abgespielt)
- [ ] Rest-Test: Löschen einer DVD-RW aus dem MSIX
- [x] Prüfen: Installationsordner schreibgeschützt → Arbeitsordner `%TEMP%\DVDBurnie` funktioniert
- [x] WebView2: nur vorinstallierte Runtime verwenden (Bootstrapper geht in MSIX nicht)
- [x] Keine Konsolenfenster (CREATE_NO_WINDOW in `runner.rs`, `windows_subsystem` in `main.rs`), keine Adminrechte (Store-Installation)

## Fertig, wenn
Das MSIX installiert sich ohne Adminrechte, und alle Jobs inkl. Brennen laufen wie in der Entwicklerversion.
