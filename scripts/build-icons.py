#!/usr/bin/env python3
"""Build assets/icons/icons.zst from the pinned Phosphor Icons package (MIT): the pictures motion graphics draw.

    python3 -I scripts/build-icons.py

One line an icon: its name, its search words, the outline and the area it encloses, as SVG path data in a 256 box.
The download stays in ~/.cache/nuzky/deps/icons (or $NUZKY_DEPS/icons). Needs the zstd command.
"""
import hashlib, os, re, subprocess, tarfile, urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / 'assets' / 'icons'
CACHE = Path(os.environ.get('NUZKY_DEPS', Path.home() / '.cache/nuzky/deps')) / 'icons'
URL = 'https://registry.npmjs.org/@phosphor-icons/core/-/core-2.1.1.tgz'
SHA256 = '313332be6190b724da24107addd781799b48bf76b13963f24501112ffe1baadd'


def package():
    CACHE.mkdir(parents=True, exist_ok=True)
    path = CACHE / URL.rsplit('/', 1)[1]
    if not path.is_file():
        data = urllib.request.urlopen(URL, timeout=60).read()
        path.write_bytes(data)
    found = hashlib.sha256(path.read_bytes()).hexdigest()
    if found != SHA256:
        raise SystemExit(f'{path} is not the pinned file: {found}')
    return tarfile.open(path)


def main():
    with package() as tar:
        read = lambda name: tar.extractfile(f'package/{name}').read().decode()
        # The minified index lists each icon as {name:"…",…,categories:[…],tags:["…"],…}.
        index = read('dist/index.mjs')
        words = {name: tags for name, tags in re.findall(r'name:\s*"([a-z0-9-]+)".*?tags:\s*\[(.*?)\]', index, re.S)}
        lines = []
        for name, tags in sorted(words.items()):
            bold, duotone = read(f'assets/bold/{name}-bold.svg'), read(f'assets/duotone/{name}-duotone.svg')
            for svg in (bold, duotone):
                odd = set(re.findall(r'<([a-z]+)', svg)) - {'svg', 'path'}
                if odd:
                    raise SystemExit(f'{name}: unexpected {odd}')
            paths = lambda svg: ' '.join(' '.join(re.findall(r'\bd="([^"]+)"', svg)).split())
            outline = paths(bold)
            area = paths(' '.join(p for p in re.findall(r'<path[^>]*>', duotone) if 'opacity="0.2"' in p))
            tags = ','.join(sorted({t.lower() for t in re.findall(r'"([^"]*)"', tags) if '*' not in t} - {name}))
            lines.append('\t'.join([name, tags, outline, area]))
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / 'LICENSE.txt').write_text(read('LICENSE'))
    text = '\n'.join(lines).encode()
    packed = subprocess.run(['zstd', '-19', '--ultra', '-22', '-c'], input=text, stdout=subprocess.PIPE, check=True).stdout
    (OUT / 'icons.zst').write_bytes(packed)
    print(len(lines), 'icons,', len(text) // 1024, 'KB,', len(packed) // 1024, 'KB packed')


main()
