#!/bin/sh
# Rebuild the tray pixmaps from assets/kingsmerchant.svg. Needs rsvg-convert, python3 and Pillow.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

rsvg-convert -w 1024 -h 1024 "$here/../kingsmerchant.svg" | python3 -c '
import io, sys
from PIL import Image, ImageDraw, ImageEnhance, ImageFilter

coin = Image.open(io.BytesIO(sys.stdin.buffer.read())).convert("RGBA")
# The whole coin turns to mud below 48 px, so small sizes show only the face.
face = coin.crop((145, 82, 891, 828))
mask = Image.new("L", (1492, 1492))
ImageDraw.Draw(mask).ellipse((6, 6, 1485, 1485), fill=255)
face.putalpha(mask.resize(face.size, Image.LANCZOS))

for size in (16, 22, 24, 32, 48, 64):
    art = face if size < 48 else coin
    icon = art.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")
    alpha = icon.getchannel("A")
    icon = ImageEnhance.Contrast(icon.convert("RGB")).enhance(1.2)
    icon = ImageEnhance.Brightness(icon).enhance(1.3)
    icon = icon.filter(ImageFilter.UnsharpMask(0.6, 70, 0)).convert("RGBA")
    icon.putalpha(alpha)
    r, g, b, a = icon.split()
    with open(f"{sys.argv[1]}/icon{size}.argb", "wb") as out:
        out.write(Image.merge("RGBA", (a, r, g, b)).tobytes())
' "$here"
