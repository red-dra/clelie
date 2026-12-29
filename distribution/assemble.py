"""Assemble explicit file lists. Neither Git history nor host state is an input."""
import base64
from hashlib import sha256
import json
from pathlib import Path
import re
from zipfile import ZipFile, ZIP_DEFLATED

root = Path('target/launch')
public = root / 'public'
assets = root / 'release'
site = ['index.html', 'style.css', 'plaza.jpg', 'play.html', 'live.html', 'mark.svg', 'README.md', '.nojekyll']
blocked = re.compile(rb'/Users/|/private/var/folders/|\.trycloudflare\.com/|gh[op]_[a-zA-Z0-9]{20}|sk-[A-Za-z0-9_-]{28}|-----BEGIN [A-Z ]*PRIVATE KEY-----')


def review(file):
    if not file.is_file() or file.is_symlink():
        raise ValueError(f'Expected a regular file at {file}')
    data = file.read_bytes()
    # Rust places the CLI verification fixture directly next to model field names.
    scan = data.replace(b'sk-testgpt-5sysmax_completion_tokensmax_tokens', b'') if file.name == 'clelie' else data
    if blocked.search(scan):
        raise ValueError(f'Unexpected private content in {file}')
    return data


def bundle(name, files):
    files = list(files)
    with ZipFile(root / name, 'w', compression=ZIP_DEFLATED) as out:
        for file in files:
            out.writestr(file.name, review(file))
    with ZipFile(root / name) as check:
        if check.testzip() or check.namelist() != [f.name for f in files]:
            raise ValueError(f'Invalid package {name}')


html = review(public / 'play.html')
if b'window.aetherCopy={}</script>' not in html or html != review(assets / 'Aether-Isles.html'):
    raise ValueError('Expected two identical clean starter worlds')
for online, page in [(False,html), (True,review(public / 'live.html'))]:
    if b'window.aetherCopy={}</script>' not in page or (b"connect-src 'none'" in page) == online:
        raise ValueError('Unexpected starter world or network policy')
    mapping = re.search(rb'<script type="importmap">(.*?)</script>', page).group(1)
    modules = json.loads(mapping)['imports']
    if ('isles-online' in modules) != online:
        raise ValueError('Provider included in wrong build')
    for name, url in modules.items():
        if not url.startswith('data:text/javascript;base64,') or blocked.search(base64.b64decode(url.split(',')[1])):
            raise ValueError(f'Unexpected content in {name}')
with ZipFile(root / 'Aether-Isles.zip') as embed:
    if embed.namelist() != ['index.html'] or embed.read('index.html') != html:
        raise ValueError('Web game archive differs from tested starter')
bundle('Pages.zip', (public / name for name in site))
bundle('Review.zip', [root / 'Aether-Isles.zip', Path('distribution/listing.md')] +
       [root / 'media' / (name + '.jpg') for name in ['cover', 'plaza', 'islands', 'build']])
downloads = [assets / 'Aether-Isles.html']
if b'Get the Mac preview' in review(public / 'index.html'):
    mac = assets / 'Clelie-macOS-arm64.zip'
    with ZipFile(mac) as host:
        if host.testzip() or sorted(host.namelist()) != sorted('Clelie/' + name for name in
                ['Read me.txt', 'clelie', 'Notices.txt', 'Start Clelie.command']):
            raise ValueError('Unexpected Mac release files')
        if host.read('Clelie/clelie') != review(root / 'unpacked/Clelie/clelie'):
            raise ValueError('Re-extract and test the final Mac host')
    downloads.append(mac)
(assets / 'SHA256SUMS').write_text(''.join(
    f'{sha256(review(file)).hexdigest()}  {file.name}\n' for file in downloads
))
print('Checked Pages, publisher review archive and', len(downloads), 'download(s)')
