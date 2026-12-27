#!/usr/bin/env python3
"""Draw the screenshots of the README from whodo --demo. Needs tmux, and `cargo build --release` before.

    python3 docs/screenshot.py        writes docs/*.svg
"""
import html, os, re, subprocess, time

HERE = os.path.dirname(os.path.abspath(__file__))
SHOTS = {  # file: (columns, lines[, option])
    "machines": (100, 25, "--machines"),
    "wide": (142, 36),
}
PHONE = (46, 21)  # above the keyboard
STEPS = (  # on top of the README: keys, seconds on the screen, caption
    ((), 3.5, "One agent needs you."),
    (("a",), 3.5, "Press a to read what it wants to run."),
    (("y",), 3.5, "Press y to allow it. The agent goes on."),
    (("Down", "Down", "Enter"), 4, "Press Enter for the details of an agent."),
    (("Escape", "o"), 4, "Press o for costs and usage limits."),
)
STORIES = {"": (100, 26), "small-": (46, 24)}  # for a computer and for a phone, dark and light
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


def frame(text, theme):
    """The shapes and words of one screen."""
    out = []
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
    return "\n".join(out)


def svg(frames, columns, lines, theme):
    """A window with one screen, or with several (text, seconds, caption) in turn; the captions stand below it."""
    width, height = columns * W + 2 * PAD, lines * H + TOP + PAD
    whole = height + (38 if len(frames) > 1 else 0)
    out = ['<svg xmlns="http://www.w3.org/2000/svg" width="%.0f" height="%.0f" viewBox="0 0 %.0f %.0f" font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,'
           'monospace" font-size="14">' % (width, whole, width, whole)]
    total, start = sum(seconds for _, seconds, _ in frames), 0
    if len(frames) > 1:  # without motion, the first one stays
        out.append("<style>.f{visibility:hidden}.f0{visibility:visible}@media(prefers-reduced-motion:no-preference){")
        for i, (_, seconds, _) in enumerate(frames):
            a, b = 100 * start / total, 100 * (start + seconds) / total
            first = "0%%{visibility:visible}" if i == 0 else "0%%{visibility:hidden}%.2f%%{visibility:visible}" % a
            last = "100%{visibility:hidden}" if b < 99.99 else "100%{visibility:visible}"
            out.append(".f%d{animation:k%d %gs step-end infinite}@keyframes k%d{%s%s%s}" % (
                i, i, total, i, first.replace("%%", "%"), "%.2f%%{visibility:hidden}" % b if b < 99.99 else "", last))
            start += seconds
        out.append("}</style>")
    out.append('<rect x=".5" y=".5" width="%.0f" height="%.0f" rx="10" fill="%s" stroke="#8b949e" stroke-opacity=".4"/>' % (width - 1, height - 1, theme[0]))
    out += ['<circle cx="%d" cy="19" r="5.5" fill="%s"/>' % (20 + 19 * i, c) for i, c in enumerate(("#ff5f57", "#febc2e", "#28c840"))]
    for i, (text, _, caption) in enumerate(frames):
        out.append('<g class="f f%d">' % i)
        if caption:
            out.append('<text x="%.0f" y="%.0f" text-anchor="middle" font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif" '
                       'font-size="17" fill="%s">%s</text>' % (width / 2, height + 27, "#9198a1" if theme is DARK else "#59636e", html.escape(caption)))
        out += [frame(text, theme), "</g>"]
    return "\n".join(out + ["</svg>", ""])


