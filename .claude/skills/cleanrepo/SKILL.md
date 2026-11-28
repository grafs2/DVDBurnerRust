---
name: cleanrepo
description: Free disk space in this repo by deleting regenerable build output and leftover test files (cargo target/, work/, test ISOs, MPG/M2TS outputs) while keeping bundled tools, the signing certificate and all source. Use when the user says "cleanrepo", "aufräumen", "Speicher freigeben", "unbenötigte Dateien löschen" or the repo has grown to several GB.
---

# cleanrepo – Repo aufräumen

Ziel: Platz freigeben, ohne etwas zu löschen, das nicht automatisch wieder entsteht.
Mit dem Nutzer auf Deutsch kommunizieren (Schweizer Schreibweise, kein ß).

## 1. Bestandsaufnahme

```powershell
Get-ChildItem -Force | ForEach-Object { $s = if ($_.PSIsContainer) { (Get-ChildItem $_.FullName -Recurse -Force -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum } else { $_.Length }; [pscustomobject]@{Name=$_.Name; MB=[math]::Round($s/1MB,1)} } | Sort-Object MB -Descending | Format-Table -AutoSize
git status --short --ignored
```

Gelöscht werden darf nur, was **ignoriert** (`!!`) ist und in der Liste unten steht.
Nie getrackte Dateien und nie uncommittete Änderungen (`M`, `??`) anfassen.

## 2. Löschen (ohne Rückfrage)

| Pfad | Warum entbehrlich |
|---|---|
| `target/` | Cargo-Build-Ausgabe (debug, release, `target/msix`). Zuerst `cargo clean`, dann Rest entfernen |
| `work/` | Zwischendateien von CLI-Testläufen (MKV, Meta, VOB …) |
| `*.iso`, `*.mpg`, `*.m2ts` im Repo (ausserhalb von `tools/`) | Test-Ausgaben |
| `Cargo.lock.bak`, `.DS_Store` | Abfall |

```powershell
cargo clean
Remove-Item -Recurse -Force target, work -ErrorAction SilentlyContinue
Get-ChildItem -Recurse -Force -File -Include *.iso,*.mpg,*.m2ts,Cargo.lock.bak,.DS_Store | Where-Object { $_.FullName -notmatch '\\tools\\|\\.git\\' } | Remove-Item -Force
```

Vor dem Löschen kurz in `work/` und die Testdateien schauen: Liegt dort etwas, das nicht
nach Testausgabe aussieht (z. B. eigene Videos/Fotos des Nutzers), **erst nachfragen**.

## 3. Nie löschen

- `tools/` – mitgelieferte ffmpeg/ffprobe/tsMuxeR/dvdstyler/fonts/licenses (fürs MSIX nötig)
- `packaging/msix/.cert/` – Signier-Zertifikat, nicht reproduzierbar
- `app/src-tauri/gen/` – Tauri-Schemas
- `.git/`, `.claude/`, alles Getrackte

Findest du weitere grosse ignorierte Ordner, die hier nicht stehen: nicht löschen, sondern
dem Nutzer mit Grösse und Vermutung nennen und fragen.

## 4. Abschluss

Grösse erneut messen und dem Nutzer eine kurze Tabelle zeigen: was gelöscht wurde, wie viel,
vorher/nachher. Hinweisen, dass der nächste `cargo build` länger dauert und das Test-MSIX mit
`packaging\msix\build-msix.ps1` neu gebaut werden kann.
