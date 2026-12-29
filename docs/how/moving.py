"""The moving picture at the top of the page: the whole real program in use, the question it answers, and the cat on its window.

This is the plan of the recording. Change seconds, keys or words here, and nowhere else.
"""
import json
import os

import drawing
from drawing import ART, AMBER, COLORS, face, image, lay, picture, save, solid
from program import sitting

WIDE = {
    "view": "window",
    "size": (142, 48),          # columns and lines: with these, whodo shows the list, the details and the row of windows
    "seconds": 17.5,
    "keys": [(3.2, "Down"), (3.7, "Down"), (4.2, "Down"), (4.7, "Down"),  # to Offline checkout; its details follow
             (6.8, "o"), (10.2, "o"),                                     # the overview, and back
             (10.5, "s"),                                                 # sorted by load
             (13.2, "Up"), (13.9, "a"), (15.0, "y")],                     # back to the agent that needs you; allow, yes: the light goes out
    "words": [(0, "Who is doing what?"), (6.8, "What is finished?"), (10.5, "What keeps my computer busy?"),
              (13.2, "Who is waiting for me?"), (15.8, "Nobody.")],
    "caps": True,               # show the pressed key beside the words
    "width": 838, "strip": 88, "scale": 2,  # as shown on GitHub; the strip is the space above the window; twice as sharp
    "letters": 27, "left": 1, "under": 23,  # size of the words, their distance from the left and from the window
    "cat": {"x": 752, "tail": 1.6, "down": 1.7, "lower": 13.2, "out": 15.0, "up": 15.9,
            "half": [(16.7, 16.76), (16.96, 17.02)], "shut": [(5.7, 5.83), (15.42, 15.55), (16.76, 16.96)]},
}
NARROW = {
    "view": "phone",
    "size": (44, 37),           # the view of a phone
    "seconds": 11.6,
    "keys": [(2.6, "o"), (5.4, "o"), (6.4, "a"), (8.2, "y")],  # the overview, and back; allow or deny; allow: the light goes out
    "words": [(0, "Who is doing what?"), (2.6, "What is finished?"), (5.4, "Who is waiting for me?"), (8.7, "Nobody.")],
    "caps": False,
    "width": 328, "strip": 78, "scale": 3,
    "letters": 22, "left": 14, "under": 18,
    "cat": {"x": 284, "tail": 1.6, "down": 1.8, "lower": None, "out": 8.2, "up": 9.0,
            "half": [], "shut": [(4.1, 4.23), (8.55, 8.68), (10.1, 10.28)]},
}
STEP = .06    # seconds for each picture while the cat turns its head
PRESSED = .18  # seconds that a key cap is amber
FADE = [(.04, .45), (.08, .75), (.12, .92)]  # how new words appear
ARROWS = {"Up": "↑", "Down": "↓"}


def the_cat(second, plan):
    """What the cat does: (pose, light on it from 0 to 7, eyes)."""
    pose = "you"
    if second < plan["tail"]:
        pose = "tail %d" % (round(4 * TAIL[int(second / .1 + 1e-6) % 16]) + 5)
        pose = "you" if pose == "tail 5" else pose
    for start, name, count, then in ((plan["down"], "you-list", 5, "list"), (plan["lower"], "list-window", 2, "window"),
                                     (plan["up"], "window-you", 5, "you")):
        if start is not None and second >= start - 1e-6:
            step = int((second - start) / STEP + 1e-6)
            pose = "%s %d" % (name, step + 1) if step < count else then
    light = 7 if second < plan["out"] - 1e-6 else max(0, 6 - int((second - plan["out"]) / .05 + 1e-6))
    eyes = "open"
    for name in ("half", "shut"):
        if any(a - 1e-6 <= second < b - 1e-6 for a, b in plan[name]):
            eyes = name
    return pose, light, eyes


TAIL = [0, .383, .707, .924, 1, .924, .707, .383, 0, -.383, -.707, -.924, -1, -.924, -.707, -.383]


class Cat:
    """Its pictures. They are finished: a figure in three dimensions, drawn once."""

    def __init__(self, name):
        self.sheet = solid(drawing.Image.open(os.path.join(ART, "cat-%s.webp" % name)).convert("RGBA"))
        with open(os.path.join(ART, "cat-%s.json" % name), encoding="utf-8") as f:
            self.states = json.load(f)

    def sit(self, below, x, y, state):
        """Sit it on the line y, with its middle at x."""
        left, top, w, h, dx, dy = self.states["%s, light %d, eyes %s" % state]
        lay(below, self.sheet[top:top + h, left:left + w], x + dx, y + dy)


def the_words(second, plan):
    """(words, key cap, whether it is pressed, how visible they are)"""
    since, words = [w for w in plan["words"] if w[0] <= second + 1e-6][-1]
    pressed = [k for k in plan["keys"] if since - 1e-6 <= k[0] <= second + 1e-6] if plan["caps"] else []
    cap = ARROWS.get(pressed[-1][1], pressed[-1][1]) if pressed else ""
    down = bool(cap) and second - pressed[-1][0] < PRESSED - 1e-6
    seen = next((much for until, much in FADE if since and second - since < until - 1e-6), 1.)
    left = plan["seconds"] - second
    return words, cap, down, .12 if left <= .04 + 1e-6 else .4 if left <= .08 + 1e-6 else .75 if left <= .12 + 1e-6 else seen


