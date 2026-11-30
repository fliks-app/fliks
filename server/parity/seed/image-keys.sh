#!/usr/bin/env bash
# SQL fixing the image key pads and dropping the upgrade grace, so every keyed URL of a recording is deterministic.
set -euo pipefail
python3 - "$(dirname "$0")/../../fixtures/image-keys/vectors.json" <<'PY'
import json, sys
v = json.load(open(sys.argv[1]))
for p in ("image", "abs"):
    print(f"UPDATE image_keys SET ipad = '\\x{v[p]['ipad']}', opad = '\\x{v[p]['opad']}' WHERE purpose = '{p}';")
print("DELETE FROM app_settings WHERE key = 'images.keyless_until';")
PY