def play(columns, lines, theme, steps, option=()):
    """The screen after each step's keys."""
    tmux = ["tmux", "-L", "whodo-shot", "-f", "/dev/null"]
    zone = "X%+d" % (time.gmtime().tm_hour - 17)  # late afternoon, so that the day has something to show
    subprocess.run(tmux + ["new-session", "-d", "-x", str(columns), "-y", str(lines), "sleep 1; exec env -u NO_COLOR TERM=xterm-256color "
                           "WHODO_LANG=en TZ=%s '%s/../target/release/whodo' --demo %s" % (zone, HERE, " ".join(option))], check=True)
    try:
        subprocess.run(tmux + ["set", "-g", "window-style", "bg=%s,fg=%s" % theme[:2]], check=True)  # whodo asks for it
        time.sleep(3)
        for keys in steps:
            for key in keys:
                subprocess.run(tmux + ["send-keys", key], check=True)
                time.sleep(.8)  # an answer right behind the question does not count
            yield subprocess.run(tmux + ["capture-pane", "-pe"], check=True, stdout=subprocess.PIPE).stdout.decode().rstrip("\n")
    finally:
        subprocess.run(tmux + ["kill-server"])


def phone(text, columns, lines, theme):
    """The screen in a terminal app on a phone, with the keyboard open."""
    width, top, keys = columns * W + 2 * PAD, 44, 226
    height = top + lines * H + 8 + keys
    line = "#8b949e"
    out = ['<svg xmlns="http://www.w3.org/2000/svg" width="%.0f" height="%.0f" viewBox="-8 -8 %.0f %.0f" font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,'
           'monospace" font-size="14">' % (width + 16, height + 16, width + 16, height + 16),
           '<clipPath id="s"><rect width="%.0f" height="%.0f" rx="44"/></clipPath>' % (width, height),
           '<rect x="-4" y="-4" width="%.0f" height="%.0f" rx="48" fill="#000" stroke="%s" stroke-width="2"/>' % (width + 8, height + 8, line),
           '<g clip-path="url(#s)"><rect width="%.0f" height="%.0f" fill="%s"/>' % (width, height, theme[0]),
           '<rect x="%.0f" y="11" width="104" height="25" rx="12.5" fill="#000"/>' % (width / 2 - 52),
           '<g transform="translate(0 %d)">' % (top - TOP), frame(text, theme), "</g>",
           '<rect y="%.0f" width="%.0f" height="%d" fill="#2a2c33"/>' % (height - keys, width, keys)]
    unit = (width - 12) / 10
    for row, (letters, indent) in enumerate((("qwertyuiop", 0), ("asdfghjkl", .5), ("zxcvbnm", 1.5))):
        y = height - keys + 10 + row * 46
        for i, letter in enumerate(letters):
            x = 6 + (i + indent) * unit
            out.append('<rect x="%.1f" y="%.1f" width="%.1f" height="38" rx="6" fill="#5a5d66"/>' % (x + 2.5, y, unit - 5))
            out.append('<text x="%.1f" y="%.1f" text-anchor="middle" font-family="-apple-system,Helvetica,Arial,sans-serif" font-size="19" fill="#fff">%s</text>' % (
                x + unit / 2, y + 25.5, letter))
    y = height - keys + 10 + 3 * 46
    for x, size in ((6, 2.5), (6 + 2.5 * unit, 5), (6 + 7.5 * unit, 2.5)):
        out.append('<rect x="%.1f" y="%.1f" width="%.1f" height="38" rx="6" fill="%s"/>' % (x + 2.5, y, size * unit - 5, "#5a5d66" if size == 5 else "#43464e"))
    return "\n".join(out + ["</g></svg>", ""])


def write(name, text):
    with open(os.path.join(HERE, name + ".svg"), "w", encoding="utf-8") as f:
        f.write(text)


def main():
    for size, (columns, lines) in STORIES.items():
        for name, theme in (("dark", DARK), ("light", LIGHT)):
            texts = play(columns, lines, theme, [keys for keys, _, _ in STEPS])
            frames = [(text, seconds, caption) for text, (_, seconds, caption) in zip(texts, STEPS)]
            write(size + name, svg(frames, columns, lines, theme))
    for name, (columns, lines, *option) in SHOTS.items():
        write(name, svg([(text, 1, "") for text in play(columns, lines, DARK, [()], option)], columns, lines, DARK))
    write("phone", phone(next(play(*PHONE, DARK, [()])), *PHONE, DARK))


if __name__ == "__main__":
    main()