def written(words, cap, down, plan, color):
    """The words above the window, with the key that was pressed."""
    size = plan["letters"]
    box = round(size * 1.06)
    look = "background:{0};border:1px solid {0};color:#2a1c00".format(AMBER) if down else (
        "background:{cap};border:1px solid {line};box-shadow:inset 0 -1.5px 0 {line};color:{key}".format(**color))
    key = '<span style="position:absolute;left:100%%;top:%dpx;box-sizing:border-box;width:%dpx;height:%dpx;margin-left:%dpx;border-radius:%dpx;' \
          'font:600 %dpx/%dpx Key;letter-spacing:0;text-align:center;%s">%s</span>' % (
              round(size * .53 - box * .5) + down, box, box, round(size * .5), round(size * .27), round(size * .56), box - 3, look, cap) if cap else ""
    return solid(picture(
        '<style>%s%s</style><div style="position:relative;height:%dpx"><div style="position:absolute;left:%dpx;bottom:%dpx;white-space:nowrap;'
        'height:%dpx;font:600 %dpx/%dpx Words;letter-spacing:-.018em;color:%s">%s%s</div></div>' % (
            face("Words", "FamiljenGrotesk-SemiBold.woff2"), face("Key", "JetBrainsMono-SemiBold.woff2"), plan["strip"], plan["left"],
            plan["under"], size, size, size, color["ink"], words, key), min(plan["width"], 620), plan["strip"], plan["scale"]))


def window(screen, plan, theme):
    """The program in its window; on a phone, as it fills the phone."""
    S, (columns, lines), width = drawing.S, plan["size"], plan["width"]
    if plan["view"] == "window":
        svg, w, h = S.window(screen, columns, lines, theme)
        height = round(width * h / w)
        head = svg.index(">")
        svg = svg[:head].replace('width="%d" height="%d"' % (w, h), 'width="%d" height="%d" viewBox="0 0 %d %d"' % (width, height, w, h), 1) + svg[head:]
        return solid(picture(svg, width, height, plan["scale"]))
    k = width / (columns * S.W + 30)
    height = round((lines * S.H + 34) * k)
    svg = S.opened(width, height) + (
        '<rect class="soft" x=".5" y=".5" width="%d" height="%d" rx="20" fill="%s" stroke="#fff" stroke-opacity=".17"/>'
        '<g transform="translate(%.2f %.2f) scale(%.5f)">%s</g></svg>' % (
            width - 1, height - 1, theme[0], (15 - S.PAD) * k, (17 - S.TOP) * k, k, S.frame(screen, theme)))
    return solid(picture(svg, width, height, plan["scale"]))


def moments(screens, plan):
    """All seconds at which something in the picture changes."""
    cat, end = plan["cat"], plan["seconds"]
    at = {0.} | {second for second, _ in screens} | {.1 * i for i in range(round(cat["tail"] * 10) + 1)}
    at |= {start + STEP * i for start in (cat["down"], cat["lower"], cat["up"]) if start for i in range(6)}
    at |= {cat["out"] + .05 * i for i in range(8)} | {second for pair in cat["half"] + cat["shut"] for second in pair}
    at |= {since + later for since, _ in plan["words"][1:] for later in (0, .04, .08, .12)}
    at |= {second + later for second, _ in plan["keys"] for later in (0, PRESSED)} | {end - .12, end - .08, end - .04}
    return sorted({round(second, 2) for second in at if second < end})


def frames(binary, plan, mode, only=None, ground=None):
    """[(second, picture), ...]"""
    S, x = drawing.S, plan["scale"]
    theme = S.DARK if mode == "dark" else S.LIGHT
    screens = sitting(binary, plan["size"], theme, plan["keys"], plan["seconds"] + .6)
    cat = Cat("narrow" if plan["view"] == "phone" else mode)
    out, before = [], None
    for second in only or moments(screens, plan):
        screen = [text for at, text in screens if at <= second + 1e-6][-1]
        state = (screen, the_cat(second, plan["cat"]), the_words(second, plan))
        if state == before:
            continue
        before = state
        program = window(screen, plan, theme)
        whole = drawing.numpy.zeros((plan["strip"] * x + program.shape[0], plan["width"] * x, 4), drawing.numpy.float32)
        if ground:
            lay(whole, solid(picture('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d"><rect class="soft" width="100%%" height="100%%" '
                                     'rx="20" fill="%s"/></svg>' % (plan["width"], whole.shape[0] // x, ground), plan["width"], whole.shape[0] // x, x)), 0, 0)
        lay(whole, program, 0, plan["strip"] * x)
        words, cap, down, seen = state[2]
        lay(whole, written(words, cap, down, plan, COLORS[mode]), 0, (1 - seen) * 5 * x, seen)
        cat.sit(whole, plan["cat"]["x"] * x, plan["strip"] * x + 1, state[1])
        out.append((second, image(whole)))
    return out


def film(binary, plan, mode, file, ground=None):
    """The moving picture."""
    pictures = frames(binary, plan, mode, ground=ground)
    seconds = [second for second, _ in pictures] + [plan["seconds"]]
    return save([p for _, p in pictures], file, [b - a for a, b in zip(seconds, seconds[1:])])


def still(binary, plan, mode, file, ground=None):
    """Its first moment, for everybody who has switched movement off."""
    plan = dict(plan, seconds=1., keys=[], left=14, strip=max(plan["strip"], 96) if plan["view"] == "window" else plan["strip"])
    return save(frames(binary, plan, mode, only=[0.], ground=ground)[0][1], file)
