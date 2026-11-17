# CHG-008 – Hintergrundmusik beim Brennen + Mini-Player

**Status:** ✅ erledigt – beim echten Brennen getestet (07.11.2026)

## Ziel
Während des Brennens läuft im Hintergrund Musik aus einer Endlos-Playlist. Dazu ein
minimaler Mini-Player im Retro-Stil (wie früher Winamp) oben neben dem App-Titel.

## Musik
- Quelle: Ordner `app/ui/mp3/` (vorher `mp3/`); heute 3 Lieder:
  - `Burn It To A DVD.mp3`
  - `from memories to dvd.mp3`
  - `laser beam.mp3`
- Umgesetzt: Die Lieder werden mit dem Frontend in die Exe eingebettet (+ ca. 14 MB, gleicher
  Ursprung → Equalizer ohne CORS-Probleme). Neues Lied: Datei dort ablegen und in `SONGS`
  in `app.js` eintragen.

## Verhalten
- Klick auf **«Brennen»** (nach der Bestätigung im Dialog) → ein Lied startet automatisch
- Endlos-Playlist: nach Liedende folgt das nächste, nach dem letzten wieder das erste
- Liedwahl zufällig (Start und jedes nächste Lied; nicht zweimal dasselbe direkt hintereinander)
- Musik läuft **nur beim Brennen**, nicht beim reinen «Nur ISO»
- Brennen fertig, fehlgeschlagen oder abgebrochen → Musik stoppt (sanft ausblenden)
- Nutzer kann jederzeit selbst Start/Stop/Next drücken, auch ausserhalb des Brennens
- «Stop» während des Brennens bleibt bis zum Ende des Jobs gestoppt

## Mini-Player (UI)
- Position: Header, direkt rechts neben dem Logo «DVDBURNIE»
- Minimal, im Neon-Horizon-Stil der App:
  - Knöpfe: ▶ Start · ■ Stop · ⏭ Next
  - Laufschrift oder kurzer Text mit dem aktuellen Liedtitel (Dateiname ohne `.mp3`)
  - **Equalizer-Graph**: kleine Balkenanzeige (ca. 10–16 Balken) mit Live-Pegeln, wie Winamp
- Kein Lautstärkeregler, keine Playlist-Ansicht (bewusst minimal)

## Technik (Vorschlag)
- Wiedergabe im WebView mit `<audio>` (MP3 kann WebView2 nativ, kein externes Tool nötig)
- Pegel: Web Audio API – `AudioContext` + `AnalyserNode` (`getByteFrequencyData`),
  Balken per `<canvas>` oder `div`s mit `requestAnimationFrame`
- Start an `runJob(... burn ...)` koppeln; Stopp im `finally` von `runJob`
- Browser-Mock: funktioniert gleich (Audio im Browser)

## Entscheide
- Rechte: alle Lieder sind vom Nutzer selbst → dürfen mitgeliefert werden
- Nur beim Brennen, nicht bei «Nur ISO»
- Nichts merken: jeder Brennvorgang startet die Musik neu (kein `localStorage`)
- Zufällige Liedwahl

## Fertig, wenn
Beim Brennen startet automatisch ein Lied, die Playlist läuft endlos, der Mini-Player
zeigt Titel und animierte Pegel, Start/Stop/Next funktionieren, und am Jobende stoppt die Musik.
