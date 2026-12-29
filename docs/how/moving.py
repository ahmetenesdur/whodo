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
    "size": (110, 38),          # columns and lines: with these, whodo shows every agent and the row of windows, in letters that can be read
    "seconds": 20.4,
    "keys": [(2.6, "a"), (4.2, "y"),                       # what it asks for; allow, yes: the light goes out
             (6.6, "m"), (9.0, "Enter"), (10.4, "y"),      # the question of another one is answered
             (12.4, "w"), (16.1, "Escape"), (17.3, "w")],  # before leaving; the user does what the page says, and looks again
    "types": (7.4, "Once."),
    "words": [(0, "Who is waiting for me?"), (5.2, "One has a question."), (10.4, "Nobody is waiting."), (12.4, "Can I go?"),
              (16.1, "$ caffeinate -i"), (17.3, "Now I can.")],
    "caps": True,               # show the pressed key beside the words
    "width": 838, "strip": 88, "scale": 2,  # as shown on GitHub; the strip is the space above the window; twice as sharp
    "letters": 27, "left": 1, "under": 23,  # size of the words, their distance from the left and from the window
    "cat": {"x": 752, "tail": 1.6, "down": 1.7, "lower": 2.6, "out": 4.2, "up": 5.1,
            "half": [(19.0, 19.06)], "shut": [(7.6, 7.73), (13.7, 13.83), (19.06, 20.4)]},  # at the end it dozes off
}
NARROW = {
    "view": "phone",
    "size": (44, 37),           # the view of a phone
    "seconds": 18.8,
    "keys": [(2.2, "a"), (3.9, "y"), (6.1, "m"), (8.4, "Enter"), (9.7, "y"), (11.5, "w"), (15.0, "Escape"), (16.1, "w")],  # the same
    "types": (6.8, "Once."),
    "words": [(0, "Who is waiting for me?"), (4.9, "One has a question."), (9.7, "Nobody is waiting."), (11.5, "Can I go?"),
              (15.0, "$ caffeinate -i"), (16.1, "Now I can.")],
    "caps": False,
    "width": 328, "strip": 78, "scale": 3,
    "letters": 22, "left": 14, "under": 18,
    "cat": {"x": 284, "tail": 1.6, "down": 1.8, "lower": None, "out": 3.9, "up": 4.8,
            "half": [], "shut": [(6.9, 7.03), (12.8, 12.93), (17.5, 18.8)]},
}
STEP = .06    # seconds for each picture while the cat turns its head
PRESSED = .18  # seconds that a key cap is amber
FADE = [(.04, .45), (.08, .75), (.12, .92)]  # how new words appear
SILENT = ("Escape", "Enter")  # keys without a cap; what is typed has none either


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
    pressed = [k for k in plan["keys"] if since - 1e-6 <= k[0] <= second + 1e-6 and k[1] not in SILENT] if plan["caps"] else []
    cap = pressed[-1][1] if pressed else ""
    down = bool(cap) and second - pressed[-1][0] < PRESSED - 1e-6
    seen = next((much for until, much in FADE if since and second - since < until - 1e-6), 1.)
    left = plan["seconds"] - second
    return words, cap, down, .12 if left <= .04 + 1e-6 else .4 if left <= .08 + 1e-6 else .75 if left <= .12 + 1e-6 else seen


def written(words, cap, down, plan, color):
    """The words above the window, with the key that was pressed. A command looks like one."""
    size = plan["letters"]
    if words.startswith("$ "):
        words = '<span style="font:600 %dpx/%dpx Key;letter-spacing:0"><span style="opacity:.5">$</span> %s</span>' % (round(size * .86), size, words[2:])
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
    start, typed = plan["types"]
    keys = sorted(plan["keys"] + [(round(start + .18 * i, 2), letter) for i, letter in enumerate(typed)])
    screens = sitting(binary, plan["size"], theme, keys, plan["seconds"] + .6)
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
    plan = dict(plan, seconds=1., keys=[], types=(0, ""), left=14, strip=max(plan["strip"], 96) if plan["view"] == "window" else plan["strip"])
    return save(frames(binary, plan, mode, only=[0.], ground=ground)[0][1], file)
