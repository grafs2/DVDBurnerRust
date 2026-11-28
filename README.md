# DVDBurnie (Repo DVDBurnerRust)

Brennsoftware in Rust für Daten-Discs, Video-DVDs (TV-Player), Blu-rays und Audio-CDs.
Orchestriert ffmpeg, dvdauthor, tsMuxeR und IMAPI2/xorriso.

Burning software written in Rust for data discs, video DVDs (TV players), Blu-rays and
audio CDs. Available in the Microsoft Store as **DVDBurnie**.

```powershell
cargo run -p burner-cli -- doctor
cargo run -p burner-cli -- dvd --title Ferien --out ferien.iso --dry-run clip.mp4
```

Siehe `CLAUDE.md`, `docs/PRD.md`, `docs/architecture.md`.

## License

Copyright (C) 2026 Stefan Graf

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
