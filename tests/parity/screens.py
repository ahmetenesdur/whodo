"""Draw the same agents after the same keys with the Python and the Rust program, and compare every cell.

    python3 tests/parity/screens.py PATH/TO/whodo.py [ROUNDS] [SEED]
"""
import collections, copy, curses, json, os, random, subprocess, sys, types
from unittest import mock

PYTHON, ROUNDS, SEED = os.path.dirname(os.path.abspath(sys.argv[1])), int((sys.argv + ["", "40"])[2] or 40), int((sys.argv + ["", "", "1"])[3] or 1)
HERE = os.path.dirname(os.path.abspath(__file__))
sys.argv = sys.argv[:1]
sys.path[:0] = [PYTHON, PYTHON + "/docs"]
sys.dont_write_bytecode = True
os.environ.pop("NO_COLOR", None)
import whodo, demo

NOW = [1798312772.0]
whodo.time = demo.time = types.SimpleNamespace(**{n: getattr(whodo.time, n) for n in dir(whodo.time) if not n.startswith("__")})
whodo.time.time = whodo.time.monotonic = lambda: NOW[0]
real_datetime = whodo.datetime.datetime


class Fixed(real_datetime):
    @classmethod
    def now(cls, tz=None):
        return cls.fromtimestamp(NOW[0], tz)


whodo.datetime = demo.datetime = types.SimpleNamespace(datetime=Fixed, timezone=whodo.datetime.timezone, timedelta=whodo.datetime.timedelta)
BOLD, UNDERLINE = curses.A_BOLD, curses.A_UNDERLINE


class Win:
    """Cells like the ones of src/canvas.rs."""
    h, w = 40, 120

    def getmaxyx(self):
        return self.h, self.w

    def erase(self):
        self.cells = [[(" ", "0")] * self.w for _ in range(self.h)]

    def move(self, y, x):
        self.at = y

    def clrtoeol(self):
        self.cells[self.at] = [(" ", "0")] * self.w

    def addstr(self, y, x, text, attr):
        if x < 0 or x >= self.w:
            return
        color = attr >> 40 & 0xff
        lit = color >= whodo.LIT
        style = chr(48 + color % whodo.LIT + 8 * bool(attr & BOLD) + 16 * lit + 32 * bool(attr & UNDERLINE))
        row = self.cells[y]
        for c in text:
            width = whodo.cells(c)
            if width == 0:
                back = x - 1
                while back >= 0 and row[back][0] == "":
                    back -= 1
                if back >= 0:
                    row[back] = (row[back][0] + c, row[back][1])
                continue
            if x + width > self.w:
                return
            if row[x][0] == "" and x:
                row[x - 1] = (" ", row[x - 1][1])
            if x + width < self.w and row[x + width][0] == "":
                row[x + width] = (" ", row[x + width][1])
            row[x] = (c, style)
            if width == 2:
                row[x + 1] = ("", style)
            x += width

    def refresh(self):
        pass

    def timeout(self, n):
        pass

    def get_wch(self):
        raise curses.error


for name in "mouseinterval curs_set use_default_colors init_pair mousemask".split():
    setattr(curses, name, lambda *a: 0)
curses.has_colors, curses.COLORS, curses.color_pair = lambda: True, 256, lambda n: n << 40
SENT = []


def plain_sum(values, start=0):
    """Python rounds sums of floats better than anybody else; that must not count as a difference."""
    for v in values:
        start = start + v
    return start


whodo.sum = plain_sum
well = [True]
whodo.act = lambda command: SENT.append(command) or well[0]
whodo.notify = lambda text: None
whodo.save_state = lambda kept: None
whodo.Screen.visit = lambda self: None
whodo.Screen.name_tab = lambda self: None


class Now:
    """A thread that is done at once, except for the one that looks again and again."""

    def __init__(self, target, args=(), daemon=True):
        self.go = lambda: target(*args)

    def start(self):
        if self.go.__closure__ and "refresh" not in repr(self.go.__closure__[1].cell_contents):
            self.go()


whodo.threading = types.SimpleNamespace(Thread=Now, Event=whodo.threading.Event, Lock=whodo.threading.Lock)
KEYS = dict(UP=curses.KEY_UP, DOWN=curses.KEY_DOWN, LEFT=curses.KEY_LEFT, PPAGE=curses.KEY_PPAGE, NPAGE=curses.KEY_NPAGE, HOME=curses.KEY_HOME, END=curses.KEY_END)
PRESSED = list("mxaisn?ovjkgG /yeh") + ["\n", "\x1b", "\x7f", "UP", "DOWN", "LEFT", "PPAGE", "NPAGE", "HOME", "END", "ç", "店", "e", "t", "r"] + ["DOWN"] * 6 + ["\n"] * 3
NAMES = ["Fix the checkout page, part 12", "店舗の在庫を直す", "İşaretleri düzelt 🎉", "e\u0301clair ⚠️ test", "A", "Fix " * 12, "Kargo, adım 3", "🖥️ Mac app"]
TEXTS = ["", "Done.", "All 31 rules are in, each with its source. One needs a decision from you: rounding on split invoices. " * 3,
         "店舗の在庫を直しました。" * 12, "a" * 300, "x y  z", "Tamamlandı: çığ, şöyle böyle"]
