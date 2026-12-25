#!/usr/bin/env python3
"""box/root.py OUT ROOT...: the root of a Fliks Box's server, cut out of the production image.

Copies the server, its tools and only the libraries they link. A file comes from the first ROOT that has it:
the image, then the unpacked packages `postgresql-18` and `liburing2`. Needs `readelf`. Adds the licence text of
each package taken, of Fliks and of FFmpeg's own libraries, and `usr/share/doc/SOURCES.txt`, which says what is inside and where its sources are."""
import os, re, shutil, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT, *ROOTS = map(os.path.abspath, sys.argv[1:])
KEEP = """usr/local/bin/fliks-server usr/local/bin/fliks-engine usr/local/bin/ffmpeg usr/local/bin/ffprobe
 usr/lib/jellyfin-ffmpeg usr/bin/fpcalc usr/bin/mkvmerge usr/bin/mkvpropedit app/client app/public
 usr/lib/postgresql/18 usr/share/postgresql/18 usr/bin/sh usr/bin/cat usr/bin/od usr/bin/mkdir usr/bin/mv usr/bin/rm
 etc/ssl/certs etc/nsswitch.conf etc/ld.so.conf etc/ld.so.conf.d etc/ld.so.cache usr/share/zoneinfo
 usr/share/common-licenses usr/share/doc/fliks/LICENSE""".split()
# Queries are never compiled on a box, and nothing reads XML with XSLT: two big libraries less.
SKIP = re.compile(r"llvmjit|pgxml|/bitcode(/|$)")
ARCH = next(d for d in os.listdir(f"{ROOTS[0]}/usr/lib") if d.endswith("-linux-gnu"))
FFMPEG = "usr/lib/jellyfin-ffmpeg"
LIBS = [f"usr/lib/{ARCH}", "usr/lib", "usr/local/lib", f"usr/lib/{ARCH}/mkvtoolnix", f"{FFMPEG}/lib"]
done, missing, programs = set(), set(), set()
# Built from source for the image; every other program comes from a package.
OURS = {"usr/local/bin/fliks-server", "usr/local/bin/fliks-engine"}


def find(rel):
    return next((r for r in ROOTS if os.path.lexists(f"{r}/{rel}")), None)


def norm(rel):
    rel = os.path.normpath(rel.lstrip("/"))
    return "usr/" + rel if rel.split("/")[0] in ("bin", "lib", "sbin") else rel


def copy(rel):
    rel = norm(rel)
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
    programs.add(rel)
    needs = subprocess.run(["readelf", "-dl", src], capture_output=True, text=True, check=True).stdout
    for lib in re.findall(r"NEEDED.*\[(.+?)\]", needs):
        order = sorted(LIBS, key=lambda d: d.startswith(FFMPEG) != rel.startswith(FFMPEG))
        copy(next((f"{d}/{lib}" for d in order if find(f"{d}/{lib}")), lib))
    for loader in re.findall(r"interpreter: (.+?)\]", needs):
        copy(loader)


def packages():
    """The dpkg packages of all ROOTS: the one of each path, then each one's version, source and source version."""
    owner, info = {}, {}
    for root in reversed(ROOTS):
        with open(f"{root}/var/lib/dpkg/status", errors="replace") as f:
            for block in f.read().split("\n\n"):
                field = dict(re.findall(r"^(Package|Version|Source): (.+)$", block, re.M))
                if "Version" in field:
                    source, version = re.match(r"(\S+)(?: \((.+)\))?", field.get("Source", field["Package"])).groups()
                    info[field["Package"]] = (field["Version"], source, version or field["Version"])
        for name in os.listdir(f"{root}/var/lib/dpkg/info"):
            if name.endswith(".list"):
                with open(f"{root}/var/lib/dpkg/info/{name}", errors="replace") as f:
                    for line in f:
                        owner[norm(line.strip())] = name[:-5].split(":")[0]
    return owner, info


