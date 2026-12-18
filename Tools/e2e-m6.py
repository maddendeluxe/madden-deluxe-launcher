"""End to end for M6: the Deluxe update chain walked from a
kept version, and PenguinScreen2 found, checked, kept and chosen, all against a
LOCAL origin (never GitHub): a scratch data
root, a local HTTP server that logs every request, and mdlctl run as a
player would run it.

    python3 Tools/e2e-m6.py --exe target/debug/mdlctl [--work DIR] [--only chain|ps2]
    python3 Tools/e2e-m6.py --exe /path/mdlctl.exe --wine --only ps2     (Windows build under Wine)

Needs on the PATH: xdelta3 and genisoimage (the chain part, Linux only), and
mksquashfs (the Linux PenguinScreen2 stand-in). The disc images are built here
by genisoimage, a different builder from the Rust tests' synthetic images.

Every seeded fault must be REFUSED by the launcher; a fault the launcher
accepts fails this script.
"""
import argparse
import hashlib
import http.server
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import threading
import zipfile
from pathlib import Path

ROUTES = {}      # path -> bytes, or ("cut", bytes, declared_len)
LOG = []
PASSED = []
A = None
PORT = None


def step(name):
    PASSED.append(name)
    print(f"  ok  {name}", flush=True)


def fail(msg, out=""):
    print(out)
    raise SystemExit(f"FAIL: {msg}")


def sha(b):
    return hashlib.sha256(b).hexdigest()


def url(path):
    return f"http://127.0.0.1:{PORT}{path}"


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        body = ROUTES.get(self.path)
        LOG.append(self.path)
        if body is None:
            self.send_error(404)
            return
        self.send_response(200)
        if isinstance(body, tuple):          # a download cut off mid-stream
            _, data, declared = body
            self.send_header("Content-Length", str(declared))
            self.end_headers()
            self.wfile.write(data)
            self.wfile.flush()
            self.close_connection = True
            return
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def serve():
    global PORT
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    PORT = srv.server_address[1]
    threading.Thread(target=srv.serve_forever, daemon=True).start()


def run(*args, env, expect=0):
    cmd = (["wine"] if A.wine else []) + [A.exe, *args]
    r = subprocess.run(cmd, capture_output=True, text=True, errors="replace", env=env, timeout=900)
    out = r.stdout + r.stderr
    ok = (r.returncode == expect) if expect is not None else (r.returncode != 0)
    if not ok:
        fail(f"mdlctl {' '.join(args)} exited {r.returncode}, expected {'non-zero' if expect is None else expect}", out)
    return out


def must(out, needle, what):
    if needle not in out:
        fail(f"{what}: expected {needle!r}", out)


def fresh_env(name):
    home = Path(A.work) / "homes" / name
    if home.exists():
        shutil.rmtree(home)
    (home / "data").mkdir(parents=True)
    env = dict(os.environ)
    env.update(HOME=str(home), XDG_DATA_HOME=str(home / "data"), XDG_CONFIG_HOME=str(home / "config"),
               MDL_PS2_RELEASE_SOURCE=url("/repos/PenguinVRLab/PenguinScreen2/releases/latest"))
    if A.wine:
        wine_reset(env)
    return env, home


def wine_reset(env):
    """Under Wine the data root is the prefix's %APPDATA% whatever HOME says:
    remove the kept PenguinScreen2 folder the last scenario left, found from
    the launcher's own list (Windows paths, mapped back with winepath)."""
    out = run("ps2", "list", env=env)
    for line in out.splitlines():
        if line.startswith("Kept     ") and "\\runtimes\\penguinscreen2\\" in line:
            m = re.search(r"[A-Za-z]:\\.*", line.replace("  (plays)", ""))
            if not m:
                continue
            win = m.group(0).strip()
            root = win.split("\\runtimes\\penguinscreen2\\")[0] + "\\runtimes\\penguinscreen2"
            unix = subprocess.run(["winepath", "-u", root], capture_output=True, text=True).stdout.strip()
            if unix and Path(unix).is_dir():
                shutil.rmtree(unix)
            return


