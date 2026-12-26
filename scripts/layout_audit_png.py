"""Draw the screens `layout_audit_dump` wrote (one JSON per screen) as PNGs.

    GUINEANOTE_LAYOUT_AUDIT_DIR=target/layout-audit \
      cargo test -p guinea-tui layout_audit_dump -- --ignored --nocapture
    python scripts/layout_audit_png.py target/layout-audit [name-filter ...]

A moving screen, from the frames a PTY probe kept:

    python scripts/pty_ai_progress.py --cast target/ai.json
    python scripts/layout_audit_png.py --gif target/ai.json out.gif 0 12 20

Needs Pillow (python -m pip install --target target/pty-tools Pillow).
Dev-only evidence for UI reviews; never changes a project file.
"""
import json
import os
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "target" / "pty-tools"))
from PIL import Image, ImageDraw, ImageFont  # noqa: E402

NAMED = {
    "black": "#090e17", "red": "#efaa91", "green": "#86d38a", "yellow": "#dbad5b",
    "blue": "#bdd9b3", "magenta": "#bad68a", "cyan": "#86d38a", "gray": "#bbb6a5",
    "darkgray": "#91816b", "lightred": "#efaa91", "lightgreen": "#86d38a",
    "lightyellow": "#dbad5b", "lightblue": "#bdd9b3", "lightmagenta": "#bad68a",
    "lightcyan": "#86d38a", "white": "#f8f5ec",
}


def xterm(index):
    if index < 16:
        return list(NAMED.values())[index % len(NAMED)]
    if index >= 232:
        v = 8 + (index - 232) * 10
        return f"#{v:02x}{v:02x}{v:02x}"
    index -= 16
    steps = [0, 95, 135, 175, 215, 255]
    return "#%02x%02x%02x" % (steps[index // 36], steps[index // 6 % 6], steps[index % 6])


def color(value, default):
    if not value:
        return default
    if value.startswith("#"):
        return value
    if value.startswith("i") and value[1:].isdigit():
        return xterm(int(value[1:]))
    return NAMED.get(value, default)


def font(bold):
    if os.name == "nt":
        return ImageFont.truetype("C:/Windows/Fonts/consolab.ttf" if bold else "C:/Windows/Fonts/consola.ttf", 18)
    name = "DejaVuSansMono-Bold.ttf" if bold else "DejaVuSansMono.ttf"
    return ImageFont.truetype(f"/usr/share/fonts/truetype/dejavu/{name}", 18)


def paint(width, height, cells):
    regular, strong = font(False), font(True)
    cw = round(regular.getlength("M"))
    ch = sum(regular.getmetrics())
    pad = 12
    image = Image.new("RGB", (width * cw + pad * 2, height * ch + pad * 2), "#090e17")
    pen = ImageDraw.Draw(image)
    for i, (symbol, fg, bg, bold) in enumerate(cells):
        x, y = pad + (i % width) * cw, pad + (i // width) * ch
        pen.rectangle((x, y, x + cw - 1, y + ch - 1), fill=color(bg, "#090e17"))
    for i, (symbol, fg, bg, bold) in enumerate(cells):
        if symbol.strip():
            x, y = pad + (i % width) * cw, pad + (i // width) * ch
            pen.text((x, y), symbol, font=strong if bold else regular, fill=color(fg, "#f8f5ec"))
    return image


def draw(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    out = path.with_suffix(".png")
    paint(data["width"], data["height"], data["cells"]).save(out)
    return out


def animate(cast, out, start, end, rows):
    """The frames `pty_ai_progress.py --cast` kept between `start` and `end`
    seconds, at the pace they reached the terminal."""
    frames = [f for f in json.loads(Path(cast).read_text(encoding="utf-8")) if start <= f[0] < end]
    images, delays, now = [], [], 0
    for (at, frame), (later, _) in zip(frames, frames[1:]):
        frame = frame[:rows]
        cells = [(symbol or " ", *(f"#{c}" if len(c) == 6 and c not in ("yellow",) else "" for c in (fg, bg)), bold)
                 for row in frame for symbol, fg, bg, bold in row]
        images.append(paint(len(frame[0]), len(frame), cells).quantize(128, dither=Image.Dither.NONE))
        # GIF counts hundredths of a second: carry the rest over.
        until = round((later - start) * 100)
        delays.append(max(2, until - now) * 10)
        now += delays[-1] // 10
    images[0].save(out, save_all=True, append_images=images[1:], duration=delays, loop=0, optimize=False)
    return out


def main():
    if sys.argv[1] == "--gif":
        # --gif CAST OUT START END ROWS
        cast, out, start, end, rows = sys.argv[2:7]
        print(animate(cast, out, float(start), float(end), int(rows)))
        return
    folder = Path(sys.argv[1])
    filters = sys.argv[2:]
    for path in sorted(folder.glob("*.json")):
        if filters and not any(f in path.stem for f in filters):
            continue
        print(draw(path))


if __name__ == "__main__":
    main()
