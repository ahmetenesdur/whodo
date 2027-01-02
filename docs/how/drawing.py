"""From screens to pictures. The program itself is drawn by docs/screenshot.py of the repository; this adds what goes around it."""
import atexit
import base64
import hashlib
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile

import numpy
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
ART = os.path.join(HERE, "art")
FONTS = os.path.join(ART, "fonts")
WORK = tempfile.mkdtemp(prefix="whodo-how-")  # what has been drawn once is not drawn again
atexit.register(shutil.rmtree, WORK, ignore_errors=True)
CHROME = os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")

AMBER = "#FFC45A"
COLORS = {  # the words above the moving picture, and its key caps
    "dark": {"page": "#0d1117", "ink": "#E3E8F4", "quiet": "#8b95a6", "line": "#3d444d", "cap": "#151b23", "key": "#c9d1d9"},
    "light": {"page": "#ffffff", "ink": "#1B2560", "quiet": "#59636e", "line": "#c9d1da", "cap": "#f6f8fa", "key": "#24292f"},
}
S = None  # docs/screenshot.py


def use(repository):
    """Load the drawing code of the repository, and add two things to it."""
    global S
    os.environ["FONT"] = FONTS
    spec = importlib.util.spec_from_file_location("screenshot", os.path.join(repository, "docs", "screenshot.py"))
    S = importlib.util.module_from_spec(spec)
    keep, sys.dont_write_bytecode = sys.dont_write_bytecode, True
    spec.loader.exec_module(S)
    sys.dont_write_bytecode = keep
    drawn = S.drawn

    def marks(c, x, y, color):
        """The typeface has no ◐ and ○, and every system fills in others: here they are shapes, like the bars and lines."""
        if c in "◐○":
            middle, height, r = x + S.W / 2, y + S.H / 2 - .15, 4.15
            half = '<path d="M%.2f %.2fA%.2f %.2f 0 0 0 %.2f %.2fZ" fill="%s"/>' % (middle, height - r, r, r, middle, height + r, color)
            return '<circle cx="%.2f" cy="%.2f" r="%.2f" fill="none" stroke="%s"/>%s' % (middle, height, r, color, half if c == "◐" else "")
        if c in "╭╮╰╯":  # the corners of the buttons on a phone, joined to their lines
            right, down = c in "╭╰", c in "╭╮"
            cx, cy = x + S.W / 2 + .5, y + S.H / 2 + .5
            ex, ey = x + S.W + .1 if right else x, y + S.H + .1 if down else y
            return '<path d="M%.2f %.2fL%.2f %.2fQ%.2f %.2f %.2f %.2fL%.2f %.2f" fill="none" stroke="%s"/>' % (
                cx, ey, cx, cy + (4 if down else -4), cx, cy, cx + (4 if right else -4), cy, ex, cy, color)
        return drawn(c, x, y, color)

    S.drawn = marks
    return S


def face(name, file):
    data = base64.b64encode(open(os.path.join(FONTS, file), "rb").read()).decode()
    return "@font-face{font-family:%s;src:url(data:font/woff2;base64,%s)}" % (name, data)