def data_root(home):
    roots = [p for p in (home / "data").iterdir() if p.is_dir()]
    if len(roots) != 1:
        fail(f"expected one data root under {home / 'data'}, found {roots}")
    return roots[0]


# ---------------------------------------------------------------------------
# The chain
# ---------------------------------------------------------------------------
CNF = b"BOOT2 = cdrom0:\\SLUS_217.70;1\r\nVER = 1.00\r\nVMODE = NTSC\r\n"


def elf(tag):
    b = b"\x7fELF" + tag
    return b + b"\0" * ((-len(b)) % 4 or 0) + b"\0" * 64


def elf_crc(b):
    c = 0
    for i in range(0, len(b) - len(b) % 4, 4):
        c ^= struct.unpack_from("<I", b, i)[0]
    return c


def iso(dirname, tag, filler):
    d = Path(A.work) / "iso" / dirname
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True)
    (d / "SYSTEM.CNF").write_bytes(CNF)
    (d / "SLUS_217.70").write_bytes(elf(tag))
    (d / "DATA.BIN").write_bytes(filler)
    out = Path(A.work) / "iso" / f"{dirname}.iso"
    subprocess.run(["genisoimage", "-quiet", "-o", str(out), "-V", "MADDEN09", "-iso-level", "1", str(d)], check=True)
    return out


def xdelta(src, dst, out):
    subprocess.run(["xdelta3", "-e", "-f", "-s", str(src), str(dst), str(out)], check=True)
    return out.read_bytes()


def chain_json(images, patches, crcs=None, override_sha=None):
    versions = []
    for name, path in images.items():
        b = path.read_bytes()
        v = {"version": name, "displayName": name, "fileSize": len(b), "sha256": sha(b).upper()}
        if crcs and name in crcs:
            v["crc"] = crcs[name]
        if override_sha and name in override_sha:
            v["sha256"] = override_sha[name]
        versions.append(v)
    updates = [{"fromVersion": f, "toVersion": t, "patchFileName": n, "patchSize": len(b), "patchSha256": sha(b),
                "downloadUrl": url(f"/patches/{n}")} for (f, t, n, b) in patches]
    return json.dumps({"schemaVersion": 2, "productName": "Madden 09 Deluxe", "latestVersion": "0.6.1",
                       "versions": versions, "updates": updates}).encode()


