"""The still pictures of the page: parts of the real screens, bare, exactly as wide as the page, and a narrow version of each.

Lines are found by the words in them, so that small changes of the program do no harm. If a word is missing, the script stops and says so.
"""
import io
import json
import os
import re

import drawing
from drawing import ART, AMBER, COLORS, face, image, lay, part, picture, save, solid
from program import still

PAGE = 838    # as wide as GitHub shows a README
PHONE = 328   # the same on a phone of 360
NARROW = (44, 60)  # a narrow terminal, high enough for everything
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
        """A part of the page: nothing behind it, its words begin where the text of the page begins."""
        svg, height = part(screen, theme, pieces, columns, PAGE, above, below, 0, gap)
        return save(picture(svg, PAGE, height, 2), self.file("%s-%s" % (name, mode)))

    def card(self, name, screen, pieces, columns, gap=0):
        """The same for a phone: closer, and with its own dark ground, so that it can be read on every page."""
        theme = drawing.S.DARK
        svg, height = part(screen, theme, pieces, columns, PHONE, 14, 16, 12, gap, COLORS["dark"]["page"])
        return save(picture(svg, PHONE, height, 3), self.file(name + "-narrow"))

    # Who needs you? What a small window still shows, all dark and with a light: the first line and the windows

    def windows(self, name, mode, keys, words):
        columns = 44 if mode == "narrow" else 86
        screen, theme = self.screen("dark" if mode == "narrow" else mode, (110, 38), keys, then=(columns, 9))
        rows, lines = plain(screen), screen.split("\n")
        first = line(rows, words)
        street = [number for number, row in enumerate(rows) if re.search("[▀▄█]", row)]
        pieces, screen = [(first, 1), (street[0], street[-1] - street[0] + 1)], "\n".join(lines)
        if mode == "narrow":
            return self.card(name, screen, pieces, (2, columns - 2), gap=12)
        return self.bare(name, mode, screen, theme, pieces, (2, columns - 2), above=16, below=40 if keys == () else 14, gap=18)

    def nobody(self, mode):
        return self.windows("nobody", mode, ANSWER, "All dark. Nobody needs you.")

    def needs_you(self, mode):
        return self.windows("needs-you", mode, (), " needs you.")

    # Before you go: the answer, and the ways to leave

    def away(self, mode):
        size, keys = NARROW if mode == "narrow" else (84, 26), (*ANSWER, "w")
        screen, theme = self.screen("dark" if mode == "narrow" else mode, size, keys)
        rows, lines = plain(screen), screen.split("\n")
        first = line(rows, "Not yet:")
        if mode != "narrow":
            lines[first] = cut(lines[first], rows[first].index("BEFORE YOU GO"))  # without the title behind it
        pieces = [(first, line(rows, "This is what whodo sees", first) - first - 1)]
        screen = "\n".join(lines)
        return self.card("away", screen, pieces, (2, 42)) if mode == "narrow" else self.bare("away", mode, screen, theme, pieces, (2, 82))

    # The overview: what is finished, who may be in trouble, what today cost

    def overview(self, mode):
        screen, theme = self.screen("dark" if mode == "narrow" else mode, NARROW if mode == "narrow" else (96, 46), ("o",))
        return screen, theme, plain(screen)

    def finished(self, mode):
        screen, theme, rows = self.overview(mode)
        first = line(rows, "FINISHED")
        last = line(rows, "CPU " if mode == "narrow" else "COST TODAY", first)
        while not rows[last - 1].strip():
            last -= 1
        pieces = [(first, last - first)]
        return self.card("finished", screen, pieces, (2, 42)) if mode == "narrow" else self.bare("finished", mode, screen, theme, pieces, (2, 94))

    def trouble(self, mode):
        screen, theme, rows = self.overview(mode)
        pieces = [until_blank(rows, line(rows, "Same file")), until_blank(rows, line(rows, "MAY BE STUCK"))]
        return self.card("trouble", screen, pieces, (2, 42), 12) if mode == "narrow" else self.bare("trouble", mode, screen, theme, pieces, (2, 94), gap=12)

    def cost(self, mode):
        screen, theme, rows = self.overview(mode)
        if mode == "narrow":  # a narrow overview has no bars: what today cost, and the limits
            return self.card("cost", screen, [until_blank(rows, line(rows, "Today $")), until_blank(rows, line(rows, "LIMITS"))], (2, 42), 14)
        first = line(rows, "COST TODAY")
        return self.bare("cost", mode, screen, theme, [(first, sum(until_blank(rows, line(rows, "LIMITS"))) - first)], (2, 94))

    # The list by load, and the list with the agents of several computers

    def busy(self, mode):
        screen, theme = self.screen("dark" if mode == "narrow" else mode, NARROW if mode == "narrow" else (104, 46), ("s",))
        rows = plain(screen)
        first = line(rows, "● WORKING")
        pieces = [(first, sum(until_blank(rows, line(rows, "OTHER LOAD"))) - first)]
        return self.card("busy", screen, pieces, (2, 42)) if mode == "narrow" else self.bare("busy", mode, screen, theme, pieces, (2, 102))

    def servers(self, mode):
        screen, theme = self.screen("dark" if mode == "narrow" else mode, (44, 66) if mode == "narrow" else (104, 46), (), ("--machines",))
        rows = plain(screen)
        if mode == "narrow":
            alarm = until_blank(rows, line(rows, "not reachable"))
            alarm = (alarm[0], next(i for i in range(1, 5) if re.match(r"  \S \S", rows[alarm[0] + i]) or not rows[alarm[0] + i].strip()))
            return self.card("servers", screen, [alarm, until_blank(rows, line(rows, "here ", line(rows, "OTHER LOAD") + 3))], (2, 42), 14)
        first, here = line(rows, "Agent ▴"), line(rows, "here ", line(rows, "OTHER LOAD") + 2)
        last = next(number for number in range(here, len(rows)) if rows[number].startswith("  Today"))
        pieces = [(first, sum(until_blank(rows, line(rows, "● WORKING"))) - first), (here, last - here + 1)]
        return self.bare("servers", mode, screen, theme, pieces, (1, 102), gap=16)

    # On the phone

    def phones(self, mode):
        S, x = drawing.S, 3 if mode == "narrow" else 2
        look = "dark" if mode == "narrow" else mode
        size, head = (44, 36), 54                          # head: the space above, where the cat sleeps
        outside, bezel, top, bottom = 372, 10, 52, 24      # the phone as drawn, in shown pixels
        inside = outside - 2 * bezel
        k = inside / (size[0] * S.W + 36)
        glass = round(size[1] * S.H * k + top + bottom)
        high = glass + 2 * bezel
        width = PHONE if mode == "narrow" else PAGE
        small = (PHONE - 24) / outside if mode == "narrow" else 1
        edge = ("#8b95a6", "#c3cad6") if look == "light" else ("#56607a", "#232a3a")

        def phone(left, keys):
            screen, theme = self.screen(look, size, keys)
            return (
                '<rect class="soft" x="%g" y="%g" width="%g" height="%g" rx="55" fill="#030406" stroke="url(#edge)" stroke-width="1.5"/>'
                '<rect class="soft" x="%g" y="%g" width="%g" height="%g" rx="46" fill="%s"/><rect class="soft" x="%g" y="%g" width="92" height="26" rx="13" fill="#030406"/>'
                '<g transform="translate(%.2f %.2f) scale(%.5f)">%s</g>' % (
                    left + .75, .75, outside - 1.5, high - 1.5, left + bezel, bezel, inside, glass, theme[0], left + outside / 2 - 46, bezel + 10,
                    left + bezel + (18 - S.PAD) * k, bezel + top - S.TOP * k, k, S.frame(screen, theme)))

        height = round(head + high * small + (24 if mode == "narrow" else 40))
        two = phone(0, ()) + phone(PAGE - outside, ANSWER) if mode != "narrow" else phone(0, ANSWER)
        ground = '<rect class="soft" width="%d" height="%d" rx="20" fill="%s"/>' % (width, height, COLORS["dark"]["page"]) if mode == "narrow" else ""
        svg = S.opened(width, height) + ground + (
            '<defs><linearGradient id="edge" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="%s"/><stop offset="1" stop-color="%s"/>'
            '</linearGradient></defs><g transform="translate(%g %g) scale(%.5f)">%s</g></svg>' % (*edge, 12 if mode == "narrow" else 0, head, small, two))
        whole = solid(picture(svg, width, height, x)).copy()
        cat = solid(drawing.Image.open(os.path.join(ART, "cat-asleep-%s.webp" % mode)).convert("RGBA"))
        with open(os.path.join(ART, "cat-asleep-%s.json" % mode), encoding="utf-8") as f:
            dx, dy = json.load(f)
        middle = PHONE / 2 if mode == "narrow" else PAGE - outside / 2
        lay(whole, cat, middle * x + dx, (head + 1) * x + dy)
        return save(image(whole), self.file("phones-" + mode))

    # The plugins: cut out of the pictures in the repository

    def plugins(self, mode):
        look = "light" if mode == "light" else "dark"
        ink, rim = COLORS[look]["ink"], "#0000001f" if look == "light" else "#ffffff24"
        tern = drawing.Image.open(os.path.join(self.repository, "docs", "tern-%s.png" % look)).convert("RGB")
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

        if mode == "narrow":
            paseo = drawing.Image.open(os.path.join(self.repository, "docs", "paseo-phone.png")).convert("RGB").crop((0, 60, 1170, 2262))
            width, wide = PHONE, PHONE - 28
            first, high = shown(paseo, 14, 48, wide, 14)
            second, more = shown(panel, 14, 48 + high + 62, wide, 12)
            third, last = shown(button, 14, 48 + high + 62 + more + 12, button.width / 2, 8)
            height = round(48 + high + 62 + more + 12 + last + 18)
            inner = '<div style="position:absolute;inset:0;border-radius:16px;background:%s"></div>' % COLORS["dark"]["page"]
            inner += title(14, 14, "in Paseo") + title(14, 48 + high + 28, "in Tern") + first + second + third
        else:
            paseo = drawing.Image.open(os.path.join(self.repository, "docs", "paseo-%s.png" % look)).convert("RGB")
            width, k = PAGE, (PAGE - 30) / ((paseo.width + panel.width) / 2)
            right = PAGE - panel.width / 2 * k - 1
            first, high = shown(paseo, 1, 40, paseo.width / 2 * k - 1, 14)
            second, more = shown(panel, right, 40, panel.width / 2 * k, 11)
            third, _ = shown(button, right, 40 + more + 12, button.width / 2 * k, 8)
            height = round(40 + high + 22)
            inner = title(2, 0, "in Paseo") + title(right + 1, 0, "in Tern") + first + second + third
        html = '<style>%s</style><div style="position:relative;width:%dpx;height:%dpx">%s</div>' % (
            face("Words", "FamiljenGrotesk-SemiBold.woff2"), width, height, inner)
        return save(picture(html, width, height, 3 if mode == "narrow" else 2), self.file("plugins-" + mode))


NAMES = ("nobody", "needs_you", "away", "finished", "busy", "trouble", "cost", "servers", "phones", "plugins")