def picture(drawing, width, height, scale):
    """HTML or SVG as an RGBA picture, transparent where nothing is drawn. `width` and `height` as shown, `scale` times as sharp."""
    # Sharp edges for the cells, or fine lines would show between them. Rounded shapes carry the word "soft".
    drawing = re.sub(r"<rect (?!class=\"soft\"|x=\"\.5\")", '<rect shape-rendering="crispEdges" ', drawing)
    if sys.platform != "darwin":  # macOS draws letters a little stronger than Linux; this brings them close together
        drawing = re.sub(r'(<text [^>]*?)fill="(#[0-9a-fA-F]{6})"', r'\1fill="\2" stroke="\2" stroke-width=".28"', drawing)
    page = "<!doctype html><meta charset=utf-8><style>html,body{margin:0;background:transparent}svg{display:block}</style>" + drawing
    file = os.path.join(WORK, hashlib.sha256(repr((page, width, height, scale)).encode()).hexdigest()[:24] + ".png")
    if not os.path.exists(file):
        with tempfile.TemporaryDirectory() as folder:
            source, shot = os.path.join(folder, "page.html"), os.path.join(folder, "shot.png")
            with open(source, "w", encoding="utf-8") as f:
                f.write(page)
            subprocess.run([CHROME, "--headless", "--no-first-run", "--disable-background-networking", "--disable-component-update", "--disable-sync", "--user-data-dir=" + folder + "/profile", "--hide-scrollbars", "--force-color-profile=srgb",
                            "--force-device-scale-factor=%g" % scale, "--default-background-color=00000000", "--virtual-time-budget=3000",
                            "--window-size=%d,%d" % (max(width, 700), height + 200), "--screenshot=" + shot, "file://" + source],
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            Image.open(shot).convert("RGBA").crop((0, 0, round(width * scale), round(height * scale))).save(file)
    return Image.open(file).convert("RGBA")


def filled(width, height, color):
    """The color of the page behind a picture: it can then be read wherever somebody opens it."""
    return '<rect width="%d" height="%d" fill="%s"/>' % (width, height, color)


def part(screen, theme, pieces, columns, width, ground, side=0, above=0, below=0, gap=0, middle=False):
    """Some lines of a screen as a drawing as wide as `width`: [(first line, number of lines), ...], columns (from, to).
    What is left over stands on the right, or half of it on each side with `middle`."""
    first, last = columns
    k = (width - 2 * side) / ((last - first) * S.W)
    near = lambda exact, whole: whole if abs(whole / exact - 1) < .025 else exact
    wide, high = near(S.W * k, int(S.W * k * 2) / 2), near(S.H * k, round(S.H * k))  # cells of whole pixels: walls and roofs without soft edges
    left = side + (round(width - 2 * side - (last - first) * wide) / 2 if middle else 0)
    y, out = above, []
    for line, count in pieces:
        out.append('<g transform="translate(%.2f %.2f) scale(%.5f %.5f)">%s</g>' % (
            left - (S.PAD + first * S.W) * wide / S.W, y - S.TOP * high / S.H, wide / S.W, high / S.H, S.frame(screen, theme, line, count, last)))
        y += count * high + gap
    height = round(y - gap + below)
    return S.opened(width, height) + filled(width, height, ground) + "\n".join(out) + "</svg>", height


# Putting pictures together. They are arrays of floats whose colors are already multiplied by how solid they are.

def solid(image):
    a = numpy.asarray(image, numpy.float32)
    return numpy.dstack([a[..., :3] * (a[..., 3:] / 255), a[..., 3]])


def lay(below, above, x, y, strength=1.):
    """Lay one picture on another, with its left upper corner at x, y."""
    x, y = round(x), round(y)
    h, w = above.shape[:2]
    left, top, right, bottom = max(x, 0), max(y, 0), min(x + w, below.shape[1]), min(y + h, below.shape[0])
    if right > left and bottom > top:
        new = above[top - y:bottom - y, left - x:right - x] * strength
        below[top:bottom, left:right] = new + below[top:bottom, left:right] * (1 - new[..., 3:] / 255)


def image(array):
    alpha = numpy.maximum(array[..., 3:], 1e-3) / 255
    return Image.fromarray(numpy.dstack([array[..., :3] / alpha, array[..., 3]]).round().clip(0, 255).astype(numpy.uint8))


def save(pictures, file, seconds=None):
    """A WebP without loss; with `seconds`, how long each picture stays, a moving one that starts again by itself."""
    os.makedirs(os.path.dirname(file), exist_ok=True)
    pictures = pictures if isinstance(pictures, list) else [pictures]
    more = {}
    if seconds:
        at = [round(1000 * sum(seconds[:i])) for i in range(len(seconds) + 1)]
        more = dict(save_all=True, append_images=pictures[1:], duration=[b - a for a, b in zip(at, at[1:])], loop=0,
                    background=(0, 0, 0, 0), minimize_size=False, allow_mixed=False, kmin=9998, kmax=9999)
    pictures[0].save(file, "WEBP", lossless=True, quality=60 if seconds else 80, method=4 if seconds else 6, **more)
    return file