def chain_part():
    print("chain:", flush=True)
    stock = iso("stock", b"stock", b"S" * 70000)
    v06 = iso("v0.6", b"deluxe 0.6", b"D" * 90000)
    v061 = iso("v0.6.1", b"deluxe 0.6.1!", b"D" * 90000 + b"fix")
    pdir = Path(A.work) / "patches"
    pdir.mkdir(exist_ok=True)
    p_o06 = xdelta(stock, v06, pdir / "o-0.6.xdelta")
    p_o061 = xdelta(stock, v061, pdir / "o-0.6.1.xdelta")
    p_step = xdelta(v06, v061, pdir / "0.6-0.6.1.xdelta")
    images = {"original": stock, "0.6": v06, "0.6.1": v061}
    # The real chain's shape: a direct original -> 0.6.1 and the 0.6 -> 0.6.1
    # step; original -> 0.6 is added so the launcher can build 0.6 first.
    patches = [("original", "0.6", "o-0.6.xdelta", p_o06), ("original", "0.6.1", "o-0.6.1.xdelta", p_o061),
               ("0.6", "0.6.1", "0.6-0.6.1.xdelta", p_step)]
    for (_, _, n, b) in patches:
        ROUTES[f"/patches/{n}"] = b
    crc061 = f"{elf_crc(elf(b'deluxe 0.6.1!')):08X}"
    good = chain_json(images, patches, crcs={"0.6.1": crc061})
    ROUTES["/chain.json"] = good
    (Path(A.work) / "chain.json").write_bytes(good)

    env, home = fresh_env("chain")
    out = run("import-game", "--iso", str(stock), "--to", "0.6", "--chain", str(Path(A.work) / "chain.json"),
              "--no-card", env=env)
    must(out, "Built version 0.6 with o-0.6.xdelta", "0.6 built from stock")
    kept06 = data_root(home) / "library/versions/madden09/Madden 09 Deluxe v0.6.iso"
    before = sha(kept06.read_bytes())
    if before != sha(v06.read_bytes()):
        fail("the kept 0.6 is not 0.6")
    step("0.6 is kept, built from the stock disc")

    LOG.clear()
    out = run("update-game", "--chain-url", url("/chain.json"), env=env)
    must(out, "Built version 0.6.1 with 0.6-0.6.1.xdelta", "the step patch is walked")
    must(out, f"CRC      {crc061}", "the CRC the launcher computes matches the chain's")
    new = data_root(home) / "library/versions/madden09/Madden 09 Deluxe v0.6.1.iso"
    if sha(new.read_bytes()) != sha(v061.read_bytes()):
        fail("the built 0.6.1 is not 0.6.1")
    if sha(kept06.read_bytes()) != before:
        fail("the kept 0.6 changed")
    if "/patches/0.6-0.6.1.xdelta" not in LOG or "/patches/o-0.6.1.xdelta" in LOG:
        fail(f"expected only the step patch to be fetched: {LOG}")
    step("0.6 -> 0.6.1 by the step patch into a new file; sha256 and CRC match the chain; 0.6 untouched")

    out = run("update-game", "--chain-url", url("/chain.json"), env=env)
    must(out, "Version 0.6.1 is already kept and still matches", "a second update reuses")
    step("a second update reuses the kept 0.6.1")

    # Faults: each from a data root holding only the kept 0.6.
    def fault(name, chain_bytes, patch_override, needle):
        env, home = fresh_env(f"chain-{name}")
        vdir = home / "data" / data_root(Path(A.work) / "homes" / "chain").name / "library/versions/madden09"
        vdir.mkdir(parents=True)
        shutil.copy(kept06, vdir / kept06.name)
        ROUTES["/chain.json"] = chain_bytes
        saved = dict(ROUTES)
        ROUTES.update(patch_override)
        try:
            out = run("update-game", "--chain-url", url("/chain.json"), env=env, expect=None)
        finally:
            ROUTES.clear()
            ROUTES.update(saved)
            ROUTES["/chain.json"] = good
        must(out, needle, f"fault {name} names its cause")
        if sha((vdir / kept06.name).read_bytes()) != before:
            fail(f"fault {name}: the kept 0.6 changed")
        left = sorted(p.name for p in vdir.iterdir())
        if left != [kept06.name]:
            fail(f"fault {name}: files left beside the kept version: {left}")
        step(f"FAULT {name} refused, the kept version untouched, nothing left")

    fault("step-yields-wrong-sha", chain_json(images, patches, crcs={"0.6.1": crc061}, override_sha={"0.6.1": "AB" * 32}), {},
          "did not match version 0.6.1")
    fault("wrong-crc", chain_json(images, patches, crcs={"0.6.1": "DEADBEEF"}), {}, "update list says DEADBEEF")
    fault("tampered-patch", good, {"/patches/0.6-0.6.1.xdelta": p_step[:-1] + bytes([p_step[-1] ^ 1])},
          "is not the file the update list names")
    fault("missing-patch", good, {"/patches/0.6-0.6.1.xdelta": None}, "could not be found or downloaded")


# ---------------------------------------------------------------------------
# PenguinScreen2
# ---------------------------------------------------------------------------
REL = "/repos/PenguinVRLab/PenguinScreen2/releases/latest"


