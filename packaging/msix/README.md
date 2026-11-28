# MSIX-Testpaket (backlog CHG-001)

| Datei | Zweck |
|---|---|
| `AppxManifest.xml` | Manifest (Full-Trust-Win32-App, `runFullTrust`), Platzhalter `__VERSION__`/`__PUBLISHER__` |
| `Assets/` | Logos, erzeugt aus `app/src-tauri/icons/icon.png` mit `make_assets.py` |
| `build-msix.ps1` | Release-Build → Layout `target\msix\layout` → `makeappx` → `.msix` |

## Bauen

```powershell
powershell -ExecutionPolicy Bypass -File packaging\msix\build-msix.ps1
```

Voraussetzung: Windows SDK (`makeappx.exe`, `signtool.exe` unter
`C:\Program Files (x86)\Windows Kits\10\bin\<Version>\x64`).

Ins Paket kommen unter `tools\`: `tsMuxeR.exe`, `dvdstyler\` (dvdauthor, spumux, DLLs),
`fonts\` und ffmpeg/ffprobe (aus `-FfmpegDir` oder PATH). **Achtung:** der winget-Build von
ffmpeg ist GPL – nur für lokale Tests, nicht verteilen (CHG-002).

## Signieren

Das Skript signiert immer mit einem selbst erstellten Testzertifikat
(`CN=DVDBurnerRust Test`, gleich wie `Publisher` im Manifest). Es wird beim ersten Lauf
erzeugt und in `packaging/msix/.cert/` abgelegt (gitignored, nicht löschen – sonst muss
der Test-PC dem neuen Zertifikat wieder vertrauen). Unsignierte Pakete lehnt Windows ab,
sobald sie eine eigene Exe enthalten (0x80073D2B).

## Auf dem Test-PC installieren

Der Ordner `target\msix\DVDBurnie-Test\` enthält alles: `.msix`, `.cer`,
`install-test.ps1`, `LIES-MICH.txt`. Auf den Test-PC kopieren und `install-test.ps1`
ausführen – es fragt einmal nach Adminrechten, trägt das Zertifikat in
`LocalMachine\TrustedPeople` ein und installiert bzw. aktualisiert die App.
`install-test.ps1 -Uninstall` entfernt App und Zertifikat.

Für den Store signiert Microsoft beim Einreichen; dann liefert Partner Center
`Identity Name` und `Publisher`.

## Store-Paket (CHG-007)

1. In Partner Center den App-Namen reservieren, dann unter *Product management →
   Product identity* die drei Werte ablesen.
2. `store-identity.example.json` nach `store-identity.json` kopieren und
   `identityName` (Package/Identity/Name), `publisher` (`CN=…`) und
   `publisherDisplayName` eintragen.
3. Bauen (Version muss auf `.0` enden, bei jedem Upload höher als die letzte):

   ```powershell
   powershell -ExecutionPolicy Bypass -File packaging\msix\build-msix.ps1 -Store -Version 1.0.0.0
   ```

   Ergebnis: `target\msix\store\DVDBurnie_<Version>_x64.msixupload` (unsigniert –
   Microsoft signiert nach der Zertifizierung) plus die `.msix` daneben für den WACK-Test
   (`appcert.exe`, Windows App Certification Kit, braucht Adminrechte).
