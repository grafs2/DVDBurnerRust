# CHG-003 – Entscheid H.264-Encoder für Blu-ray

**Status:** ✅ entschieden (07.11.2026): **App unter GPL-3.0-or-later, x264 bleibt**

Begründung: volle 1080-Qualität auch für 25/30-fps-Handy- und Kameravideos (sauber als
1080i50/1080i59,94 gekennzeichnet), keine Änderung an `bluray.rs` nötig, und ffmpeg darf als
fertiger GPL-Build mit (CHG-002 entfällt). Ein Verkauf im Store bleibt mit GPL möglich.

## Problem
Die Blu-ray-Pipeline nutzt x264 (`bluray-compat`, High@4.1). x264 ist GPL – mitgeliefert
würde die ganze App GPL-pflichtig bzw. die Aggregation fraglich.

## Optionen
| Option | Pro | Contra |
|---|---|---|
| Blu-ray im Store weglassen | einfach, kein Lizenzrisiko | Feature fehlt |
| App unter GPL stellen | x264 bleibt, beste Qualität | eigener Code muss GPL sein |
| Hardware-Encoder (h264_nvenc / qsv / amf) | LGPL-tauglich, schnell | nicht auf jedem PC, BD-Konformität prüfen |
| Windows Media Foundation (h264_mf) | auf jedem Windows vorhanden, LGPL-tauglich | Qualität/Steuerung schwächer, BD-Konformität prüfen |

## Testergebnis Media Foundation (07.11.2026)
ffmpeg `h264_mf` (Software-MFT von Windows, Patente über Windows lizenziert), Optionen
`-profile:v 100 -level 41 -rate_control pc_vbr -b:v 15M -maxrate 30M -g <fps> -bf 0 -scenario archive`:

| Material | Ergebnis | tsMuxeR | BD-Standard |
|---|---|---|---|
| 23,976p (Film) | High@4.0, 1080p, GOP 1 s, keine B-Frames | ok, 1080p23.976 | ✅ |
| 25p / 29,97p | Stream bleibt progressiv (kein «fake interlaced» möglich) | ok, aber **1080p25** | ❌ nicht im Standard, Player-abhängig |
| 25p → 720p50 (Bilder verdoppelt) | High@3.2, 1280×720p50 | ok, 720p50 | ✅ (aber nur 720p) |

- Hardware-Pfad (`-hw_encoding 1`) auf diesem PC nicht verfügbar → Software-MFT reicht, ist schnell
  (12 s 720p50 in ~2 s; x264 medium 1080p in ~5 s).
- Folge für MF: Handy-/Kamera-Videos (25/30 fps, der Normalfall) gäbe es nur in 720p, wenn die
  Disc standardkonform sein soll. Volles 1080 nur bei 24p-Material.
- x264 kann 25/30p sauber als 1080i50/1080i59,94 kennzeichnen (heutige Pipeline) → volle Auflösung.

## Aufgaben
- [x] Entscheid treffen und hier festhalten
- [x] MF getestet (siehe oben) – verworfen wegen 720p-Einschränkung
- [x] Pipeline bleibt bei x264 (keine Änderung)

## Fertig, wenn
Entscheid dokumentiert und Blu-ray-Pipeline lizenzkonform.
