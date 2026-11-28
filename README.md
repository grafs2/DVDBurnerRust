<p align="center">
  <img src="app/src-tauri/icons/icon.png" width="128" alt="DVDBurnie icon">
</p>

<h1 align="center">DVDBurnie</h1>

<p align="center">
  <b>Burn video DVDs, Blu-rays, audio CDs and data discs that simply work – drag &amp; drop, done.</b><br>
  Free and open source disc burning for Windows, written in Rust.
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9N61G0XKK3M0">
    <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get it from Microsoft">
  </a>
</p>

<p align="center">
  <img src="packaging/store/screenshots/01-video-dvd.png" width="800" alt="DVDBurnie – video DVD with live capacity check">
</p>

---

DVDBurnie turns your videos, music and files into discs that play in the living-room DVD
player, the standalone Blu-ray player or the car stereo.

Drop your holiday clips, phone videos or digitised home movies into the window. DVDBurnie
checks every file, converts it to the right format (PAL DVD-Video or 1080 Blu-ray), fixes
portrait and unusual aspect ratios with black bars, adds chapters and shows you **live** how
full the disc gets and what picture quality to expect. If it does not fit, you know before
you waste a blank.

## Why DVDBurnie?

- **Discs that play on real players** – not just on a PC. Output follows the DVD-Video,
  Blu-ray (BDMV) and Red Book audio CD specifications.
- **Know before you burn** – live capacity bar, automatic bitrate calculation and a final
  check before anything is written. Free disk space for temporary files is checked too.
- **One clear window** – no wizard maze. Drag &amp; drop, reorder, rename, burn.
- **Everything included** – ffmpeg, dvdauthor and tsMuxeR ship with the app. Nothing else
  to install, nothing downloaded at runtime.
- **Private by design** – no account, no ads, no telemetry, works fully offline.
- **No admin rights needed** – installs from the Microsoft Store like any other app.
- **Free and open source** – GPL-3.0-or-later.

## Features

### 📀 Video DVD

- Autoplay (starts right away) or a **real DVD menu** with "Play all", up to 8 titles per
  page and paging
- **11 menu designs** – from Classic to 80s/90s retro looks like Neon Highway, VHS Recorder,
  Arcade, Teletext or Saturday Cartoons – or your own photo as background
- Large live menu preview; rename titles right in the list
- Automatic 16:9 / 4:3, letterbox and pillarbox for phone and odd-sized videos
- Chapters every 5 or 10 minutes; DVD-5 and DVD-9
- PAL DVD-Video (720×576, MPEG-2, AC3) for standard TV DVD players

<p align="center">
  <img src="packaging/store/screenshots/02-menu-editor.png" width="49%" alt="Menu editor with live preview">
  <img src="packaging/store/screenshots/03-menu-designs.png" width="49%" alt="11 menu designs">
</p>

### 💿 Blu-ray

- Unencrypted BDMV discs for standalone Blu-ray players, 1080p/1080i H.264 + AC3
- Mixed sources (phone, camera, 25 / 30 fps) end up in **one playlist with chapters**
- BD-25 and BD-50 with automatic bitrate calculation

### 🎵 Audio CD

- Classic CD-DA for every CD player – from MP3, FLAC, AAC/M4A, WAV, OGG, Opus, WMA, AIFF …
- **CD-Text** (album, artist, titles), **ISRC** and **UPC/EAN**, read automatically from the
  file tags
- Standard 2-second pauses, gapless, or your own pause per track
- Listen to every track before burning; save as BIN/CUE

### 🗂️ Data disc &amp; ISO

- Files and folders onto CD, DVD or Blu-ray (ISO 9660 + Joliet / UDF)
- Burn existing `.iso` images, or only create the image
- Erase rewritable media (CD-RW, DVD-RW), quick or full

### ✨ And also

- Step-by-step progress with remaining time; cancel at any point before burning starts
- Optional retro background music while burning, with a mini player in the header
- English user interface; numbers and dates follow your system language

<p align="center">
  <img src="packaging/store/screenshots/06-bluray.png" width="49%" alt="Blu-ray tab">
  <img src="packaging/store/screenshots/07-audio-cd.png" width="49%" alt="Audio CD tab">
