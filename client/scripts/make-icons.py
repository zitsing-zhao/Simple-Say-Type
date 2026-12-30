"""Draws the app's one mark, a white sound wave on green, in every size the app needs.

    python client/scripts/make-icons.py      (needs Pillow)

Small sizes are drawn on whole pixels so that they stay sharp in the tray. SimpleApp.tsx has the same drawing.
"""
from pathlib import Path

from PIL import Image, ImageDraw

ICONS = Path(__file__).resolve().parent.parent / 'src-tauri' / 'icons'
GREEN, WHITE = (23, 107, 85, 255), (255, 255, 255, 255)
WAVE = (2 / 12, 8 / 12, 1, 8 / 12, 2 / 12)  # heights of the bars, tallest = 1
# size: (bars, bar width, gap, tallest bar), all in whole pixels
SMALL = {16: (3, 2, 2, 10), 20: (5, 2, 1, 12), 24: (5, 2, 2, 14), 32: (5, 2, 3, 18), 48: (5, 4, 3, 28)}


def mark(size: int) -> Image.Image:
    scale = 8 if size <= 256 else 4
    image = Image.new('RGBA', (size * scale,) * 2)
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((0, 0, size * scale - 1, size * scale - 1), size * scale / 4, GREEN)
    count, width, gap, tallest = SMALL.get(size, (5, size * .0656, size * .0469, size * .52))
    wave = WAVE if count == 5 else WAVE[1:4]
    left = (size - count * width - (count - 1) * gap) / 2
    for i, share in enumerate(wave):
        height = max(width, share * tallest)
        if size in SMALL:
            height = round(height / 2) * 2
        x, y = left + i * (width + gap), (size - height) / 2
        draw.rounded_rectangle((x * scale, y * scale, (x + width) * scale - 1, (y + height) * scale - 1),
                               width * scale / 2 if size >= 48 else 0, WHITE)
    return image.resize((size, size), Image.BOX)


if __name__ == '__main__':
    for name, size in {'32x32': 32, '128x128': 128, '128x128@2x': 256, 'icon': 512,
                       'tray-16': 16, 'tray-20': 20, 'tray-24': 24, 'tray-32': 32}.items():
        mark(size).save(ICONS / f'{name}.png', optimize=True)
    sizes = (256, 128, 64, 48, 32, 24, 16)
    images = [mark(size) for size in sizes]
    images[0].save(ICONS / 'icon.ico', sizes=[(size, size) for size in sizes], append_images=images[1:])
    mark(1024).save(ICONS / 'icon.icns')
