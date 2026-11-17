# PRD – DVDBurnie (Repo DVDBurnerRust)

## Problem

Eigene Videos (Handy, Kamera, Downloads eigener Inhalte) sollen auf eine Disc,
die im **normalen TV-Player** läuft – DVD oder Blu-ray. Bestehende Tools sind
entweder veraltet, mit Werbung/Adware gebündelt, kostenpflichtig oder verlangen
viel Fachwissen (Bitraten, PAL/NTSC, Dateisysteme). Zusätzlich sollen klassische
Daten-Discs (Backups, Fotos) gebrannt werden können.

## Ziele

- In wenigen Klicks von Videodateien zur abspielbaren Disc.
- Die Software trifft die technischen Entscheidungen (Format, Bitrate, Auflösung)
  automatisch und erklärt sie verständlich.
- Vor dem Brennen wird validiert: passt der Inhalt, ist das Medium geeignet.
- Lernprojekt in Rust mit sauberer, testbarer Architektur.

## Nicht-Ziele

- Kopieren kommerzieller, kopiergeschützter Discs (CSS/AACS).
- Eigener SCSI/MMC-Treiber, eigener Encoder, eigener Muxer.
- Interaktive Blu-ray-Menüs (HDMV/BD-J) in v1.
- Mehrsitzungs-Discs, Enhanced-CDs (Audio + Daten) (später eventuell).

## Zielgruppe

Primär der Entwickler selbst und Familie: technisch interessierte Privatnutzer
unter Windows mit externem USB-DVD/BD-Brenner.

## Anwendungsfälle

1. **Daten-Disc:** Ordner/Dateien wählen → Label → brennen (oder ISO speichern).
2. **Video-DVD:** 1–n Videos wählen → Titel → DVD-5/DVD-9 → automatische
   Umwandlung → ISO → brennen. Disc startet im Player automatisch.
3. **Blu-ray:** wie Video-DVD, aber 1080p, BD-25/50.
3b. **Audio-CD:** Musikdateien (MP3, FLAC, WAV, M4A …) wählen → Reihenfolge festlegen →
   Titel/Interpret usw. (aus den Tags vorbelegt) pflegen → CD-R brennen oder BIN/CUE speichern.
4. **Nur Image:** Statt zu brennen ein ISO erzeugen (zum Testen in VLC oder
   für späteres Brennen).
5. **Doctor:** Prüfen, ob alle benötigten Tools und ein Brenner verfügbar sind.

## Funktionale Anforderungen

| ID | Anforderung | Prio |
|---|---|---|
| F1 | Externe Tools erkennen (ffmpeg, ffprobe, dvdauthor, tsMuxeR, xorriso) und Fehlendes melden | Must |
| F2 | Brenner auflisten, eingelegtes Medium erkennen (Typ, Kapazität, leer/beschreibbar) | Must |
| F3 | Daten-Disc als ISO 9660+Joliet bzw. UDF erzeugen und brennen | Must |
| F4 | Video-DVD (PAL) ohne Menü erzeugen, Autoplay, automatische Kapitel | Must |
| F5 | Kapazitäts-/Bitratenberechnung, Warnung bei Überlauf | Must |
| F6 | Dry-Run: geplante Schritte anzeigen ohne Ausführung | Must |
| F7 | Blu-ray ohne Menü erzeugen | Should |
| F8 | Fortschrittsanzeige pro Schritt (Encoding %, Brennen %) | Should |
| F9 | Brennen mit Verifikation (Lesen und Vergleichen) | Should |
| F10 | GUI (Tauri) mit Drag & Drop | Should |
| F11 | Einfaches DVD-Menü (Hintergrundbild, ein Button pro Titel) | Could |
| F12 | NTSC-Option | Could |
| F13 | DVD-RW / BD-RE löschen | Could |
| F14 | Audio-CD (CD-DA) aus beliebigen Audiodateien: Reihenfolge, Pausen (2 s / lückenlos / je Titel), max. 99 Titel, 74/80 min | Should |
| F15 | Audio-CD-Metadaten: CD-Text (Album + Titel: Titel, Interpret, Songwriter, Komponist, Arrangeur, Nachricht; Genre, Katalognr.), UPC/EAN (MCN), ISRC je Titel, Kopier- und Pre-Emphasis-Flag | Should |
| F16 | Audio-CD als BIN/CUE (+ CD-Text-Datei) speichern | Could |

## Nicht-funktionale Anforderungen

- Plattform: Windows 10/11 primär; Linux/macOS sekundär (xorriso-Backend).
- Keine Installation von Treibern nötig; externe Tools können im Ordner `tools/`
  neben der Anwendung liegen.
- Abbruch jederzeit möglich (ausser während des Brennens – Warnung).
- Temporäre Dateien in einem Arbeitsordner, Aufräumen nach Erfolg.

## Erfolgskriterien

- Eine mit der Software gebrannte DVD-R läuft auf mindestens zwei
  unterschiedlichen TV-DVD-Playern.
- Eine BD-R läuft auf einem Standalone-Blu-ray-Player.
- Daten-Disc ist unter Windows, macOS und Linux lesbar.

## Risiken

| Risiko | Gegenmassnahme |
|---|---|
| dvdauthor/tsMuxeR unter Windows schlecht verfügbar | Portable Builds in `tools/`, `doctor` prüft Versionen |
| Player-Inkompatibilitäten | DVD-R empfehlen, strikt standardkonforme Parameter |
| IMAPI2-COM-Komplexität in Rust | Zuerst xorriso/Fallback, IMAPI2 isoliert im Backend |
| Rohlingsverschleiss beim Testen | Dry-Run, ISO + VLC, RW-Medien |
