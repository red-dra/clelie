"""Build a new offline context pack. Never run by Clelie or by a model."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import venv

HERE = Path(__file__).resolve().parent


def install(root, cache):
    venv.EnvBuilder(with_pip=False, symlinks=True).create(root / 'env')
    python = root / 'env/bin/python'
    pip = [sys.executable, '-I', '-m', 'pip', '--isolated', '--disable-pip-version-check',
           '--python', str(python), 'install', '--only-binary=:all:', '--require-hashes',
           '--no-deps', '--no-compile', '-r', str(HERE / 'runtime-macos-arm64.txt')]
    if cache:
        pip.extend(['--no-index', '--find-links', str(cache / 'wheels')])
    subprocess.run(pip, check=True)
    manifest = (HERE / 'models.json').read_text()
    for repo, data in json.loads(manifest).items():
        for file, expected in data['files'].items():
            relative = Path(repo.split('/')[1]) / file
            dest = root / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            if cache:
                shutil.copyfile(cache / relative, dest)
            else:
                url = f"https://huggingface.co/{repo}/resolve/{data['revision']}/{file}"
                subprocess.run(['/usr/bin/curl', '-q', '-fsSL', '--proto', '=https',
                                '--proto-redir', '=https', '--max-filesize', '80000000',
                                '--retry', '2', '--max-time', '300', '-o', str(dest), url], check=True)
            with dest.open('rb') as f:
                if hashlib.file_digest(f, 'sha256').hexdigest() != expected:
                    raise ValueError(f'Checksum mismatch for {relative}')
    smoke = {'id': 'smoke', 'goal': 'Repair player movement across bridges', 'slots': 1,
             'texts': ['The background sky has a new color.',
                       'Sprinting can clip through the walkway railing.']}
    result = subprocess.run(['/usr/bin/sandbox-exec', '-p',
                             '(version 1)(allow default)(deny network*)(deny file-write*)(deny process-fork)',
                             str(python), '-I', '-B', str(HERE / 'score.py'), str(root), manifest],
                            input=json.dumps(smoke)+'\n', text=True, stdout=subprocess.PIPE,
                            timeout=30, check=True, env={'HOME': '/var/empty', 'TOKENIZERS_PARALLELISM': 'false'})
    if json.loads(result.stdout) != {'id': 'smoke', 'swap': {'drop': 0, 'take': 1}}:
        raise RuntimeError('Offline inference smoke check failed')
    (root / 'READY').touch()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--destination', type=Path, required=True)
    parser.add_argument('--from-cache', type=Path)
    args = parser.parse_args()
    if (sys.version_info[:2] != (3, 12) or sys.platform != 'darwin'
            or platform.machine() != 'arm64' or int(platform.mac_ver()[0].split('.')[0]) < 14):
        parser.error('Requires native Apple Silicon CPython 3.12 with pip on macOS 14 or newer')
    dest = args.destination.absolute()
    if dest.exists() or dest.is_symlink():
        parser.error('Refusing to replace an existing pack')
    dest.parent.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix='.pack-', dir=dest.parent))
    try:
        install(staging, args.from_cache)
        staging.rename(dest)
    except BaseException:
        shutil.rmtree(staging, ignore_errors=True)
        raise
    print(f'Verified local context pack in {dest}')


if __name__ == '__main__':
    main()
