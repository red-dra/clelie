"""Bundle the standalone host, a Finder launcher and the target's dependency notices."""
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED
import json
import subprocess

release = Path('target/launch/release')
release.mkdir(parents=True, exist_ok=True)
binary = Path('target/distribution/release/clelie')
subprocess.run(['codesign', '--verify', binary], check=True)
packages = json.loads(subprocess.check_output([
    'cargo', 'metadata', '--format-version=1', '--locked', '--offline',
    '--filter-platform', 'aarch64-apple-darwin'
]))['packages']
sources = {p['name']: Path(p['manifest_path']).parent for p in packages}
# These crates rely on their upstream workspace notices.
workspace = {
    'ratatui-termina': sources['ratatui'] / 'LICENSE',
    'vtparse': Path('distribution/notices/wezterm.txt'),
    'wezterm-input-types': Path('distribution/notices/wezterm.txt'),
}
notices = [Path('LICENSE').read_text(), Path('docs/aether/vendor/THREE-LICENSE').read_text()]
for p in packages:
    if not p['source']:
        continue
    folder = Path(p['manifest_path']).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and
                   f.name.upper().startswith(('LICENSE', 'LICENCE', 'NOTICE', 'COPYING', 'UNLICENSE')))
    if not files:
        files = [workspace[p['name']]]
    notices.append(f"{p['name']} {p['version']} ({p['license']})")
    notices.extend(f.read_text() for f in files)

def include(name, data, executable=False):
    if isinstance(data, str):
        data = data.encode()
    if any(pattern in data for pattern in [b'/Users/', b'/private/var/folders/', b'ghp_', b'gho_']):
        raise ValueError('Possible private data in ' + name)
    info = ZipInfo('Clelie/' + name)
    info.external_attr = (0o100755 if executable else 0o100644) << 16
    archive.writestr(info, data, compress_type=ZIP_DEFLATED)

with ZipFile(release / 'Clelie-macOS-arm64.zip', 'w') as archive:
    include('clelie', binary.read_bytes(), True)
    include('Start Clelie.command', '''#!/bin/sh
set -eu
cd "$(dirname "$0")"
export PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin"
exec ./clelie world explore --open
''', True)
    include('Read me.txt', Path('distribution/mac.txt').read_text())
    include('Notices.txt', '\n\n'.join(notices))
print('Packaged Mac host and notices')