COMMANDS = ["git push origin release/2.4", "echo 'a  b'\n  rm -rf ./x\t# y", "a\u202eb\u200bc\x1b[2J", "\n".join("echo %d" % i for i in range(70)), "店" * 90, "", "y" * 500]


def agents(r):
    """The demo's agents, disturbed."""
    s = demo.snapshot(None)
    s["agents"] = r.sample(s["agents"], r.choice((0, 1, 4, 10, 10, 10)))
    for i in range(r.choice((0, 0, 0, 25))):
        a = copy.deepcopy(demo.snapshot(None)["agents"][i % 10])
        s["agents"].append(dict(a, id="more%03d" % i, full="more-%d" % i, name="%s %d" % (a["name"], i)))
    for a in s["agents"]:
        a.setdefault("priced", True)
        if r.random() < .5:
            continue
        a.update(name=r.choice(NAMES + [a["name"]]), note=r.choice(TEXTS), task=r.choice(TEXTS), asked=r.choice(TEXTS), cpu=r.choice((0, .4, .5, 3, 8, 19.6, 55.2)),
                 mem=r.choice((0, .05, 12.25, 140)), usd=r.choice((None, 0, .005, 9.995, 99.999, 1234.5, 1e6)), priced=r.random() < .8, failing=r.random() < .2,
                 quiet=r.choice((0, 59, 60, 3599, 7200, 200000)), context=r.choice((0, 999, 180500)), thinking=r.choice(("high", "?")), found=r.random() < .8,
                 plan=r.choice((None, [0, 0, ""], [2, 5, "Write the tests"], [5, 5, ""])), alone=r.random() < .2)
        a["today"] = None if a["usd"] is None else a["usd"] / 2
        if r.random() < .3:
            asks = [dict(id="q%d" % i, tool=r.choice(("bash", "Edit")), text=r.choice(COMMANDS), complete=r.random() < .7) for i in range(r.choice((1, 1, 3)))]
            a.update(group="needs", doing=whodo.tx("Needs your permission"), requests=[] if a["alone"] else asks, question=" ".join(asks[0]["text"].split()))
        if r.random() < .2:
            a["ended"] = r.choice((None, demo.ago(30), demo.ago(3000)))
        if r.random() < .3:
            a["history"] = a["history"][:r.choice((1, 2, 7, 11))]
        if r.random() < .2:
            a.update(subagents=["Dates", "Plurals"][:r.choice((0, 1, 2))], subs_total=r.choice((0, 7)), services=["dev server"], shared=[["a.ts", ["B", "C"]], ["b.ts", ["B"]]])
    s["others"] = s["others"][:r.choice((0, 1, 3))]
    s.update(mem_free=r.choice((None, 3, 14, 15, 29, 30, 60)), disk_free=r.choice((3.0, 212.0)), omp=r.random() < .9, off=r.choice(("", "", "", "closed")))
    if r.random() < .3:
        s["limits"] = r.choice(([], [dict(name="Claude", accounts=[demo.account("me*", "Max", (5, 95, 1), (168, 100, 30))]), dict(name="Zed", accounts=[dict(
            name="", plan="", windows=[dict(key=604800, tier="opus", used=91.5, resets=0)])])]))
    if r.random() < .2:
        s.update(today=None, hourly=[])
    if r.random() < .1:
        s["shared"] = s["shared"] * 3
    return json.loads(json.dumps(s))


def look(r):
    """(what the Python program gets, what the Rust program gets)"""
    if r.random() < .6:
        s = agents(r)
        return s, dict(now=s, machines=[])
    looks = []
    for name in r.sample([whodo.tx("here"), "studio", "frankfurt-with-a-long-name", "店舗", "eu.west"] + ["m%d" % i for i in range(9)], r.choice((1, 2, 3, 12))):
        kind = r.random()
        s = agents(r) if kind < .8 else None
        looks.append((name, s, "" if kind < .7 else whodo.tx("not reachable, trying again") if kind < .9 else whodo.tx("connecting…")))
    v = json.loads(json.dumps(whodo.merged(looks)))
    now = dict(v, cpu=0, omp=True, off="", shared=[], mem_free=None, disk_free=0, disk_total=0)
    return v, dict(now={k: x for k, x in now.items() if k != "machines"}, machines=v["machines"])


