"""Generate app/ui/THIRD_PARTY_NOTICES.md from packaging/tools-manifest.json,
the bundled UI fonts and `cargo metadata` (Rust crates of the GUI).

    python packaging/make_notices.py .
"""
import json
import subprocess
import sys
from pathlib import Path

root = Path(sys.argv[1] if len(sys.argv) > 1 else '.').resolve()
manifest = json.loads((root / 'packaging' / 'tools-manifest.json').read_text(encoding='utf-8'))
version = '0.1.0'

meta = json.loads(subprocess.run(
    ['cargo', 'metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc'],
    cwd=root, capture_output=True, encoding='utf-8', check=True).stdout)
pkgs = {p['id']: p for p in meta['packages']}
nodes = {n['id']: n for n in meta['resolve']['nodes']}
gui = next(p['id'] for p in meta['packages'] if p['name'] == 'burner-gui')
# Normal (non-dev, non-build) dependency closure of the GUI binary.
seen, todo = set(), [gui]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    for d in nodes[i]['deps']:
        if any(k['kind'] is None for k in d['dep_kinds']):
            todo.append(d['pkg'])
crates = sorted((pkgs[i] for i in seen if pkgs[i]['source']), key=lambda p: (p['name'], p['version']))

L = []
w = L.append
w('# DVDBurner – Lizenzen und Drittkomponenten\n')
w(f'DVDBurner {version} · Copyright (C) 2026 die DVDBurner-Autoren\n')
w('DVDBurner ist freie Software: Sie können es unter den Bedingungen der **GNU General Public '
  'License, Version 3 oder (nach Ihrer Wahl) jeder späteren Version**, weitergeben und/oder '
  'verändern. Das Programm wird OHNE JEDE GEWÄHRLEISTUNG bereitgestellt. Der vollständige '
  'Lizenztext liegt als `LICENSE` im Programmordner.\n')
w('DVDBurner ruft die folgenden Programme als **eigenständige Prozesse** auf; sie liegen im '
  'Ordner `tools\\` und stehen unter ihren eigenen Lizenzen.\n')
w('## Mitgelieferte Programme und Bibliotheken\n')
w('| Komponente | Version | Lizenz | Quellcode |')
w('|---|---|---|---|')
for c in manifest['components']:
    if c['name'].startswith('Font '):
        continue
    w(f"| {c['name']} | {c['version']} | {c['license']} | {c['source']} |")
w('')
w('### Quellcode (GPL/LGPL)\n')
w('Für die unter GPL bzw. LGPL stehenden Komponenten (FFmpeg inkl. x264/x265 und der übrigen '
  'eingebundenen Bibliotheken, dvdauthor/spumux, FriBidi, libiconv) erhalten Sie den '
  'vollständigen, entsprechenden Quellcode der hier verwendeten Versionen auf Anfrage – '
  'mindestens drei Jahre lang ab der letzten Verteilung dieser Version, zum Selbstkostenpreis '
  'des Datenträgers bzw. kostenlos per Download. Kontakt: siehe «Support» im Store-Eintrag. '
  'Die Liste der in FFmpeg eingebauten Bibliotheken steht in '
  '`tools\\licenses\\ffmpeg-gyan-README.txt`.\n')
w('## Schriften\n')
w('Alle Schriften stammen aus github.com/google/fonts. SIL Open Font License 1.1 (OFL) bzw. '
  'Apache License 2.0; die Lizenztexte liegen jeweils neben den Schriftdateien.\n')
w('| Schrift | Verwendung | Lizenz |')
w('|---|---|---|')
for name, lic in [('Orbitron', 'OFL-1.1'), ('Rajdhani', 'OFL-1.1'), ('Share Tech Mono', 'OFL-1.1')]:
    w(f'| {name} | Programmoberfläche | {lic} |')
for c in manifest['components']:
    if c['name'].startswith('Font '):
        w(f"| {c['name'][5:]} | DVD-Menüs | {c['license']} |")
w('')
w('## Musik\n')
w('Die Lieder des Brenn-Players («Burn It To A DVD», «from memories to dvd», «laser beam») '
  'sind eigene Werke der DVDBurner-Autoren.\n')
w('## Windows-Komponenten\n')
w('Brennen und ISO-Images über Windows IMAPI2; Oberfläche über Microsoft Edge WebView2 '
  '(Bestandteil von Windows). Diese Komponenten werden nicht mitgeliefert.\n')
w(f'## Rust-Bibliotheken ({len(crates)})\n')
w('In `dvdburner.exe` einkompiliert. Lizenztexte: jeweils im Quellpaket auf crates.io.\n')
w('| Crate | Version | Lizenz |')
w('|---|---|---|')
for p in crates:
    w(f"| {p['name']} | {p['version']} | {p.get('license') or 'siehe Paket'} |")
w('')

out = root / 'app' / 'ui' / 'THIRD_PARTY_NOTICES.md'
out.write_text('\n'.join(L), encoding='utf-8')
print(out, len(crates), 'crates')