def linux_appimage(version):
    d = Path(A.work) / "appimage" / version
    if d.exists():
        shutil.rmtree(d)
    (d / "usr/bin").mkdir(parents=True)
    (d / "usr/share/metainfo").mkdir(parents=True)
    (d / "usr/bin/pscreen2-qt").write_text("#!/bin/sh\necho stand-in\n")
    (d / "usr/share/metainfo/net.pcsx2.PCSX2.appdata.xml").write_text(
        f'<component><releases><release version="{version}"/></releases></component>')
    sq = Path(A.work) / "appimage" / f"{version}.squashfs"
    if sq.exists():
        sq.unlink()
    subprocess.run(["mksquashfs", str(d), str(sq), "-quiet", "-noappend", "-all-root", "-comp", "gzip"], check=True,
                   stdout=subprocess.DEVNULL)
    # An ELF64 header with the AppImage type 2 mark and no section headers:
    # the squashfs starts right after it (e_shoff 64, 0 entries).
    h = bytearray(64)
    h[0:4] = b"\x7fELF"; h[4] = 2; h[5] = 1; h[6] = 1; h[8:11] = b"AI\x02"
    struct.pack_into("<HHI", h, 16, 2, 62, 1)
    struct.pack_into("<Q", h, 0x28, 64)
    struct.pack_into("<HHHHHH", h, 0x34, 64, 56, 0, 64, 0, 0)
    return bytes(h) + sq.read_bytes()


def pe(tag):
    b = bytearray(64); b[0:2] = b"MZ"; b[0x3C] = 64
    return bytes(b) + b"PE\0\0" + tag


def windows_zip(version):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(f"PenguinScreen2-{version}-windows-x64/pscreen2-qt.exe", pe(version.encode()))
        z.writestr(f"PenguinScreen2-{version}-windows-x64/pscreen2-qt.metainfo.xml",
                   f'<component><releases><release version="{version}"/></releases></component>')
        z.writestr(f"PenguinScreen2-{version}-windows-x64/Qt6Core.dll", b"dll")
    return buf.getvalue()


