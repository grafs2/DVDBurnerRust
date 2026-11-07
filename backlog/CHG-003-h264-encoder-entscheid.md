# CHG-003 – Entscheid H.264-Encoder für Blu-ray

**Status:** ⬜ offen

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

## Aufgaben
- [ ] Entscheid treffen und hier festhalten
- [ ] Falls MF/Hardware: Test, ob tsMuxeR + BD-Player den Stream akzeptieren (Level 4.1, GOP, Bitrate)
- [ ] Pipeline (`bluray.rs`) entsprechend anpassen, Fallback-Logik

## Fertig, wenn
Entscheid dokumentiert und Blu-ray-Pipeline lizenzkonform.
