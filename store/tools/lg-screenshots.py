#!/usr/bin/env python3
"""Write the Android TV set at LG's 1280x720 into <outdir>/<locale>/ for a Seller Lounge upload.

    uv run --with pillow python store/tools/lg-screenshots.py /tmp/fliks-lg
"""
import sys
from pathlib import Path

from PIL import Image

TV = Path(__file__).resolve().parents[1] / 'android' / 'screenshots'
out = Path(sys.argv[1])
for src in sorted(TV.glob('*/tv/*.jpg')):
    dst = out / src.parts[-3] / src.name
    dst.parent.mkdir(parents=True, exist_ok=True)
    Image.open(src).resize((1280, 720), Image.LANCZOS).save(dst, quality=92, subsampling=0)
    print(dst)
