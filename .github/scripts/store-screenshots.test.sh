#!/usr/bin/env bash
# Self-test of the screenshot slot/locale mapping and the "differs" check of play-publish.py and asc-submit.py.
cd "$(dirname "$0")" || exit 1
exec python3 -I - <<'PY'
import hashlib, importlib.util, pathlib, tempfile

def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), name + ".py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

play, asc = load("play-publish"), load("asc-submit")
root = pathlib.Path(tempfile.mkdtemp())
for rel in ("android/screenshots/en-US/phone/02-b.jpg", "android/screenshots/en-US/phone/01-a.jpg",
            "android/screenshots/en-US/tv/01-a.jpg", "android/screenshots/de-DE/phone/01-a.jpg",
            "ios/screenshots/en-US/iphone-63/01-a.jpg", "ios/screenshots/en-US/ipad-13/01-a.jpg",
            "appletv/screenshots/en-US/01-a.jpg", "macos/screenshots/en-US/01-a.jpg"):
    f = root / rel
    f.parent.mkdir(parents=True, exist_ok=True)
    f.write_bytes(rel.encode())

got = [(l, t, [f.name for f in fs]) for l, t, fs in play.local_screenshots(root / "android/screenshots", ["en-US", "fr-FR"])]
assert got == [("en-US", "phoneScreenshots", ["01-a.jpg", "02-b.jpg"]), ("en-US", "tvScreenshots", ["01-a.jpg"])], got
for platform, want in (("IOS", ["APP_IPHONE_61", "APP_IPAD_PRO_3GEN_129"]), ("TV_OS", ["APP_APPLE_TV"]),
                       ("MAC_OS", ["APP_DESKTOP"])):
    assert [t for t, _ in asc.local_screenshots(root, platform, "en-US")] == want, platform
assert list(asc.local_screenshots(root, "IOS", "fr-FR")) == []

files = sorted((root / "android/screenshots/en-US/phone").glob("*.jpg"))
sha = [{"sha256": hashlib.sha256(f.read_bytes()).hexdigest().upper()} for f in files]
assert not play.differs(sha, files) and play.differs(sha[::-1], files) and play.differs(sha[:1], files)
md5 = [hashlib.md5(f.read_bytes()).hexdigest() for f in files]
assert not asc.differs(md5, files) and asc.differs(md5[::-1], files) and asc.differs([None, None], files)
local = dict(asc.local_screenshots(root, "IOS", "en-US"))
assert asc.stale_sets({"APP_IPHONE_67": "a", "APP_IPHONE_61": "b", "APP_IPAD_PRO_3GEN_129": "c"}, local) == ["a"]
assert asc.stale_sets({"APP_IPHONE_61": "b"}, local) == []
print("ok")
PY
