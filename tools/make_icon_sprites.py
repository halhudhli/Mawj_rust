"""Films each animated SVG icon into a sprite sheet (white on transparent), 30 frames a second.
Usage: python3 tools/make_icon_sprites.py <folder with the svg files> <output folder>
The first frame is the rest pose. Sheets are 10 frames wide; the frame counts are printed."""
import sys, io, pathlib, re
from PIL import Image
from playwright.sync_api import sync_playwright
ICONS = {"home-write": (.25, 2.25), "projector-throw": (0, 0), "videos-next": (0, 0), "search-sparkle-catch": (0, 0),
         "bookmarks-cycle": (0, 0), "settings-ratchet": (0, 0), "radio-tower-broadcast": (0, 0),
         "user-switch-swap": (0, 0), "puzzle-plug": (0, 0), "brush-paint": (0, 0), "play-circle-start": (0, 0),
         "subtitles-sparkle-transcribe": (0, 0), "download-absorb": (0, 0), "sparkles-spark": (0, 0), "info-drop": (0, 0)}
PX, COLS, FPS = 72, 10, 30
src, out = map(pathlib.Path, sys.argv[1:3])
with sync_playwright() as p:
    b = p.chromium.launch()
    page = b.new_page(viewport={"width": PX, "height": PX})
    for name, (a, z) in ICONS.items():
        svg = (src / f"{name}.svg").read_text().replace('width="16" height="16"', f'width="{PX}" height="{PX}" style="overflow:hidden"', 1)
        # (0, 0): the whole of its own length.
        z = z or float(re.search(r'dur="([\d.]+)s"', svg)[1])
        page.set_content(f'<body style="margin:0;color:#fff;background:transparent">{svg}</body>')
        page.evaluate("document.querySelector('svg').pauseAnimations()")
        times = [0.0] + [a + i / FPS for i in range(int((z - a) * FPS) + 1)] + [0.0]
        sheet = Image.new("RGBA", (PX * COLS, PX * -(-len(times) // COLS)))
        for i, t in enumerate(times):
            page.evaluate("t => document.querySelector('svg').setCurrentTime(t)", t)
            im = Image.open(io.BytesIO(page.screenshot(omit_background=True)))
            sheet.paste(im, (i % COLS * PX, i // COLS * PX))
        sheet.save(out / f"{name}.png")
        print(name, len(times))
