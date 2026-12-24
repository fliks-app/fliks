#!/usr/bin/env python3
"""box/root.py OUT ROOT...: the root of a Fliks Box's server, cut out of the production image.

Copies the server, its tools and only the libraries they link. A file comes from the first ROOT that has it:
the image, then the unpacked packages `postgresql-18` and `liburing2`. Needs `readelf`."""
import os, re, shutil, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT, *ROOTS = map(os.path.abspath, sys.argv[1:])
KEEP = """usr/local/bin/fliks-server usr/local/bin/fliks-engine usr/local/bin/ffmpeg usr/local/bin/ffprobe
 usr/lib/jellyfin-ffmpeg usr/bin/fpcalc usr/bin/mkvmerge usr/bin/mkvpropedit app/client app/public
 usr/lib/postgresql/18 usr/share/postgresql/18 usr/bin/sh usr/bin/cat usr/bin/od usr/bin/mkdir usr/bin/mv usr/bin/rm
 etc/ssl/certs etc/nsswitch.conf etc/ld.so.conf etc/ld.so.conf.d etc/ld.so.cache usr/share/zoneinfo""".split()
# Queries are never compiled on a box, and nothing reads XML with XSLT: two big libraries less.
SKIP = re.compile(r"llvmjit|pgxml|/bitcode(/|$)")
ARCH = next(d for d in os.listdir(f"{ROOTS[0]}/usr/lib") if d.endswith("-linux-gnu"))
FFMPEG = "usr/lib/jellyfin-ffmpeg"
LIBS = [f"usr/lib/{ARCH}", "usr/lib", "usr/local/lib", f"usr/lib/{ARCH}/mkvtoolnix", f"{FFMPEG}/lib"]
done, missing = set(), set()


def find(rel):
    return next((r for r in ROOTS if os.path.lexists(f"{r}/{rel}")), None)


def copy(rel):
    rel = os.path.normpath(rel.lstrip("/"))
    if rel.split("/")[0] in ("bin", "lib", "sbin"):
        rel = "usr/" + rel
    if rel in done or SKIP.search(rel):
        return
    done.add(rel)
    root = find(rel)
    if not root:
        missing.add(rel)
        return
    src, dst = f"{root}/{rel}", f"{OUT}/{rel}"
    if os.path.isdir(src) and not os.path.islink(src):
        for name in {n for r in ROOTS if os.path.isdir(f"{r}/{rel}") for n in os.listdir(f"{r}/{rel}")}:
            copy(f"{rel}/{name}")
        return
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if os.path.islink(src):
        to = os.readlink(src)
        os.symlink(to, dst)
        copy(to if to.startswith("/") else os.path.join(os.path.dirname(rel), to))
        return
    shutil.copy2(src, dst)
    with open(src, "rb") as f:
        if f.read(4) != b"\x7fELF":
            return
    needs = subprocess.run(["readelf", "-dl", src], capture_output=True, text=True, check=True).stdout
    for lib in re.findall(r"NEEDED.*\[(.+?)\]", needs):
        order = sorted(LIBS, key=lambda d: d.startswith(FFMPEG) != rel.startswith(FFMPEG))
        copy(next((f"{d}/{lib}" for d in order if find(f"{d}/{lib}")), lib))
    for loader in re.findall(r"interpreter: (.+?)\]", needs):
        copy(loader)


for path in KEEP + [f"usr/lib/{ARCH}/libnss_files.so.2", f"usr/lib/{ARCH}/libnss_dns.so.2"]:
    copy(path)
for link, to in {"bin": "usr/bin", "lib": "usr/lib", "sbin": "usr/bin"}.items():
    os.symlink(to, f"{OUT}/{link}")
for folder in "proc dev sys tmp run media data box".split():
    os.makedirs(f"{OUT}/{folder}")
# What the box mounts over them.
for name in ("passwd", "group"):
    open(f"{OUT}/etc/{name}", "w").close()
os.symlink("/run/NetworkManager/resolv.conf", f"{OUT}/etc/resolv.conf")
# PostgreSQL listens on `localhost`, and a box has no name server of its own.
with open(f"{OUT}/etc/hosts", "w") as f:
    f.write("127.0.0.1 localhost\n::1 localhost\n")
for name in ("db", "server"):
    shutil.copy2(f"{HERE}/{name}", f"{OUT}/box/{name}")
if missing:
    sys.exit(f"missing: {sorted(missing)}")
