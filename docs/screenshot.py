#!/usr/bin/env python3
"""Take the pictures of the README from whodo --demo.

    cargo build --release && python3 docs/screenshot.py [name …]        writes docs/*.png

"dark" and "light" are the main screen; they go into hero-dark.png, hero-light.png and social.png.
"phone-needs" and "phone-quiet" go into phone-dark.png and phone-light.png.

Needs tmux, Google Chrome (or CHROME=path) and the typeface JetBrains Mono: FONT=folder with its .woff2 files.
"""
import base64, html, os, re, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
CHROME = os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
WIDE = (142, 48)  # everything whodo has to show: the list, and the selected agent beside it
PHONE = (46, 46)
W, H, TOP, PAD, SIZE = 9, 21, 58, 26, 15
DARK = ("#0d1017", "#e8eaed", ["#1b1d23", "#ee8379", "#69c06a", "#d7a647", "#6d9bf1", "#b98ae0", "#6cc3cc", "#e8eaed"])
LIGHT = ("#ffffff", "#24292f", DARK[2])
SHOTS = {  # file: (size, theme, keys, options)
    "dark": (WIDE, DARK, (), ()),
    "light": (WIDE, LIGHT, (), ()),
    "overview": ((142, 35), DARK, ("o",), ()),
    "machines": (WIDE, DARK, (), ("--machines",)),
    "phone-needs": (PHONE, DARK, (), ()),
    "phone-quiet": (PHONE, DARK, ("a", "y"), ()),
}
PARTS = {  # file: (size, columns, only the lines that matter: keys, first line, number of lines)
    "permission": (WIDE, 82, ((("a",), 43, 5), (("a", "y"), 39, 9))),
    "finished": ((84, 46), 84, ((("o",), 0, 1), (("o",), 25, 10))),
}
DOTS = ((1, 0, 0), (2, 0, 1), (4, 0, 2), (64, 0, 3), (8, 1, 0), (16, 1, 1), (32, 1, 2), (128, 1, 3))