def main():
    rust = subprocess.Popen([HERE + "/../../target/debug/examples/replay"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=dict(os.environ, WHODO_LANG=whodo.LANG))

    def ask(**step):
        rust.stdin.write(json.dumps(step).encode() + b"\n")
        rust.stdin.flush()
        return json.loads(rust.stdout.readline())

    r, win, count, wrong = random.Random(SEED), Win(), 0, collections.Counter()
    for turn in range(ROUNDS):
        NOW[0] += 1000
        win.h, win.w = r.choice((10, 12, 13, 14, 16, 20, 24, 30, 40, 60)), r.choice((30, 32, 33, 46, 48, 60, 75, 76, 84, 90, 100, 104, 112, 120, 139, 140, 156, 200, 250))
        kept = dict(sort=r.randrange(3), idle=r.random() < .3, alerts=False, last=r.choice((0.0, NOW[0] - 60, NOW[0] - 2400)), lang="")
        whodo.load_state = lambda: dict(kept)
        screen = whodo.Screen(win, types.SimpleNamespace(costed=2), False, ())
        steps, trail = [dict(new=kept, time=NOW[0], size=[win.h, win.w])], []
        screen.version = 0
        screen.machines = collections.defaultdict(lambda: types.SimpleNamespace(act=whodo.act, retry=whodo.threading.Event()))
        for i in range(60):
            NOW[0] += r.choice((0, .1, .6, 2, 30))
            step = dict(steps.pop() if steps else {}, time=NOW[0])
            kind = r.random()
            if i == 1 or i > 1 and kind < .1:
                if r.random() < .15:
                    why = r.choice(("closed", "missing", "broken"))
                    step["look"] = why
                    screen.error, screen.closed = True, why == "closed"
                    screen.problem = whodo.tx("Neither Paseo nor omp was found. Install one of them, then press r to try again." if why == "missing"
                                              else "Paseo is not responding. Retrying automatically.")
                else:
                    screen.data, step["look"] = look(r)
                    screen.error, screen.at = False, NOW[0]
            elif i > 1 and kind < .15:
                win.h, win.w = r.choice((12, 14, 24, 33, 50)), r.choice((32, 50, 80, 110, 145, 180))
                step["size"] = [win.h, win.w]
            elif i > 0 and win.w >= 32 and win.h >= (12 if win.w < 76 else 10):  # the Rust program takes no keys while it shows nothing
                key = r.choice(PRESSED)
                step["key"], step["well"] = key, r.random() < .7
                well[0] = step["well"]
                if key == "l" or key in "pP":
                    continue
                goes = screen.press(KEYS.get(key, key))
                if not goes:
                    trail.append(step)
                    ask(**step)
                    break
            trail.append(step)
            win.erase()
            screen.draw()
            mine, theirs = win.cells, ask(**step)
            rows = ["".join(c for c, _ in row) for row in mine]
            # A blank looks the same in every color, unless it is on the selected row.
            styles = ["".join(s if c.strip() or not c or ord(s) - 48 & 16 else "0" for c, s in row) for row in mine]
            told = ["".join(s if c.strip() or ord(s) - 48 & 16 else "0" for c, s in zip(cells_of(row, win.w), style)) for row, style in zip(theirs["rows"], theirs["styles"])]
            count += 1
            if rows != theirs["rows"] or styles != told or SENT != theirs["sent"]:
                y = next((y for y in range(win.h) if rows[y] != theirs["rows"][y]), None)
                kind = "text" if y is not None else "style" if styles != told else "sent"
                if y is None:
                    y = next((y for y in range(win.h) if styles[y] != told[y]), 0)
                wrong[kind] += 1
                if sum(wrong.values()) <= 6:
                    print("%s differs, round %d step %d, line %d of %dx%d after %r" % (kind, turn, i, y, win.h, win.w, [t.get("key") or ("look" if "look" in t else "size") for t in trail[-6:]]))
                    print("  python %r\n  rust   %r" % ((rows[y], theirs["rows"][y]) if kind == "text" else (styles[y], told[y]) if kind == "style" else (SENT, theirs["sent"])))
                    if "FULL" in os.environ:
                        print("\n".join("%-*s| %s" % (win.w, a, b) for a, b in zip(rows, theirs["rows"])))
                del SENT[:]
                break
            del SENT[:]
    print("%d screens compared (%s), %s" % (count, whodo.LANG, "all the same" if not wrong else "DIFFERENT: %s" % dict(wrong)))
    return bool(wrong)


def cells_of(text, width):
    """One entry per cell: a double-width letter takes two."""
    out = []
    for c in text:
        n = whodo.cells(c)
        if n:
            out += [c] + [c] * (n - 1)
    return out


if __name__ == "__main__":
    sys.exit(main())
