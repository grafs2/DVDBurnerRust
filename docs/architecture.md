# Architektur

```
            ┌────────────┐   ┌──────────────┐
Frontends   │ burner-cli │   │ Tauri-GUI    │  (später)
            └─────┬──────┘   └──────┬───────┘
                  └────────┬────────┘
                    burner-core
   ┌──────────────┬────────┴──────┬───────────────┬──────────────┐
   │ job          │ pipeline      │ tools         │ burn         │
   │ DiscJob,     │ plant Schritte│ findet ffmpeg,│ Trait Burner │
   │ DiscKind,    │ → Vec<Planned │ dvdauthor, …  │ ├ Imapi2 (win)│
   │ MediaSize    │   Command>    │               │ └ Xorriso     │
   └──────────────┴───────┬───────┴───────────────┴──────────────┘
                          │
                     runner: führt PlannedCommands aus (oder Dry-Run)
```

## Pipelines

**Daten-Disc**
1. (Windows) IMAPI2FS `IFileSystemImage` → Stream → `IDiscFormat2Data::Write`
2. (sonst) `xorriso -as mkisofs -J -R -udf -V LABEL -o out.iso <src>` → brennen

**Video-DVD**
1. `ffprobe` je Eingabe → Dauer, Auflösung, Seitenverhältnis
2. Bitrate berechnen (`capacity::video_bitrate_kbps`)
3. `ffmpeg -target pal-dvd -b:v <kbps>k -aspect 16:9 … title_N.mpg`
4. `dvdauthor -o dvd/ -t -c 0,5:00,10:00,… title_*.mpg` und `dvdauthor -o dvd/ -T`
5. Image: `xorriso -as mkisofs -dvd-video -V TITLE -o out.iso dvd/`
   (Windows: IMAPI2FS mit UDF 1.02 + ISO 9660)
6. Brennen

**Blu-ray**
1. `ffprobe`
2. Falls nötig `ffmpeg` → H.264 High@4.1, 1080p, AC3
3. `tsMuxeR job.meta out.iso` (meta-Datei mit `--blu-ray` und Tracks)
4. Brennen

## Designentscheide

- **PlannedCommand statt direkter Prozessaufrufe** – Testbarkeit, Dry-Run,
  später Fortschritts-Parsing pro Schritt.
- **Windows-Brennen über IMAPI2** – im OS enthalten, kein Fremd-Binary, kennt
  alle Medientypen. Zugriff via `windows`-Crate (`Win32::Storage::Imapi`).
- **Kein eigenes UDF** – IMAPI2FS bzw. xorriso können UDF 1.02/2.50.
