# CHG-002 – Eigener LGPL-Build von ffmpeg/ffprobe

**Status:** ✅ entfällt (durch Entscheid CHG-003 vom 07.11.2026)

## Ergebnis
Die App steht unter **GPL-3.0-or-later**. Damit darf der fertige GPL-Build von ffmpeg
mitgeliefert werden (gyan.dev «essentials» 9.0.1, `--enable-gpl --enable-version3`, enthält
x264/x265, Media Foundation, freetype usw.). Ein eigener LGPL-Build ist nicht mehr nötig.

- ffmpeg.exe/ffprobe.exe liegen lokal in `tools\` und sind mit SHA256 in
  `packaging/tools-manifest.json` festgehalten; Lizenz + Build-README in `tools\licenses\`.
- Regressionslauf aus dem Paket-Layout (nur `tools\` des Pakets, PATH geleert):
  DVD mit Menü (Memphis) und Blu-ray-ISO ok (07.11.2026).

## Später (optional)
- Kleinerer ffmpeg-Build (heute je ~100 MB für ffmpeg und ffprobe) – reine Grössenfrage.
- Bei einem ffmpeg-Update: Manifest und Notices neu erzeugen (siehe CLAUDE.md).

## Ursprüngliches Ziel (zur Erinnerung)
ffmpeg/ffprobe in einer LGPL-Variante mitliefern, weil der winget-Build GPL ist und die App
eine eigene, geschlossene Lizenz haben sollte.
