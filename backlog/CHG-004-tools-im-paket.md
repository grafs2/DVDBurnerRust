# CHG-004 – Alle Tools und Schriften ins Paket

**Status:** ⬜ offen · **Abhängig von:** CHG-001, CHG-002, CHG-003

## Ziel
Die App läuft direkt nach der Installation, ohne dass der Nutzer etwas installiert
oder herunterlädt (Store-Richtlinie).

## Aufgaben
- [ ] Ins Paket unter `tools\` neben der Exe:
  - ffmpeg/ffprobe (LGPL-Build aus CHG-002)
  - dvdauthor + spumux inkl. DLLs (`tools\dvdstyler\`)
  - tsMuxeR 2.7.0
  - Schriften `tools\fonts\` (11 TTF + Lizenztexte)
- [ ] Build-Skript, das den `tools\`-Ordner reproduzierbar zusammenstellt (Versionen + SHA256)
- [ ] Code prüfen: keine Abhängigkeit von PATH/winget als einzige Quelle, kein Download zur Laufzeit
- [ ] `burner doctor` bzw. Tool-Status in der GUI zeigt im Paket «alles OK»

## Fertig, wenn
Frisch installiertes Paket auf einem PC ohne ffmpeg & Co. kann alle Disc-Arten erstellen.
