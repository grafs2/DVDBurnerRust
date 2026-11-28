# CHG-005 – Lizenzen, THIRD_PARTY_NOTICES, Patente

**Status:** 🟡 grösstenteils erledigt · **Abhängig von:** –

## Stand (07.11.2026)
- `LICENSE` (GPL-3.0, offizieller Text), `license = "GPL-3.0-or-later"` im Workspace
- `app/ui/THIRD_PARTY_NOTICES.md`, erzeugt aus Tool-Manifest + `cargo metadata`
  (`python packaging/make_notices.py .`): Tools, DLLs, Schriften, Musik, 235 Rust-Crates
  (alle MIT/Apache/BSD/Zlib o. ä., keine Konflikte)
- «ⓘ»-Dialog in der App: Version, GPL-Hinweis, Drittkomponenten, GPL-Lizenztext
- Notices + LICENSE liegen auch im MSIX-Stammordner

## Noch offen
- [ ] Kontakt für das Quellcode-Angebot festlegen (heute: «siehe Support im Store-Eintrag»)
      → zusammen mit CHG-006 (Support-Kontakt)
- [ ] Einfachste GPL-Erfüllung: eigenen Quellcode öffentlich machen (GitHub-Repo `grafs2/DVDBurnerRust`;
      README mit Lizenzabschnitt, Musik/Logo «all rights reserved» ✅ 28.11.2026, Public-Schalten offen) und dort
      die Quellpakete von FFmpeg (Commit bf1b838f2a + gyan-Bibliotheken), dvdauthor 0.7.2 und
      der DVDStyler-3.2.1-Bibliotheken spiegeln
- [ ] Lizenz von dvdauthor (GPL-2.0-or-later?) im Quellpaket nachprüfen
- [ ] Rust-Crate-Lizenztexte vollständig beilegen (heute nur Liste) – z. B. `cargo about`

## Aufgaben
- [x] `THIRD_PARTY_NOTICES` mit Lizenztext + exakter Version je Komponente:
  - ffmpeg (GPL-3.0, Build gyan.dev inkl. x264), dvdauthor/spumux (GPL-2+), tsMuxeR (Apache 2.0),
    Schriften (SIL OFL 1.1 bzw. Apache 2.0)
  - Rust-Crates (Liste aus `cargo metadata`)
- [ ] Für GPL/LGPL-Tools: Link zum exakten Quellcode oder schriftliches Angebot
- [x] Eigene App-Lizenz / Nutzungsbedingungen festlegen
- [x] Notices in der App erreichbar machen (z. B. «Über»-Dialog)
- [ ] Patente: MPEG-2/AC3 frei; H.264/HEVC-Decoding und H.264-Encoding vor einem
      **kostenpflichtigen** Verkauf rechtlich prüfen lassen

## Fertig, wenn
Alle mitgelieferten Komponenten sind mit Lizenz, Version und Quellcode-Hinweis dokumentiert.
