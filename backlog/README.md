# Backlog – Übersicht

Pro Change eine Datei (`CHG-xxx-*.md`). Status: ⬜ offen · 🟡 in Arbeit · ✅ erledigt · ⏸ zurückgestellt

Ziel der Changes 001–007: DVDBurnie im **Microsoft Store** veröffentlichen – ✅ **live seit 28.11.2026** (Version 1.0.0)
(siehe auch CLAUDE.md, Abschnitt «Ziel: Microsoft Store», Roadmap 9).

| ID | Change | Status | Abhängig von |
|---|---|---|---|
| [CHG-001](CHG-001-msix-testpaket.md) | MSIX-Testpaket bauen und lokal testen (Brennen + Tools im Container) | ✅ | – |
| [CHG-002](CHG-002-lgpl-ffmpeg.md) | Eigener LGPL-Build von ffmpeg/ffprobe – entfällt (App ist GPL) | ✅ | – |
| [CHG-003](CHG-003-h264-encoder-entscheid.md) | Entscheid H.264-Encoder für Blu-ray → App GPL, x264 bleibt | ✅ | – |
| [CHG-004](CHG-004-tools-im-paket.md) | Alle Tools und Schriften ins Paket (Sidecar unter `tools\`) | ✅ | 001, 002, 003 |
| [CHG-005](CHG-005-lizenzen-notices.md) | THIRD_PARTY_NOTICES, Quellcode-Angebot, eigene Lizenz, Patentprüfung | 🟡 | 002, 003 |
| [CHG-006](CHG-006-datenschutz-store-eintrag.md) | Datenschutzseite und Store-Eintrag (Texte, Screenshots, Icons, IARC) | ✅ | – |
| [CHG-007](CHG-007-partner-center-einreichen.md) | Partner-Center-Konto, Namen reservieren, WACK, Einreichen | ✅ | 004, 005, 006 |
| [CHG-008](CHG-008-brenn-musik-miniplayer.md) | Hintergrundmusik beim Brennen + Mini-Player mit Equalizer im Header | ✅ | – |

## Empfohlene Reihenfolge

1. Vorbedingung: App auf echten Rohlingen testen (DVD mit Menü, Blu-ray) – siehe Roadmap 5–7
2. CHG-001 (grösstes technisches Risiko zuerst)
3. CHG-002 + CHG-003
4. CHG-004, CHG-005, CHG-006
5. CHG-007