</p>
<p align="center">
  <img src="packaging/store/screenshots/04-burn-confirm.png" width="49%" alt="Burn confirmation">
  <img src="packaging/store/screenshots/05-burn-progress.png" width="49%" alt="Burn progress">
</p>

## Installation

Get DVDBurnie from the **[Microsoft Store](https://apps.microsoft.com/detail/9N61G0XKK3M0)**.

Requirements:

- Windows 10 version 2004 (build 19041) or later, x64
- An optical disc burner (internal or USB); a Blu-ray burner for Blu-ray discs
- Recommended: 8 GB RAM and free disk space of up to twice the disc size for temporary files

Copy-protected discs (CSS/AACS) are not supported and never will be.

## How it works

DVDBurnie does not reinvent the wheel – it **orchestrates** proven tools and operating-system
APIs and adds the pipeline, validation and a simple interface on top.

| Task | Tool |
|---|---|
| Analyse media | `ffprobe` |
| Transcode (MPEG-2 PAL / H.264, PCM for audio CDs) | `ffmpeg` |
| DVD-Video structure (`VIDEO_TS`) and menu buttons | `dvdauthor`, `spumux` |
| Blu-ray structure (`BDMV`, M2TS, MPLS/CLPI) | `tsMuxeR` |
| Build images and burn on Windows | IMAPI2 / IMAPI2FS (COM) |
| Build images and burn on Linux/macOS | `xorriso` (planned) |

All external tools run as separate processes. The pipeline only *plans* commands
(`PlannedCommand`), a runner executes them – so every step is unit-testable without
blanks or installed tools.

## Building from source

```text
Cargo.toml              Workspace
crates/burner-core/     Library: job model, pipeline, tool discovery, burner backends
crates/burner-cli/      Command-line interface (`burner`)
app/src-tauri/          Tauri v2 GUI (binary `dvdburnie`)
app/ui/                 Static frontend (HTML/CSS/JS, no bundler)
packaging/              MSIX packaging, tool manifest, Store assets
docs/                   Requirements and architecture
```

Prerequisites: Rust (stable) and, for real runs, the tools from the table above in your
`PATH` or in `./tools/`. `burner doctor` shows what is missing.

```powershell
cargo build
cargo test
cargo run -p burner-cli -- doctor
start-gui.bat                      # run the GUI
```

The CLI covers everything the app does and is handy for testing. `--dry-run` only prints
the planned external commands:

```powershell
cargo run -p burner-cli -- dvd --title Holiday --out holiday.iso --dry-run clip1.mp4 clip2.mov
cargo run -p burner-cli -- dvd --title Holiday --menu-theme vhs -o holiday.iso a.mp4 b.mp4
cargo run -p burner-cli -- bluray --title Holiday --media bd25 -o holiday_bd.iso video.mp4
cargo run -p burner-cli -- audio --title "Mix" --performer "Various" -o album.cue C:\Music\Album
cargo run -p burner-cli -- data --label PHOTOS --out photos.iso C:\Pictures\2025
cargo run -p burner-cli -- burn --drive D: photos.iso
```

See [`docs/PRD.md`](docs/PRD.md) and [`docs/architecture.md`](docs/architecture.md) for
details.

## Privacy

DVDBurnie does not collect, store or transmit any personal data and makes no network
connections. See [`docs/privacy.md`](docs/privacy.md).

## License

Copyright (C) 2026 Stefan Graf (SteveStar)

The source code of DVDBurnie is free software: you can redistribute it and/or modify it
under the terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later version.
It is distributed WITHOUT ANY WARRANTY; see [`LICENSE`](LICENSE) for details.

**Not covered by the GPL – all rights reserved:**

- the music in `app/ui/mp3/` (burn music player)
- the name "DVDBurnie", the app icon and logos (`app/src-tauri/icons/`,
  `packaging/msix/Assets/`, `packaging/store/`) and the Store screenshots

These may be redistributed only unmodified as part of DVDBurnie or a build of this
repository. Forks must use their own name and logo.

Bundled third-party tools (FFmpeg, dvdauthor, tsMuxeR) and fonts keep their own licences;
see [`app/ui/THIRD_PARTY_NOTICES.md`](app/ui/THIRD_PARTY_NOTICES.md).