def shade(n, palette):
    if n < 16:
        return palette[n % 8]
    if n >= 232:
        return "#" + "%02x" % (8 + (n - 232) * 10) * 3
    level = lambda i: 0 if i == 0 else 55 + 40 * i
    n -= 16
    return "#%02x%02x%02x" % (level(n // 36), level(n // 6 % 6), level(n % 6))


def cells(text, theme):
    """Per line, a list of (character, color, background, bold)."""
    back, fore, palette = theme
    color = under = None
    bold = False
    for line in text.split("\n"):
        out = []
        for token in re.split(r"(\x1b\[[0-9;:]*m)", line):
            code = re.match(r"\x1b\[([0-9;:]*)m", token)
            if not code:
                out += [(c, color or fore, under, bold) for c in token]
                continue
            n = [int(x or 0) for x in code[1].replace(":", ";").split(";")]
            while n:
                a = n.pop(0)
                if a == 0:
                    color, under, bold = None, None, False
                elif a in (1, 22):
                    bold = a == 1
                elif 30 <= a < 38:
                    color = palette[a - 30]
                elif a in (38, 48):
                    exact = n[0] == 2
                    value = "#%02x%02x%02x" % tuple(n[1:4]) if exact else shade(n[1], palette)
                    del n[:4 if exact else 2]
                    color, under = (value, under) if a == 38 else (color, value)
                elif a == 39:
                    color = None
                elif a == 49:
                    under = None
        yield out


def drawn(c, x, y, color):
    """Bars, lines and dots as shapes, so they look the same with every font; None for other characters."""
    code = ord(c)
    if 0x2800 <= code < 0x2900:
        return "".join('<circle cx="%.1f" cy="%.1f" r="1.35" fill="%s"/>' % (x + 2.3 + 4.4 * i, y + 2.9 + 5.05 * j, color)
                       for bit, i, j in DOTS if code - 0x2800 & bit)
    if 0x2581 <= code <= 0x2588:
        size = H * (code - 0x2580) / 8
        return '<rect x="%.1f" y="%.1f" width="%.1f" height="%.1f" fill="%s"/>' % (x, y + H - size, W + .1, size, color)
    if c == "▀":
        return '<rect x="%.1f" y="%.1f" width="%.1f" height="%.1f" fill="%s"/>' % (x, y, W + .1, H / 2 + .1, color)
    if c in "─│▌":
        box = {"─": (x, y + H / 2, W + .1, 1), "│": (x + W / 2, y, 1, H + .1), "▌": (x, y, W / 2.4, H)}[c]
        return '<rect x="%.1f" y="%.1f" width="%.1f" height="%.1f" fill="%s"/>' % (box + (color,))
    return None


def frame(text, theme, first=0, count=None, columns=None):
    """The shapes and words of one screen, or of a part of it."""
    out = []
    for row, line in enumerate(list(cells(text, theme))[first:None if count is None else first + count]):
        line = line[:columns]
        y, i = TOP + row * H, 0
        while i < len(line):
            c, color, under, bold = line[i]
            end = i + 1
            shape = drawn(c, PAD + i * W, y, color)
            if shape is None:  # one run of equal style; long gaps end it
                while end < len(line) and line[end][1:] == line[i][1:] and drawn(line[end][0], 0, 0, "") is None:
                    end += 1
            if under:
                out.append('<rect x="%.1f" y="%d" width="%.1f" height="%d" fill="%s"/>' % (PAD + i * W, y, (end - i) * W + .1, H, under))
            if shape is not None:
                out.append(shape)
            else:
                for word in re.finditer(r"\S+(?: \S+)*", "".join(cell[0] for cell in line[i:end])):
                    out.append('<text x="%.1f" y="%.1f" fill="%s"%s textLength="%.1f">%s</text>' % (
                        PAD + (i + word.start()) * W, y + 15.5, color, ' font-weight="700"' if bold else "", len(word[0]) * W, html.escape(word[0])))
            i = end
    return "\n".join(out)


def opened(width, height):
    """The beginning of a drawing, with its typeface."""
    faces = "".join("@font-face{font-family:M;font-weight:%d;src:url(data:font/woff2;base64,%s)}" % (weight, base64.b64encode(
        open(os.path.join(os.environ["FONT"], "JetBrainsMono-%s.woff2" % name), "rb").read()).decode()) for weight, name in ((400, "Regular"), (700, "Bold")))
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" font-family="M" font-size="%d" style="font-variant-ligatures:none">'
            '<style>%s</style>' % (width, height, SIZE, faces))


def bare(text, columns, lines, theme):
    """The screen alone, as it fills a phone."""
    width, height = columns * W + 2 * PAD - 8, lines * H + 20
    return ('%s<rect width="%d" height="%d" fill="%s"/><g transform="translate(-4 %d)">%s</g></svg>' % (
        opened(width, height), width, height, theme[0], 10 - TOP, frame(text, theme))), width, height


def window(text, columns, lines, theme):
    """The terminal window with one screen."""
    width, height = columns * W + 2 * PAD, lines * H + TOP + PAD - 8
    line, quiet = ("#ffffff", "#8b929c") if theme is DARK else ("#000000", "#6a727c")
    out = [opened(width, height),
           '<rect x=".5" y=".5" width="%d" height="%d" rx="12" fill="%s" stroke="%s" stroke-opacity=".16"/>' % (width - 1, height - 1, theme[0], line)]
    out += ['<circle cx="%d" cy="23" r="6" fill="%s"/>' % (25 + 20 * i, c) for i, c in enumerate(("#ff5f57", "#febc2e", "#28c840"))]
    out.append('<text x="%d" y="28" text-anchor="middle" font-size="13" fill="%s">whodo</text>' % (width // 2, quiet))
    return "\n".join(out + [frame(text, theme), "</svg>"]), width, height


def parts(size, columns, pieces):
    """Parts of a screen, one below the other."""
    width, y, out = columns * W + 2 * PAD - 8, 0, []
    for keys, first, count in pieces:
        height = count * H + 40
        out.append('<rect x=".5" y="%.1f" width="%d" height="%d" rx="12" fill="%s" stroke="#fff" stroke-opacity=".16"/><g transform="translate(-4 %d)">%s</g>' % (
            y + .5, width - 1, height - 1, DARK[0], y + 20 - TOP, frame(play(*size, DARK, keys), DARK, first, count, columns)))
        y += height + 14
    return "\n".join([opened(width, y - 14)] + out + ["</svg>"]), width, y - 14


def picture(name, drawing, width, height):
    """Twice as sharp as it is shown, with nothing behind the round corners."""
    with tempfile.TemporaryDirectory() as folder:
        page = os.path.join(folder, "page.html")
        with open(page, "w", encoding="utf-8") as f:
            f.write("<!doctype html><meta charset=utf-8><style>body{margin:0}svg{display:block}</style>" + drawing)
        subprocess.run([CHROME, "--headless", "--user-data-dir=" + folder + "/profile", "--hide-scrollbars", "--force-device-scale-factor=2",
                        "--default-background-color=00000000", "--window-size=%d,%d" % (width, height), "--virtual-time-budget=3000",
                        "--screenshot=" + os.path.join(HERE, name + ".png"), "file://" + page], check=True, stderr=subprocess.DEVNULL)


def play(columns, lines, theme, keys, option=()):
    """The screen after these keys."""
    tmux = ["tmux", "-L", "whodo-shot", "-f", "/dev/null"]
    zone = "X%+d" % (time.gmtime().tm_hour - 17)  # late afternoon, so that the day has something to show
    subprocess.run(tmux + ["new-session", "-d", "-x", str(columns), "-y", str(lines), "sleep 1; exec env -u NO_COLOR TERM=xterm-256color COLORTERM=truecolor "
                           "WHODO_LANG=en TZ=%s '%s/../target/release/whodo' --demo %s" % (zone, HERE, " ".join(option))], check=True)
    try:
        subprocess.run(tmux + ["set", "-g", "window-style", "bg=%s,fg=%s" % theme[:2]], check=True)  # whodo asks for it
        time.sleep(3)
        for key in keys:
            subprocess.run(tmux + ["send-keys", key], check=True)
            time.sleep(.8)  # an answer right behind the question does not count
        return subprocess.run(tmux + ["capture-pane", "-pe"], check=True, stdout=subprocess.PIPE).stdout.decode().rstrip("\n")
    finally:
        subprocess.run(tmux + ["kill-server"])


def main():
    for name, ((columns, lines), theme, keys, options) in SHOTS.items():
        if not sys.argv[1:] or name in sys.argv[1:]:
            draw = bare if name.startswith("phone-") else window
            picture(name, *draw(play(columns, lines, theme, keys, options), columns, lines, theme))
    for name, of in PARTS.items():
        if not sys.argv[1:] or name in sys.argv[1:]:
            picture(name, *parts(*of))


if __name__ == "__main__":
    main()
