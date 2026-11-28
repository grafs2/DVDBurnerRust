# CHG-004 – Alle Tools und Schriften ins Paket

**Status:** ✅ erledigt – Tools sind im Store-Paket 1.0.0 (live seit 28.11.2026); Rest-Test unten · **Abhängig von:** CHG-001

## Stand (07.11.2026)
- `packaging/tools-manifest.json`: 38 Dateien mit SHA256, Version, Lizenz, Quelle, Herkunft
  (erzeugt mit `python packaging/make_tools_manifest.py .`)
- `build-msix.ps1` kopiert nur diese Dateien und bricht bei fehlender Datei oder falschem Hash ab
- DVDStyler-Ordner auf das Nötige reduziert: dvdauthor, spumux, fonts.conf + 8 DLLs
  (ermittelt mit `packaging/msix/pe_deps.py`) – 6.6 MB statt ~100 MB; MSIX 128.8 → 96 MB
- Regressionslauf aus dem Paket-Layout mit geleertem PATH: Tool-Status zeigt alle Pfade in
  `tools\`, DVD mit Menü und Blu-ray-ISO ok

## Ziel
Die App läuft direkt nach der Installation, ohne dass der Nutzer etwas installiert
oder herunterlädt (Store-Richtlinie).

## Aufgaben
- [x] Ins Paket unter `tools\` neben der Exe:
  - ffmpeg/ffprobe (GPL-Build gyan.dev 9.0.1, siehe CHG-002/003)
  - dvdauthor + spumux inkl. DLLs (`tools\dvdstyler\`)
  - tsMuxeR 2.7.0
  - Schriften `tools\fonts\` (11 TTF + Lizenztexte)
- [x] Build-Skript, das den `tools\`-Ordner reproduzierbar zusammenstellt (Versionen + SHA256)
- [x] Code prüfen: keine Abhängigkeit von PATH/winget als einzige Quelle, kein Download zur Laufzeit
- [x] Tool-Status zeigt im Paket-Layout alle Tools unter `tools\` (xorriso fehlt erwartungsgemäss, nur Linux/macOS)
- [ ] Rest-Test: Store-Version 1.0.0 auf einem PC ohne ffmpeg & Co. – alle Disc-Arten erstellen
      (Video-DVD bereits ok; DVD mit Menü, Blu-ray, Daten, Audio-CD noch nicht aus dem Paket geprüft)

## Fertig, wenn
Frisch installiertes Paket auf einem PC ohne ffmpeg & Co. kann alle Disc-Arten erstellen.
