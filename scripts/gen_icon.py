"""Export the Windows, tray and README icons from assets/icon-1024.png.

After changing assets/icon.svg, export it to the 1024 px PNG first.
Run this script with Pillow installed. Normal builds use the committed files.
"""
from pathlib import Path

from PIL import Image

ASSETS = Path(__file__).resolve().parents[1] / "assets"
SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)


def build():
    with Image.open(ASSETS / "icon-1024.png") as source:
        if source.size != (1024, 1024):
            raise ValueError("Expected a 1024 × 1024 master icon")
        icon = source.convert("RGBA")
    icon.save(ASSETS / "icon.ico", sizes=[(n, n) for n in SIZES])
    for size, name in ((256, "icon.png"), (32, "icon-32.png")):
        icon.resize((size, size), Image.Resampling.LANCZOS).save(ASSETS / name)


if __name__ == "__main__":
    build()
