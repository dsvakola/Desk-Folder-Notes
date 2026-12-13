"""Makes the Store logo images in msix/Assets from src-tauri/icons/icon.png.
Run only when the icon changes (needs Python with Pillow); the PNGs are kept in the repository."""
from pathlib import Path
from PIL import Image

root = Path(__file__).resolve().parent.parent
icon = Image.open(root / "src-tauri" / "icons" / "icon.png").convert("RGBA")
out = root / "msix" / "Assets"
out.mkdir(exist_ok=True)


def tile(name, w, h, fill=0.74):
    canvas = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    side = int(min(w, h) * fill)
    img = icon.resize((side, side), Image.LANCZOS)
    canvas.paste(img, ((w - side) // 2, (h - side) // 2), img)
    canvas.save(out / name)


def plain(name, size):
    icon.resize((size, size), Image.LANCZOS).save(out / name)


for scale, f in ((100, 1), (200, 2), (400, 4)):
    plain(f"StoreLogo.scale-{scale}.png", 50 * f)
    plain(f"Square44x44Logo.scale-{scale}.png", 44 * f)
    tile(f"Square71x71Logo.scale-{scale}.png", 71 * f, 71 * f)
    tile(f"Square150x150Logo.scale-{scale}.png", 150 * f, 150 * f)
    tile(f"Wide310x150Logo.scale-{scale}.png", 310 * f, 150 * f, 0.7)
    tile(f"Square310x310Logo.scale-{scale}.png", 310 * f, 310 * f)
for t in (16, 24, 32, 48, 256):
    plain(f"Square44x44Logo.targetsize-{t}.png", t)
    plain(f"Square44x44Logo.targetsize-{t}_altform-unplated.png", t)
