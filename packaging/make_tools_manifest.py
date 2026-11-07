import hashlib
import json
import sys
from pathlib import Path

root = Path(sys.argv[1])
tools = root / 'tools'


def sha(p):
    return hashlib.sha256((tools / p).read_bytes()).hexdigest()


def files(*paths):
    return [{'path': p, 'sha256': sha(p)} for p in paths]


fonts = [
    ('Press Start 2P', 'PressStart2P', 'OFL-1.1'), ('VT323', 'VT323', 'OFL-1.1'),
    ('Monoton', 'Monoton', 'OFL-1.1'), ('Audiowide', 'Audiowide', 'OFL-1.1'),
    ('Bungee', 'Bungee', 'OFL-1.1'), ('Russo One', 'RussoOne', 'OFL-1.1'),
    ('Bangers', 'Bangers', 'OFL-1.1'), ('Share Tech Mono', 'ShareTechMono', 'OFL-1.1'),
    ('Righteous', 'Righteous', 'OFL-1.1'), ('Yellowtail', 'Yellowtail', 'Apache-2.0'),
    ('Permanent Marker', 'PermanentMarker', 'Apache-2.0'),
]

dvd_dlls = ['libfontconfig-1.dll', 'libfreetype-6.dll', 'libfribidi-0.dll', 'libiconv-2.dll',
            'liblzma-5.dll', 'libpng14-14.dll', 'libxml2-2.dll', 'zlib1.dll']

manifest = {
    '_comment': 'Everything that goes into tools\\ of the package. build-msix.ps1 copies exactly '
                'these files from the local tools\\ folder and checks the SHA256. '
                'Licenses/sources: THIRD_PARTY_NOTICES.md',
    'components': [
        {
            'name': 'FFmpeg (ffmpeg, ffprobe)', 'version': '9.0.1, gyan.dev essentials build',
            'license': 'GPL-3.0-or-later',
            'source': 'https://github.com/FFmpeg/FFmpeg/commit/bf1b838f2a',
            'origin': 'winget install Gyan.FFmpeg.Essentials (https://www.gyan.dev/ffmpeg/builds/)',
            'files': files('ffmpeg.exe', 'ffprobe.exe', 'licenses/ffmpeg-gyan-LICENSE.txt',
                           'licenses/ffmpeg-gyan-README.txt'),
        },
        {
            'name': 'dvdauthor, spumux', 'version': '0.7.2 (aus DVDStyler 3.2.1)',
            'license': 'GPL-2.0-or-later',
            'source': 'https://sourceforge.net/projects/dvdauthor/ , https://sourceforge.net/projects/dvdstyler/files/dvdstyler/3.2.1/',
            'origin': 'DVDStyler-3.2.1 installer, innoextract -I app\\bin',
            'files': files('dvdstyler/dvdauthor.exe', 'dvdstyler/spumux.exe', 'dvdstyler/fonts.conf'),
        },
        {
            'name': 'Laufzeitbibliotheken von dvdauthor (fontconfig, FreeType, FriBidi, libiconv, liblzma, libpng, libxml2, zlib)',
            'version': 'wie in DVDStyler 3.2.1',
            'license': 'fontconfig: MIT-artig; FreeType: FTL; FriBidi: LGPL-2.1-or-later; libiconv: LGPL-2.1-or-later; '
                       'liblzma: 0BSD/public domain; libpng: libpng-2.0; libxml2: MIT; zlib: Zlib',
            'source': 'https://sourceforge.net/projects/dvdstyler/files/dvdstyler/3.2.1/',
            'origin': 'DVDStyler-3.2.1 installer, innoextract -I app\\bin',
            'files': files(*[f'dvdstyler/{d}' for d in dvd_dlls]),
        },
        {
            'name': 'tsMuxeR', 'version': '2.7.0', 'license': 'Apache-2.0',
            'source': 'https://github.com/justdan96/tsMuxer/releases/tag/2.7.0',
            'origin': 'tsMuxer-2.7.0-win64.zip',
            'files': files('tsMuxeR.exe'),
        },
    ] + [
        {
            'name': f'Font {name}', 'version': 'google/fonts (Stand 11.2026)', 'license': lic,
            'source': 'https://github.com/google/fonts',
            'origin': 'github.com/google/fonts',
            'files': files(f'fonts/{stem}-Regular.ttf',
                           f'fonts/{stem}-OFL.txt' if lic == 'OFL-1.1' else f'fonts/{stem}-LICENSE.txt'),
        }
        for name, stem, lic in fonts
    ],
}
out = root / 'packaging' / 'tools-manifest.json'
out.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + '\n', encoding='utf-8')
print(out, sum(len(c['files']) for c in manifest['components']), 'files')
