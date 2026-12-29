"""Write the licences of the crates compiled into ui.dll.

usage: python tools/gen_crate_licenses.py [--check]

Reads the locked dependency graph of the release build, without build scripts'
or tests' dependencies, and writes licenses/rust-crates.txt. Identical texts are
written once. --check reports a stale file without changing it.
"""

import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'licenses/rust-crates.txt'
TARGET = 'x86_64-pc-windows-msvc'
BUILD = ['-p', 'kr_embed', '--features', 'embed-shell', '--locked']
NAMES = re.compile(r'^(licen[cs]e|copying|notice|copyright|unlicense)', re.IGNORECASE)
RULE = '=' * 78


def cargo(*arguments):
    return subprocess.run(['cargo', *arguments], cwd=ROOT, check=True, capture_output=True,
                          encoding='utf-8').stdout


def compiled():
    """The (name, version) pairs that end up in the module."""
    tree = cargo('tree', *BUILD, '--target', TARGET, '-e', 'normal', '--prefix', 'none',
                 '-f', '{p}')
    return {(name, version.removeprefix('v')) for name, version, *_ in
            (line.split() for line in tree.splitlines() if line.strip())}


def texts(package):
    """The licence files beside a crate, or those of the repository it lives in."""
    folder = Path(package['manifest_path']).parent
    if package['license_file']:
        declared = (folder / package['license_file']).resolve()
        if declared.is_file():
            yield declared
            return
    # A crate from a Git repository often keeps its licence at the root.
    for place in (folder, *folder.parents[:4]):
        found = sorted(path for path in place.iterdir() if path.is_file() and NAMES.match(path.name)
                       and path.suffix.lower() not in ('.rs', '.toml', '.html'))
        if found:
            yield from found
            return
        if (place / '.git').exists() or (place / '.cargo-ok').exists():
            return


def render():
    wanted = compiled()
    packages = [package for package in
                json.loads(cargo('metadata', '--format-version', '1', '--locked', '--all-features',
                                 '--filter-platform', TARGET))['packages']
                if (package['name'], package['version']) in wanted
                and not Path(package['manifest_path']).is_relative_to(ROOT / 'crates')]
    packages.sort(key=lambda package: (package['name'], package['version']))
    listed = {(package['name'], package['version']) for package in packages}
    if lost := sorted(name for name, version in wanted
                      if (name, version) not in listed and not (ROOT / 'crates' / name).is_dir()):
        raise SystemExit(f'Not found: {lost}')
    if unlicensed := [package['name'] for package in packages
                      if not (package['license'] or package['license_file'])]:
        raise SystemExit(f'No licence declared: {unlicensed}')
    users, missing = {}, []
    for package in packages:
        label = f"{package['name']} {package['version']}"
        found = list(texts(package))
        if not found:
            missing.append((label, package))
        for path in found:
            text = path.read_text(encoding='utf-8', errors='replace').replace('\r\n', '\n')
            users.setdefault(text.strip('\n'), []).append(label)
    lines = ['Rust crates compiled into ui.dll', '',
             'Written by tools/gen_crate_licenses.py from Cargo.lock. Where a crate offers a',
             'choice of licences, any of them that suits GPL-3.0 applies.', '']
    for package in packages:
        lines.append(f"{package['name']} {package['version']}: {package['license']}")
        if package['repository']:
            lines.append(f"    {package['repository']}")
    if missing:
        lines += ['', 'These publish no licence file. Their declared licence and authors:', '']
        for label, package in missing:
            authors = ', '.join(re.sub(r'\s*<[^>]*>', '', author) for author in package['authors'])
            lines.append(f"{label}: {package['license']}" + (f' ({authors})' if authors else ''))
    for text, labels in sorted(users.items(), key=lambda item: item[1]):
        lines += ['', RULE, 'Applies to: ' + ', '.join(sorted(set(labels))), RULE, '', text]
    body = '\n'.join(line.rstrip() for line in '\n'.join(lines).split('\n')) + '\n'
    return body, len(packages), len(users), [label for label, _ in missing]


def main():
    body, crates, unique, missing = render()
    if '--check' in sys.argv[1:]:
        if not OUTPUT.is_file() or OUTPUT.read_text(encoding='utf-8') != body:
            raise SystemExit(f'{OUTPUT.relative_to(ROOT)} is stale')
    else:
        OUTPUT.write_text(body, encoding='utf-8', newline='\n')
    print(f'{crates} crates, {unique} texts, no licence file: {missing or "none"}')


if __name__ == '__main__':
    main()
