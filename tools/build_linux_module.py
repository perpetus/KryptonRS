#!/usr/bin/env python3
"""Build the Linux interface as the files that belong beside the browser.

Links against the Debian system files that the browser itself is built with, so
the module runs wherever the browser does, no matter how new the building system
is. Needs Rust, clang, lld and binutils.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
MODULE = 'libkrypton_ui.so'
# Chromium's build/linux/sysroot_scripts/sysroots.json. Update both together.
SYSROOT_URL = 'https://commondatastorage.googleapis.com/chrome-linux-sysroot/'
SYSROOTS = {
    'x86_64': 'f851add76bdae472fb6c94b4f920bc4a132d85ac607951391297f636af7e934e',
    'aarch64': '278c36fe3a785d7f89fbe3f46956899a3bd49fe665f68dc667d6f626a951fcd6',
}
# Debian 11, which the system files above come from.
NEWEST_GLIBC = (2, 31)
# Some crates name the building system's own library folders, which would then
# win over the Debian ones.
LINKER = '''#!/bin/bash
args=()
while (($#)); do
  case "$1" in
    -L) case "$2" in /usr/lib|/usr/lib64|/lib|/lib64|/usr/lib/*-linux-gnu|/lib/*-linux-gnu)
      shift 2; continue;; esac;;
    -L/usr/lib|-L/usr/lib64|-L/lib|-L/lib64|-L/usr/lib/*-linux-gnu|-L/lib/*-linux-gnu)
      shift; continue;;
  esac
  args+=("$1"); shift
done
exec clang --sysroot=SYSROOT -fuse-ld=lld "${args[@]}"
'''


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, cwd=ROOT, text=True,
                          **options)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sysroot(cpu, folder):
    """The unpacked Debian files, downloaded once and checked."""
    expected = SYSROOTS[cpu]
    ready = folder / expected[:16]
    if ready.is_dir():
        return ready
    folder.mkdir(parents=True, exist_ok=True)
    archive = folder / f'{expected[:16]}.tar.xz'
    with urllib.request.urlopen(SYSROOT_URL + expected, timeout=60) as response, \
            archive.open('wb') as stream:
        shutil.copyfileobj(response, stream)
    if digest(archive) != expected:
        archive.unlink()
        raise SystemExit('The Debian system files differ from their pinned checksum')
    partial = folder / f'{expected[:16]}.partial'
    shutil.rmtree(partial, ignore_errors=True)
    with tarfile.open(archive, 'r:xz') as files:
        files.extractall(partial, filter='tar')
    partial.rename(ready)
    archive.unlink()
    return ready


def c_compiler(cpu, files):
    """The environment in which crates compile C code against the Debian headers.

    Newer headers ask for functions that older systems don't have.
    """
    target = f'{cpu}_unknown_linux_gnu'
    return {
        **os.environ,
        f'CC_{target}': 'clang',
        f'CFLAGS_{target}': shlex.quote(f'--sysroot={files}'),
        'CC_SHELL_ESCAPED_FLAGS': '1',
    }


def newest_glibc(module):
    symbols = run('objdump', '-T', module, stdout=subprocess.PIPE).stdout
    return max(tuple(map(int, version.split('.')))
               for version in re.findall(r'GLIBC_([0-9.]+)', symbols))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='new folder for the finished files')
    parser.add_argument('--profile', default='release')
    parser.add_argument('--jobs', type=int)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f'{output} already exists')
    cpu = platform.machine()
    if sys.platform != 'linux' or cpu not in SYSROOTS:
        raise SystemExit('This builds on 64-bit Intel, AMD and ARM Linux')

    target = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target')).resolve()
    tools = target / 'linux-module'
    files = sysroot(cpu, tools)
    linker = tools / 'link.sh'
    linker.write_text(LINKER.replace('SYSROOT', f"'{files}'"), encoding='utf-8')
    linker.chmod(0o755)

    run('cargo', 'xtask', 'gpui', 'apply')
    jobs = ['--jobs', args.jobs] if args.jobs else []
    run('cargo', 'rustc', '--locked', '-p', 'kr_embed', '--lib', '--profile', args.profile,
        '--features', 'embed-shell', *jobs, '--', '-C', 'linker-flavor=gcc',
        '-C', f'linker={linker}', env=c_compiler(cpu, files))
    built = target / {'dev': 'debug'}.get(args.profile, args.profile) / 'libui.so'
    glibc = newest_glibc(built)
    if glibc > NEWEST_GLIBC:
        raise SystemExit(f'The module needs glibc {".".join(map(str, glibc))}, '
                         'which is newer than the browser asks for')

    output.mkdir(parents=True)
    run('objcopy', '--strip-all', built, output / MODULE)
    shutil.copytree(ROOT / 'assets/fonts', output / 'fonts')
    bindings = (ROOT / 'crates/kr_abi_types/src/generated.rs').read_text(encoding='utf-8')
    contract = re.search(r'\b[0-9a-f]{64}\b', bindings)
    if not contract:
        raise SystemExit("The bindings don't name the contract they come from")
    commit = run('git', 'rev-parse', 'HEAD', stdout=subprocess.PIPE).stdout.strip()
    manifest = {
        'abi_sha256': contract.group(),
        'commit': commit,
        'files': {path.relative_to(output).as_posix(): digest(path)
                  for path in sorted(output.rglob('*')) if path.is_file()},
    }
    (output / 'interface-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n',
                                                    encoding='utf-8')
    size = (output / MODULE).stat().st_size
    print(f'{MODULE}: {size / 1e6:.0f} MB, glibc {".".join(map(str, glibc))}')


if __name__ == '__main__':
    sys.exit(main())