def publish(tag, *, glibc="glibc 2.17", sums_for=None, drop=(), size_of=None, cut=None):
    """Serve release `tag`: both systems' assets, SHA256SUMS and DEPENDENCIES.md.
    Faults: `sums_for` = bytes SHA256SUMS vouches for instead, `drop` = asset
    names left out, `size_of` = (name, bytes actually served), `cut` = name
    whose download is cut off mid-stream."""
    v = tag[1:]
    files = {f"PenguinScreen2-{v}-x86_64.AppImage": linux_appimage(v), f"PenguinScreen2-{v}-windows-x64.zip": windows_zip(v)}
    sums = "".join(f"{sha(sums_for if sums_for is not None else b)}  {n}\n" for n, b in files.items())
    files["SHA256SUMS"] = sums.encode()
    files["DEPENDENCIES.md"] = f"# PenguinScreen2 {v}\n\nNeeds {glibc} or newer.\n".encode()
    assets = []
    for n, b in files.items():
        if n in drop:
            continue
        assets.append({"name": n, "size": len(b), "browser_download_url": url(f"/dl/{tag}/{n}")})
        served = b
        if size_of and size_of[0] == n:
            served = b[:len(b) // 2]
        ROUTES[f"/dl/{tag}/{n}"] = ("cut", b[:len(b) // 3], len(b)) if cut == n else served
    ROUTES[REL] = json.dumps({"tag_name": tag, "assets": assets}).encode()
    return files


def ps2_part():
    print("penguinscreen2 (" + ("windows, under wine" if A.wine else "linux") + "):", flush=True)
    osname = "windows-x64.zip" if A.wine else "x86_64.AppImage"
    env, home = fresh_env("ps2-wine" if A.wine else "ps2")
    ROUTES.pop(REL, None)
    out = run("ps2", "check", env=env)
    must(out, "has no published release yet", "no release is a state, not an error")
    step("no release yet: check says so and exits 0")

    publish("v1.0")
    if A.wine:
        # The stand-in zip is unsigned, and Wine cannot vouch for a signature
        # (Wine 11's powershell.exe answered nothing, 2026-12-10): the
        # Windows build must refuse it after the download and sha256, keep
        # nothing, and say why (fail closed).
        out = run("ps2", "check", env=env)
        must(out, "A newer PenguinScreen2 is available", "offered")
        out = run("ps2", "install", env=env, expect=None)
        if not any(n in out for n in ("signatures of this PenguinScreen2 could not be", "not validly signed")):
            fail("an unsigned Windows build was not refused by its signature", out)
        if not any(p.endswith(f"/dl/v1.0/PenguinScreen2-1.0-{osname}") for p in LOG):
            fail(f"the {osname} asset was not the one fetched: {LOG}")
        must(run("ps2", "list", env=env), "Kept     none", "nothing kept")
        step("Windows: the zip is fetched by exact name, its sha256 checked, then refused unsigned; nothing kept")
    else:
        ps2_success(env)
    ps2_faults(osname)


def ps2_success(env):
    osname = "x86_64.AppImage"
    out = run("ps2", "check", env=env)
    must(out, "Newest   1.0", "the newest is read from the local origin")
    must(out, "A newer PenguinScreen2 is available", "offered")
    out = run("ps2", "install", env=env)
    must(out, "Kept     PenguinScreen2 1.0", "kept")
    must(out, "The version that plays is unchanged", "not forced")
    if not any(p.endswith(f"/dl/v1.0/PenguinScreen2-1.0-{osname}") for p in LOG):
        fail(f"the {osname} asset was not the one fetched: {LOG}")
    out = run("ps2", "check", env=env)
    must(out, "No update to offer", "a kept release is not offered again")
    out = run("ps2", "use", "1.0", env=env)
    must(out, "PenguinScreen2 1.0 now plays", "the player chooses")
    step(f"1.0 found, {osname} fetched by exact name, checked, kept; offered, not forced; chosen by the player")

    publish("v1.1")
    out = run("ps2", "check", env=env)
    must(out, "A newer PenguinScreen2 is available", "1.1 offered")
    run("ps2", "install", env=env)
    out = run("ps2", "list", env=env)
    must(out, "Kept     1.0", "1.0 still kept")
    must(out, "Kept     1.1", "1.1 kept beside it")
    if "(plays)" not in [l for l in out.splitlines() if "Kept     1.0" in l][0]:
        fail("installing 1.1 switched the version that plays", out)
    run("ps2", "remove", "1.0", env=env, expect=None)
    run("ps2", "use", "1.1", env=env)
    run("ps2", "remove", "1.0", env=env)
    out = run("ps2", "list", env=env)
    if "Kept     1.0" in out:
        fail("1.0 was not removed", out)
    step("1.1 installs beside 1.0 without switching; the playing version cannot be removed; the player switches, then removes 1.0")



def ps2_faults(osname):
    def fault(name, needle, **kw):
        env, home = fresh_env(f"ps2-{name}")
        publish("v2.0", **kw)
        out = run("ps2", "install", env=env, expect=None)
        must(out, needle, f"fault {name} names its cause")
        out = run("ps2", "list", env=env)
        must(out, "Kept     none", f"fault {name}: nothing kept")
        step(f"FAULT {name} refused, nothing kept")

    fault("wrong-sha", "does not match its SHA256SUMS line", sums_for=b"other bytes")
    fault("missing-asset", "has no PenguinScreen2-2.0-" + osname, drop=(f"PenguinScreen2-2.0-{osname}",))
    fault("truncated-download", "stopped at", size_of=(f"PenguinScreen2-2.0-{osname}", None))
    fault("cut-mid-stream", "", cut=f"PenguinScreen2-2.0-{osname}")
    if not A.wine:
        LOG.clear()
        fault("older-glibc", "needs glibc 9.99", glibc="glibc 9.99")
        if any("AppImage" in p for p in LOG):
            fail(f"the AppImage was fetched although the glibc floor refused it: {LOG}")
        fault("missing-dependencies", "DEPENDENCIES.md", drop=("DEPENDENCIES.md",))


def main():
    global A
    p = argparse.ArgumentParser()
    p.add_argument("--exe", required=True)
    p.add_argument("--work", default="target/e2e-m6")
    p.add_argument("--wine", action="store_true")
    p.add_argument("--only", choices=["chain", "ps2"])
    A = p.parse_args()
    A.exe = str(Path(A.exe).resolve())
    w = Path(A.work)
    if w.exists():
        shutil.rmtree(w)
    w.mkdir(parents=True)
    serve()
    if A.only in (None, "chain") and not A.wine:
        chain_part()
    if A.only in (None, "ps2"):
        ps2_part()
    print(f"\nPASS: {len(PASSED)} steps")


if __name__ == "__main__":
    main()
