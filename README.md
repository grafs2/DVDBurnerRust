# DVDBurnie (Repo DVDBurnerRust)

Brennsoftware in Rust für Daten-Discs, Video-DVDs (TV-Player) und Blu-rays.
Orchestriert ffmpeg, dvdauthor, tsMuxeR und IMAPI2/xorriso.

```powershell
cargo run -p burner-cli -- doctor
cargo run -p burner-cli -- dvd --title Ferien --out ferien.iso --dry-run clip.mp4
```

Siehe `CLAUDE.md`, `docs/PRD.md`, `docs/architecture.md`.
