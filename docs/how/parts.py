"""The still pictures of the page: parts of the real screens, without a window around them, exactly as wide as the page.

Lines are found by the words in them, so that small changes of the program do no harm. If a word is missing, the script stops and says so.
"""
import io
import json
import os
import re

import drawing
from drawing import ART, COLORS, face, filled, image, lay, part, picture, save, solid
from program import over_work, still

PAGE = 838    # as wide as GitHub shows a README
CLOSE = 84    # columns of the parts: as few as still give the view of a computer, so that the letters stay large on a phone
ALLOW = ("a", "y")                                               # what the first one asks for
ANSWER = (*ALLOW, "m", "O", "n", "c", "e", ".", "Enter", "y")    # and then the question of the other one


def plain(screen):
    return re.sub(r"\x1b\[[0-9;:]*m", "", screen).split("\n")


def cut(line, columns):
    """The first columns of a line of a screen, with their colors."""
    out, left = [], columns
    for token in re.split(r"(\x1b\[[0-9;:]*m)", line):
        out.append(token if token.startswith("\x1b") else token[:left])
        left -= 0 if token.startswith("\x1b") else len(out[-1])
    return "".join(out)


def line(rows, words, after=0):
    """The number of the first line that has these words."""
    for number in range(after, len(rows)):
        if words in rows[number]:
            return number
    raise SystemExit("The screen has no line with \"%s\" any more. Change the words in how/parts.py." % words)


def until_blank(rows, first):
    """(first, number of lines) up to the next empty line."""
    last = first
    while last < len(rows) and rows[last].strip():
        last += 1
    return first, last - first


