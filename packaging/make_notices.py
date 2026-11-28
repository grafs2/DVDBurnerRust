"""Generate app/ui/THIRD_PARTY_NOTICES.md from packaging/tools-manifest.json,
the bundled UI fonts and `cargo metadata` (Rust crates of the GUI).

    python packaging/make_notices.py .
"""
import json
import subprocess
import sys
import tomllib
from pathlib import Path

root = Path(sys.argv[1] if len(sys.argv) > 1 else '.').resolve()
manifest = json.loads((root / 'packaging' / 'tools-manifest.json').read_text(encoding='utf-8'))
version = tomllib.loads((root / 'Cargo.toml').read_text(encoding='utf-8'))['workspace']['package']['version']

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
w('# DVDBurnie – Licences and third-party components\n')
w(f'DVDBurnie {version} · Copyright (C) 2026 the DVDBurnie authors\n')
w('DVDBurnie is free software: you can redistribute it and/or modify it under the terms of the '
  '**GNU General Public License, version 3 or (at your option) any later version**. The program '
  'is provided WITHOUT ANY WARRANTY. The full licence text is included as `LICENSE` in the '
  'program folder.\n')
w('DVDBurnie runs the following programs as **separate processes**; they are located in the '
  '`tools\\` folder and are covered by their own licences.\n')
w('## Bundled programs and libraries\n')
w('| Component | Version | Licence | Source code |')
w('|---|---|---|---|')
for c in manifest['components']:
    if c['name'].startswith('Font '):
        continue
    w(f"| {c['name']} | {c['version']} | {c['license']} | {c['source']} |")
w('')
w('### Source code (GPL/LGPL)\n')
w('For the components licensed under the GPL or LGPL (FFmpeg including x264/x265 and the other '
  'libraries built into it, dvdauthor/spumux, FriBidi, libiconv) you can obtain the complete '
  'corresponding source code of the versions used here on request – for at least three years '
  'from the last distribution of this version, for the cost of the storage medium or free of '
  'charge as a download. Contact: see "Support" in the Store listing. The list of libraries '
  'built into FFmpeg is in `tools\\licenses\\ffmpeg-gyan-README.txt`.\n')
w('## Fonts\n')
w('All fonts come from github.com/google/fonts, under the SIL Open Font License 1.1 (OFL) or the '
  'Apache License 2.0; the licence texts are next to the font files.\n')
w('| Font | Used for | Licence |')
w('|---|---|---|')
for name, lic in [('Orbitron', 'OFL-1.1'), ('Rajdhani', 'OFL-1.1'), ('Share Tech Mono', 'OFL-1.1')]:
    w(f'| {name} | User interface | {lic} |')
for c in manifest['components']:
    if c['name'].startswith('Font '):
        w(f"| {c['name'][5:]} | DVD menus | {c['license']} |")
w('')
w('## Music\n')
songs = sorted((f.stem for f in (root / 'app' / 'ui' / 'mp3').glob('*.mp3')), key=str.lower)
w('The songs of the burn music player (' + ', '.join(f'"{n}"' for n in songs) + ') '
  'are original works of the DVDBurnie authors. All rights reserved – they are not covered '
  'by the GPL and may only be used as part of DVDBurnie.\n')
w('## Windows components\n')
w('Burning and ISO images via Windows IMAPI2; user interface via Microsoft Edge WebView2 '
  '(part of Windows). These components are not bundled.\n')
w(f'## Rust libraries ({len(crates)})\n')
w('Compiled into `dvdburnie.exe`. Licence texts: in each source package on crates.io.\n')
w('| Crate | Version | Licence |')
w('|---|---|---|')
for p in crates:
    w(f"| {p['name']} | {p['version']} | {p.get('license') or 'see package'} |")
w('')

out = root / 'app' / 'ui' / 'THIRD_PARTY_NOTICES.md'
out.write_text('\n'.join(L), encoding='utf-8')
print(out, len(crates), 'crates')
