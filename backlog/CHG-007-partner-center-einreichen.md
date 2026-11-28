# CHG-007 – Partner-Center-Konto, Prüfung und Einreichen

**Status:** ✅ erledigt – Version 1.0.0 eingereicht, zertifiziert und live im Store (28.11.2026) · **Abhängig von:** CHG-004, CHG-005, CHG-006

## Aufgaben
- [x] Konto im Microsoft Partner Center anlegen (Einzelperson: meines Wissens inzwischen
      gratis, früher ca. 19 USD; Firma ca. 99 USD – aktuell prüfen)
- [x] App-Namen reservieren: «DVDBurnie», Identität `SteveStar.DVDBurnie` (`packaging/msix/store-identity.json`)
- [ ] Optional für das nächste Update: WACK lokal auf das Paket laufen lassen (für 1.0.0 nicht gemacht, Store-Zertifizierung trotzdem bestanden)
- [x] Paket hochladen (`build-msix.ps1 -Store -Version 1.0.0.0` → `.msixupload`), Store-Eintrag ausfüllen, einreichen
- [x] Zertifizierung abwarten (meist 1–3 Tage); typische Ablehnungsgründe vorher prüfen:
      Absturz beim Start, fehlende Datenschutz-URL, Nachladen von Programmen, irreführende Beschreibung

## Fertig, wenn
App ist im Store veröffentlicht. ✅

## Für Updates
Jede neue Einreichung braucht eine höhere Version (Cargo-Version + `-Version x.y.z.0`).