def sources(source, version, built):
    if "pgdg" in version:
        pool = source[:4] if source.startswith("lib") else source[0]
        return f"https://apt-archive.postgresql.org/pub/repos/apt/pool/main/{pool}/{source}/"
    if source.startswith("jellyfin-ffmpeg"):
        # The release is named by the package version without the codename.
        return f"https://github.com/jellyfin/jellyfin-ffmpeg/releases/tag/v{built.rsplit('-', 1)[0]}"
    return f"https://launchpad.net/ubuntu/+source/{source}/{version}"


def ffmpeg_notices(package):
    """Copies the notices of the libraries built into the ffmpeg package; stops on one they do not name."""
    with open(f"{HERE}/ffmpeg-libraries.txt") as f:
        text = f.read()
    named = {n for files in re.findall(r"^== .*\[(.*)\]:", text, re.M) for n in files.split()}
    inside = {p[len(FFMPEG) + 5:].split(".so")[0] for p in programs if p.startswith(f"{FFMPEG}/lib/")}
    # FFmpeg's own, which its copyright file covers.
    unnamed = sorted(n for n in inside - named if not re.match(r"lib(av|sw|postproc)", n))
    if unnamed:
        sys.exit(f"in no notice of ffmpeg-libraries.txt: {unnamed}")
    with open(f"{OUT}/usr/share/doc/{package}/libraries.txt", "w") as f:
        f.write(text)


def inventory(used, info):
    try:
        with open(f"{ROOTS[0]}/usr/share/fliks-versions") as f:
            ours = dict(line.split() for line in f)
    except FileNotFoundError:
        ours = {}
    text = [
        "What is in this file, and where its sources are.",
        f"Cut from the image {os.environ.get('FLIKS_IMAGE', 'unknown')}, by box/ of https://github.com/fliks-app/fliks",
        "Licence texts: /usr/share/doc/<package>/copyright and /usr/share/common-licenses. Notices of what the",
        "server and the web client hold: /app/client/THIRD-PARTY-NOTICES.md and /app/client/3rdpartylicenses.txt",
        "",
    ]
    for name, what, repo in (("fliks", "fliks-server and the web client", "fliks"), ("engine", "fliks-engine", "engine")):
        version = ours.get(name)
        url = f"https://github.com/fliks-app/{repo}" + (f"/tree/v{version}" if version and "-" not in version else "")
        text.append(f"{what}, version {version or 'not named by the image'}: {url}")
    text += [
        "Both AGPL-3.0: /usr/share/doc/fliks/LICENSE",
        "Their Rust and npm dependencies: the versions of the lock files of those sources.",
        "fliks-server also holds libarchive and the provider plugins of https://github.com/fliks-app/plugins,",
        "at the versions of server/providers.lock in its sources.",
        "",
        "Packages:",
    ]
    for package in used:
        version, source, source_version = info[package]
        text.append(f"{package} {version}: {sources(source, source_version, version)}")
        if source.startswith("jellyfin-ffmpeg"):
            release = version.rsplit("-", 1)[0]
            text += [
                f"  Its own libraries: licences in /usr/share/doc/{package}/libraries.txt, versions and addresses in",
                f"  https://github.com/jellyfin/jellyfin-ffmpeg/blob/v{release}/docker-build.sh",
            ]
    return "\n".join(text) + "\n"


for path in KEEP + [f"usr/lib/{ARCH}/libnss_files.so.2", f"usr/lib/{ARCH}/libnss_dns.so.2"]:
    copy(path)
owner, info = packages()
unowned = sorted(p for p in programs - OURS if p not in owner)
if unowned:
    sys.exit(f"from no package, so not listed: {unowned}")
used = sorted({owner[p] for p in done if p in owner and (os.path.islink(f"{OUT}/{p}") or os.path.isfile(f"{OUT}/{p}"))})
for package in used:
    copy(f"usr/share/doc/{package}/copyright")
    if info[package][1].startswith("jellyfin-ffmpeg"):
        ffmpeg_notices(package)
with open(f"{OUT}/usr/share/doc/SOURCES.txt", "w") as f:
    f.write(inventory(used, info))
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
