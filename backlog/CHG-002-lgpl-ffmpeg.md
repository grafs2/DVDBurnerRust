# CHG-002 – Eigener LGPL-Build von ffmpeg/ffprobe

**Status:** ⬜ offen

## Ziel
ffmpeg/ffprobe in einer LGPL-Variante mitliefern. Der heutige winget-Build
(Gyan «Essentials») ist GPL und darf so nicht in eine App mit eigener Lizenz.

## Aufgaben
- [ ] Build ohne `--enable-gpl` / `--enable-nonfree` (z. B. per Cross-Compile oder MSYS2)
- [ ] Nötig für DVD: Decoder (H.264, HEVC, MPEG-4, ProRes … gängige Kamera-Formate), Encoder MPEG-2 + AC3,
      Filter (scale, pad, drawtext mit freetype, geq, gradients), Muxer `dvd`/`vob`, image2/mjpeg für Vorschauen
- [ ] Bewusst minimal halten (Grösse, Patentfläche)
- [ ] Verwendete Version + configure-Zeile dokumentieren (für CHG-005)
- [ ] Regressionslauf: DVD ohne/mit Menü, alle 11 Menü-Designs, Vorschaubilder

## Offene Frage
H.264-Encoding für Blu-ray ist hier nicht enthalten → siehe CHG-003.

## Fertig, wenn
Alle DVD-Funktionen laufen mit dem LGPL-Build, `ffmpeg -L` zeigt LGPL.
