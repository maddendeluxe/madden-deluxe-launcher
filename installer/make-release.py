#!/usr/bin/env python3
"""Put one launcher release together: the files to attach to the GitHub release, under the names the launcher's
self-update looks for (crates/mdl-core/src/launcher_update.rs), and one SHA256SUMS covering them.

    python3 installer/make-release.py --version 1.0.0 \
        --windows "dist/Madden-09-Deluxe-Launcher-Setup-1.0.0.exe" \
        --linux "build-output/appimage/Madden-09-Deluxe-Launcher-1.0.0-x86_64.AppImage" \
        --out release-1.0.0

The Windows installer comes from installer/windows/build.ps1 -Version <version>, the AppImage from
installer/linux/package.sh <version>. Either may be left out (a release for one system); at least one is needed.

What it checks, and refuses (exit 1) with nothing written:
- the version is plain numbers (1.0.0): the launcher's version compare cannot read anything else, so a release named
  otherwise would never be offered;
- each input exists, is not empty, and is the right kind of file (an .exe starts with MZ, an AppImage with an ELF
  header and the AppImage type-2 magic at byte 8);
- the output folder does not exist yet.
It copies each file in under its release name, writes SHA256SUMS ("<sha256>  <name>", the format the launcher reads),
re-reads every copied file against its line, and prints the tag to create (v<version>).
"""
import argparse
import hashlib
import os
import re
import shutil
import sys

WINDOWS = "Madden-09-Deluxe-Launcher-Setup-{v}.exe"
LINUX = "Madden-09-Deluxe-Launcher-{v}-x86_64.AppImage"


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def head(path, n):
    with open(path, "rb") as f:
        return f.read(n)


def check_input(kind, path):
    if not os.path.isfile(path):
        return f"{kind}: {path} is not a file"
    if os.path.getsize(path) == 0:
        return f"{kind}: {path} is empty"
    h = head(path, 11)
    if kind == "windows" and h[:2] != b"MZ":
        return f"windows: {path} is not a Windows program (no MZ header)"
    if kind == "linux" and (h[:4] != b"\x7fELF" or h[8:11] != b"AI\x02"):
        return f"linux: {path} is not a type-2 AppImage (no ELF header and AI\\x02 magic)"
    return None


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--version", required=True)
    ap.add_argument("--windows")
    ap.add_argument("--linux")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    problems = []
    if not re.fullmatch(r"\d+(\.\d+)*", a.version):
        problems.append(f"version {a.version!r} is not plain numbers like 1.0.0: the launcher would never offer it")
    files = [(k, p) for k, p in (("windows", a.windows), ("linux", a.linux)) if p]
    if not files:
        problems.append("give --windows, --linux or both")
    problems += [e for e in (check_input(k, p) for k, p in files) if e]
    if os.path.exists(a.out):
        problems.append(f"{a.out} exists: a release folder is written once")
    if problems:
        for p in problems:
            print("refused:", p, file=sys.stderr)
        return 1
    os.makedirs(a.out)
    lines = []
    for kind, src in files:
        name = (WINDOWS if kind == "windows" else LINUX).format(v=a.version)
        dst = os.path.join(a.out, name)
        shutil.copyfile(src, dst)
        want = sha256(src)
        if sha256(dst) != want:
            print(f"refused: the copy of {src} does not match it", file=sys.stderr)
            return 1
        lines.append(f"{want}  {name}\n")
        print(f"{name}  {os.path.getsize(dst)} bytes  sha256 {want}")
    with open(os.path.join(a.out, "SHA256SUMS"), "w", newline="\n") as f:
        f.writelines(lines)
    print(f"SHA256SUMS  {len(lines)} line(s)")
    print(f"Attach every file in {a.out} to a GitHub release tagged v{a.version} on maddendeluxe/madden-deluxe-launcher.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
