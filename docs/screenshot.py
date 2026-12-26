#!/usr/bin/env python3
"""Draw the screenshots of the README from whodo --demo. Needs tmux, and `cargo build --release` before.

    python3 docs/screenshot.py        writes docs/*.svg
"""
import html, os, re, subprocess, time

HERE = os.path.dirname(os.path.abspath(__file__))
SHOTS = {  # file: (columns, lines, light?, language, keys[, option])
    "main": (156, 38, False, "en", ("Down",) * 3),
    "permission": (124, 31, False, "en", ("a",)),
    "details": (124, 39, False, "en", ("Down",) * 3 + ("Enter",)),
    "machines": (124, 34, False, "en", ("Down",) * 5, "--machines"),
    "phone": (48, 42, False, "en", ()),
    "overview": (124, 31, False, "en", ("o",)),
    "light": (156, 38, True, "en", ("Down",) * 3),
}
W, H, TOP, PAD = 8.4, 18, 38, 14
DARK = ("#0f1117", "#e6e6e6", ["#1b1d23", "#e8806f", "#5fb760", "#c99a3b", "#5b8def", "#b07fd8", "#5fc0c8", "#e6e6e6"])
LIGHT = ("#ffffff", "#24292f", DARK[2])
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
                    value = shade(n[1], palette)
                    del n[:2]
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
        return "".join('<circle cx="%.1f" cy="%.1f" r="1.2" fill="%s"/>' % (x + 2.2 + 4.1 * i, y + 2.6 + 4.3 * j, color)
                       for bit, i, j in DOTS if code - 0x2800 & bit)
    if 0x2581 <= code <= 0x2588:
        size = H * (code - 0x2580) / 8
        return '<rect x="%.1f" y="%.1f" width="%.1f" height="%.1f" fill="%s"/>' % (x, y + H - size, W + .1, size, color)
    if c in "─▌":
        box = (x, y + H / 2, W + .1, 1) if c == "─" else (x, y, W / 2, H)
        return '<rect x="%.1f" y="%.1f" width="%.1f" height="%.1f" fill="%s"/>' % (box + (color,))
    return None


def svg(text, columns, lines, theme):
    width, height = columns * W + 2 * PAD, lines * H + TOP + PAD
    out = ['<svg xmlns="http://www.w3.org/2000/svg" width="%.0f" height="%.0f" viewBox="0 0 %.0f %.0f" font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,'
           'monospace" font-size="14">' % (width, height, width, height),
           '<rect x=".5" y=".5" width="%.0f" height="%.0f" rx="10" fill="%s" stroke="#8b949e" stroke-opacity=".4"/>' % (width - 1, height - 1, theme[0])]
    out += ['<circle cx="%d" cy="19" r="5.5" fill="%s"/>' % (20 + 19 * i, c) for i, c in enumerate(("#ff5f57", "#febc2e", "#28c840"))]
    for row, line in enumerate(cells(text, theme)):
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
                        PAD + (i + word.start()) * W, y + 13.5, color, ' font-weight="700"' if bold else "", len(word[0]) * W, html.escape(word[0])))
            i = end
    return "\n".join(out + ["</svg>", ""])


def main():
    tmux = ["tmux", "-L", "whodo-shot", "-f", "/dev/null"]
    for name, (columns, lines, light, language, keys, *option) in SHOTS.items():
        theme = LIGHT if light else DARK
        subprocess.run(tmux + ["new-session", "-d", "-x", str(columns), "-y", str(lines), "sleep 1; exec env -u NO_COLOR TERM=xterm-256color "
                               "WHODO_LANG=%s '%s/../target/release/whodo' --demo %s" % (language, HERE, " ".join(option))], check=True)
        try:
            subprocess.run(tmux + ["set", "-g", "window-style", "bg=%s,fg=%s" % theme[:2]], check=True)  # whodo asks for it
            time.sleep(3)
            for key in keys:
                subprocess.run(tmux + ["send-keys", key], check=True)
                time.sleep(.4)
            text = subprocess.run(tmux + ["capture-pane", "-pe"], check=True, stdout=subprocess.PIPE).stdout.decode().rstrip("\n")
        finally:
            subprocess.run(tmux + ["kill-server"])
        with open(os.path.join(HERE, name + ".svg"), "w", encoding="utf-8") as f:
            f.write(svg(text, columns, lines, theme))


if __name__ == "__main__":
    main()
