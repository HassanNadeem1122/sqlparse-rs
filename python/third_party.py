"""Collect the licences of the Rust crates that are linked into the wheel.

Usage: python python/third_party.py            writes python/THIRD_PARTY_LICENSES
       python python/third_party.py --check    fails if that file is out of date

Asks `cargo tree` what the module links on Linux, macOS and Windows, and
copies each crate's MIT licence text from its source. Crates used only
while building are left out, as none of their code ends up in the wheel.
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'THIRD_PARTY_LICENSES')
MANIFEST = ['--locked', '--manifest-path', os.path.join(HERE, 'Cargo.toml')]
# regex-syntax also carries Unicode data under its own licence.
NAMES = ('LICENSE-MIT', 'LICENSE-MIT.txt', 'LICENSE-UNICODE')


def cargo(*args):
    return subprocess.run(['cargo', *args, *MANIFEST], capture_output=True, encoding='utf-8', check=True).stdout


def linked():
    found = set()
    for line in cargo('tree', '--target', 'all', '--edges', 'normal,no-proc-macro', '--prefix', 'none',
                      '--format', '{p}').splitlines():
        name, version = line.split()[:2]
        found.add((name, version.lstrip('v')))
    return found


def main():
    packages = {(p['name'], p['version']): p
                for p in json.loads(cargo('metadata', '--format-version', '1'))['packages']}
    text = ['The compiled module in this package contains code from the crates below.\n'
            'It also contains parts of the Rust standard library, which is under\n'
            'MIT OR Apache-2.0 (https://github.com/rust-lang/rust).\n']
    for key in sorted(linked()):
        package = packages[key]
        if not package['source']:
            continue  # this repository: see LICENSE, NOTICE and AUTHORS
        root = os.path.dirname(package['manifest_path'])
        files = []
        for folder, _, names in os.walk(root):
            files += [os.path.join(folder, n) for n in sorted(names) if n in NAMES]
        if not any(os.path.basename(f).startswith('LICENSE-MIT') for f in files):
            sys.exit(f'no MIT licence text found for {key}')
        text.append('=' * 72)
        text.append(f'{package["name"]} {package["version"]} ({package["license"]})\n{package["repository"]}\n')
        for path in sorted(files):
            with open(path, encoding='utf-8') as fh:
                text.append(fh.read().strip() + '\n')
    text = '\n'.join(text)
    if '--check' in sys.argv:
        with open(OUT, encoding='utf-8') as fh:
            if fh.read() != text:
                sys.exit('python/THIRD_PARTY_LICENSES is out of date. Run python python/third_party.py')
    else:
        with open(OUT, 'w', encoding='utf-8', newline='\n') as fh:
            fh.write(text)
    print(', '.join(f'{n} {v}' for n, v in sorted(linked())))


if __name__ == '__main__':
    main()
