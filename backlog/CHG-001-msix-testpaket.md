# CHG-001 – MSIX-Testpaket bauen und lokal testen

**Status:** ⬜ offen

## Ziel
Früh klären, ob die App als MSIX-Paket technisch funktioniert, bevor Aufwand in
ffmpeg-Build und Lizenzen fliesst. Grösstes Risiko des Store-Vorhabens.

## Hintergrund
- MSIX (empfohlen): Microsoft signiert beim Einreichen, Updates über den Store.
- Alternative MSI/EXE: eigenes Code-Signing-Zertifikat (ca. 100–400 CHF/Jahr), eigenes
  Hosting, Updates selbst lösen. Tauri baut MSI/NSIS direkt, MSIX nicht.

## Aufgaben
- [ ] `AppxManifest.xml` mit Capability `runFullTrust` (Win32-App), Versionsformat `1.0.0.0`
- [ ] Icons in allen Grössen (44, 150, 310 px usw.)
- [ ] Paket bauen mit `makeappx` (oder MSIX Packaging Tool), Inhalt: `dvdburner.exe` + heutiger `tools\`-Ordner
- [ ] Mit selbst signiertem Testzertifikat signieren und lokal installieren (ohne Store)
- [ ] Testen im Container: Laufwerke erkennen, Medium lesen, ISO bauen (DVD, DVD mit Menü, Blu-ray, Daten)
- [ ] Testen: Brennen/Löschen über IMAPI2 auf DVD-RW
- [ ] Prüfen: Installationsordner schreibgeschützt → Arbeitsordner `%TEMP%\DVDBurner` funktioniert
- [ ] WebView2: nur vorinstallierte Runtime verwenden (Bootstrapper geht in MSIX nicht)
- [ ] Keine Konsolenfenster (CREATE_NO_WINDOW), keine Adminrechte

## Fertig, wenn
Das MSIX installiert sich ohne Adminrechte, und alle Jobs inkl. Brennen laufen wie in der Entwicklerversion.