class Parts:
    """Takes the screens it needs, each one once."""

    def __init__(self, binary, repository, out):
        self.binary, self.repository, self.out, self.taken = binary, repository, out, {}

    def screen(self, mode, size, keys=(), options=(), then=None):
        theme = drawing.S.DARK if mode == "dark" else drawing.S.LIGHT
        key = (mode, size, keys, options, then)
        if key not in self.taken:
            self.taken[key] = still(self.binary, size, theme, keys, options, then)
        return self.taken[key], theme

    def file(self, name):
        return os.path.join(self.out, name + ".webp")

    def bare(self, name, mode, screen, theme, pieces, columns, above=12, below=40, gap=0):
        """A part of the page, on the color of the page."""
        svg, height = part(screen, theme, pieces, columns, PAGE, COLORS[mode]["page"], 16, above, below, gap)
        return save(picture(svg, PAGE, height, 2), self.file("%s-%s" % (name, mode)))

    # Who needs you? What a small window still shows, all dark and with a light: the first line and the windows

    def windows(self, name, mode, keys, words):
        screen, theme = self.screen(mode, (110, 38), keys, then=(86, 9))
        rows = plain(screen)
        street = [number for number, row in enumerate(rows) if re.search("[▀▄█]", row)]
        pieces = [(line(rows, words), 1), (street[0], street[-1] - street[0] + 1)]
        return self.bare(name, mode, screen, theme, pieces, (2, 84), above=16, below=40 if keys == () else 14, gap=18)

    def nobody(self, mode):
        return self.windows("nobody", mode, ANSWER, "All dark. Nochka checked: nobody needs you.")

    def needs_you(self, mode):
        return self.windows("needs-you", mode, (), " needs you.")

    # Before you go: the answer, and the ways to leave

    def away(self, mode):
        screen, theme = self.screen(mode, (CLOSE, 26), (*ANSWER, "w"))
        rows, lines = plain(screen), screen.split("\n")
        first = line(rows, "Not yet:")
        lines[first] = cut(lines[first], rows[first].index("BEFORE YOU GO"))  # without the title behind it
        pieces = [(first, line(rows, "This is what whodo sees", first) - first - 1)]
        return self.bare("away", mode, "\n".join(lines), theme, pieces, (2, CLOSE - 2))

    # The overview: what is finished, who may be in trouble, what today cost

    def overview(self, mode):
        screen, theme = self.screen(mode, (CLOSE, 50), ("o",))
        return screen, theme, plain(screen)

    def finished(self, mode):
        screen, theme, rows = self.overview(mode)
        first = line(rows, "LEFT UNFINISHED")
        last = line(rows, "COST TODAY", first)
        while not rows[last - 1].strip():
            last -= 1
        return self.bare("finished", mode, screen, theme, [(first, last - first)], (2, CLOSE - 2))

    def trouble(self, mode):
        screen, theme, rows = self.overview(mode)
        pieces = [until_blank(rows, line(rows, "Same file")), until_blank(rows, line(rows, "MAY BE STUCK"))]
        return self.bare("trouble", mode, screen, theme, pieces, (2, CLOSE - 2), gap=12)

    def cost(self, mode):
        screen, theme, rows = self.overview(mode)
        first = line(rows, "COST TODAY")
        return self.bare("cost", mode, screen, theme, [(first, sum(until_blank(rows, line(rows, "LIMITS"))) - first)], (2, CLOSE - 2))

    # The list by load, and the list with the agents of several computers

    def busy(self, mode):
        size = (100, 50)  # from here on each agent has its small graph, and those are the point
        screen, theme = self.screen(mode, size, ("s",))
        rows = plain(screen)
        first = line(rows, "● WORKING")
        pieces = [(first, sum(until_blank(rows, line(rows, "OTHER LOAD"))) - first)]
        return self.bare("busy", mode, screen, theme, pieces, (2, size[0] - 2))

    # What runs in Docker: all of its page below the title of the containers

    def docker(self, mode):
        screen, theme = self.screen(mode, (CLOSE, 30), ("/", *"docker", "Enter", "End", "Enter"))
        rows = plain(screen)
        first = line(rows, "CONTAINERS")
        last = line(rows, "No known agent", first)
        return self.bare("docker", mode, screen, theme, [(first, sum(until_blank(rows, last)) - first)], (2, CLOSE - 2))

    def servers(self, mode):
        screen, theme = self.screen(mode, (CLOSE, 46), (), ("--machines",))
        rows = plain(screen)
        first = line(rows, "Doing")
        working = until_blank(rows, line(rows, "● WORKING"))
        street = next(number for number in range(sum(working), len(rows)) if re.search("[▀▄█]", rows[number]))
        last = next(number for number in range(street, len(rows)) if rows[number].startswith("  omp today"))
        pieces = [(first, sum(working) - first), (street, last - street + 1)]
        return self.bare("servers", mode, screen, theme, pieces, (1, CLOSE - 2), gap=16)

    # On the phone

    def phones(self, mode):
        S = drawing.S
        size, head = (44, 36), 54                          # head: the space above, where the cat sleeps
        outside, bezel, top, bottom = 372, 10, 52, 24      # the phone as drawn, in shown pixels
        inside = outside - 2 * bezel
        k = inside / (size[0] * S.W + 36)
        glass = round(size[1] * S.H * k + top + bottom)
        high = glass + 2 * bezel
        height = head + high + 40
        edge = ("#8b95a6", "#c3cad6") if mode == "light" else ("#56607a", "#232a3a")

        touch = "\x1b[<0;2;2M"                             # where nothing is: for whoever taps, whodo names no keys

        def phone(left, keys):
            screen, theme = self.screen(mode, size, keys)
            return (
                '<rect class="soft" x="%g" y="%g" width="%g" height="%g" rx="55" fill="#030406" stroke="url(#edge)" stroke-width="1.5"/>'
                '<rect class="soft" x="%g" y="%g" width="%g" height="%g" rx="46" fill="%s"/><rect class="soft" x="%g" y="%g" width="92" height="26" rx="13" fill="#030406"/>'
                '<g transform="translate(%.2f %.2f) scale(%.5f)">%s</g>' % (
                    left + .75, .75, outside - 1.5, high - 1.5, left + bezel, bezel, inside, glass, theme[0], left + outside / 2 - 46, bezel + 10,
                    left + bezel + (18 - S.PAD) * k, bezel + top - S.TOP * k, k, S.frame(screen, theme)))

        svg = S.opened(PAGE, height) + filled(PAGE, height, COLORS[mode]["page"]) + (
            '<defs><linearGradient id="edge" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="%s"/><stop offset="1" stop-color="%s"/>'
            '</linearGradient></defs><g transform="translate(0 %d)">%s%s</g></svg>' % (*edge, head, phone(0, ()), phone(PAGE - outside, (*ANSWER, touch))))
        whole = solid(picture(svg, PAGE, height, 2)).copy()
        cat = solid(drawing.Image.open(os.path.join(ART, "cat-asleep-%s.webp" % mode)).convert("RGBA"))
        with open(os.path.join(ART, "cat-asleep-%s.json" % mode), encoding="utf-8") as f:
            dx, dy = json.load(f)
        lay(whole, cat, (PAGE - outside / 2) * 2 + dx, (head + 1) * 2 + dy)
        return save(image(whole), self.file("phones-" + mode))

    # In tmux: the light in the status line, and whodo above the work

    def tmux(self, mode):
        theme = drawing.S.DARK if mode == "dark" else drawing.S.LIGHT
        size = (122, 36)  # from 120 on the line has room for a name
        return self.bare("tmux", mode, over_work(self.binary, size, theme), theme, [(0, size[1])], (0, size[0]), above=14, below=14)

    # The plugins: cut out of the pictures in the repository

    def plugins(self, mode):
        ink, rim = COLORS[mode]["ink"], "#0000001f" if mode == "light" else "#ffffff24"
        paseo, tern = (drawing.Image.open(os.path.join(self.repository, "docs", "%s-%s.png" % (app, mode))).convert("RGB") for app in ("paseo", "tern"))
        panel, button = tern.crop((183, 115, 775, 905)), tern.crop((176, 908, 366, 958))

        def title(x, y, words):
            return '<div style="position:absolute;left:%gpx;top:%gpx;font:600 21px/26px Words;letter-spacing:-.01em;color:%s">%s</div>' % (x, y, ink, words)

        def shown(piece, x, y, width, round_):
            height = width * piece.height / piece.width
            file = io.BytesIO()
            piece.save(file, "PNG")
            data = drawing.base64.b64encode(file.getvalue()).decode()
            return ('<div style="position:absolute;left:%.2fpx;top:%.2fpx;width:%.2fpx;height:%.2fpx;border-radius:%dpx;overflow:hidden;box-shadow:0 0 0 1px %s">'
                    '<img src="data:image/png;base64,%s" style="width:100%%;height:100%%;display:block"></div>' % (x, y, width, height, round_, rim, data)), height

        k = (PAGE - 30) / ((paseo.width + panel.width) / 2)
        right = PAGE - panel.width / 2 * k - 1
        first, high = shown(paseo, 1, 40, paseo.width / 2 * k - 1, 14)
        second, more = shown(panel, right, 40, panel.width / 2 * k, 11)
        third, _ = shown(button, right, 40 + more + 12, button.width / 2 * k, 8)
        height = round(40 + high + 22)
        html = '<style>%s</style><div style="position:relative;width:%dpx;height:%dpx;background:%s">%s</div>' % (
            face("Words", "FamiljenGrotesk-SemiBold.woff2"), PAGE, height, COLORS[mode]["page"],
            title(2, 0, "in Paseo") + title(right + 1, 0, "in Tern") + first + second + third)
        return save(picture(html, PAGE, height, 2), self.file("plugins-" + mode))


NAMES = ("nobody", "needs_you", "away", "finished", "busy", "docker", "trouble", "cost", "servers", "phones", "tmux", "plugins")
