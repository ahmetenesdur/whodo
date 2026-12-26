#!/usr/bin/env python3
"""whodo with made-up agents: for screenshots, and for trying the screen without Paseo.

    python3 docs/demo.py [--machines]        --machines spreads them over three computers

Nothing here reads your sessions, and messaging or stopping does nothing.
"""
import datetime, math, os, sys, tempfile, time

os.environ["XDG_CONFIG_HOME"] = os.environ["XDG_STATE_HOME"] = tempfile.mkdtemp()
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import whodo

tx = whodo.tx


def ago(seconds):
    return (datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(seconds=seconds)).strftime("%Y-%m-%dT%H:%M:%S.000Z")


def wave(level, swing, speed, n=240):
    """A plausible load curve that ends at `level`."""
    values = [max(0, level + swing * (math.sin(i / speed) + .5 * math.sin(i / speed * 2.7 + 1))) for i in range(n)]
    return [v + (level - values[-1]) * (i / n) ** 6 for i, v in enumerate(values)]


def agent(number, name, project, group, doing, cpu=0.0, mem=0.3, usd=1.0, quiet=20, note="", task="", steps=(), jobs=(),
          question="", stuck=False, failing=False, tools=(), subagents=(), subs_total=0, subs_usd=0.0, model="claude-opus-5-6",
          plan=None, alone=False):
    history = [max(0.0, v) for v in wave(cpu, cpu * .9, 5 + number)] if cpu else [0.0] * 240
    return dict(id="%07x" % (0xa1b2c3 * (number + 3) % 0xfffffff), full="demo-%d" % number, server="", alone=alone, pid=1, plan=plan, name=name, project=project, group=group,
                new=number in (8, 9), doing=doing, stuck=stuck, failing=failing, question=question, ended=ago(quiet), jobs=list(jobs), task=task,
                requests=[dict(id="demo", tool="bash", text=question, complete=True)] if question else [],
                asked="", model=model, thinking="high", found=True, cpu=cpu, history=history, mem=mem, tools=list(tools), shared=[("api.ts", ["Search results page"])] if number == 2 else [],
                services=[], steps=[(ago(s), tool, detail) for s, tool, detail in reversed(steps)], note=note, quiet=quiet,
                context=84000 + 9000 * number, usd=usd, today=usd * .8, subs_usd=subs_usd, subagents=list(subagents),
                subs_total=subs_total)


def other(name, cpu, mem, jobs):
    return dict(id="other " + name, name=name, cpu=cpu, mem=mem, history=wave(cpu, cpu * .7, 6), jobs=jobs)


CHECKOUT = dict(
    task="Make the checkout work offline: keep the cart on the device, send the order once the connection is back, and never "
         "charge twice. Write the tests first.",
    note="The cart now survives a restart and the order is sent once. Two of the 48 tests still fail: both expect the old "
         "error message. I am fixing the message, not the tests.",
    steps=((8, "bash", "pnpm test checkout"), (70, "edit", "src/checkout/queue.ts"), (95, "bash", "git diff --stat"),
           (150, "bash", "pnpm test checkout"), (290, "edit", "src/checkout/queue.ts"), (340, "grep", "sendOrder"),
           (420, "read", "src/checkout/api.ts")),
    jobs=((tx("Tests") + " · node vitest checkout", 9.4, 0.9, 8), ("node pnpm test checkout", 0.3, 0.1, 9)))


def account(name, plan, *used):
    """`used`: (hours of the window, percent, hours until it renews)."""
    return dict(name=name, plan=plan, windows=[dict(key=3600 * key, tier="", used=share, resets=time.time() + 3600 * left + 60) for key, share, left in used])


LIMITS = [dict(name="Claude", accounts=[account("wo*", "Max 20x", (5, 62, 2), (168, 81, 9)), account("ho*", "Pro", (5, 18, 4), (168, 35, 75))]),
          dict(name="Codex", accounts=[account("wo*", "plus", (5, 12, 3), (168, 24, 130))])]


def snapshot(self):
    agents = [
        agent(1, "Release notes for 2.4", "Shop", "needs", tx("Needs your permission"), usd=.84, quiet=95,
              question="git push origin release/2.4", note="The notes are ready. I need your permission to push the branch.",
              steps=((95, "bash", "git push origin release/2.4"), (130, "write", "CHANGELOG.md"))),
        agent(2, "Offline checkout", "Shop", "working", tx("Running tests"), cpu=9.7, mem=1.2, usd=6.42, quiet=8,
              tools=(tx("Tests"), "Node"), plan=(3, 5, "Fix the two tests that still fail"), **CHECKOUT),
        agent(3, "Search results page", "Shop", "working", tx("Editing files"), cpu=.7, usd=3.18, quiet=5,
              note="Results load as you scroll now. Next I keep the scroll position when someone comes back from a product.",
              steps=((5, "edit", "src/search/results.tsx"), (48, "read", "src/search/useResults.ts"), (110, "bash", "pnpm test search"))),
        agent(4, "Onboarding in Spanish", "Atlas", "working", tx("Waiting for its subagents"), cpu=1.6, mem=.6, usd=12.9, quiet=40,
              subagents=("Dates", "Plurals"), subs_total=5, subs_usd=7.7, plan=(3, 6, "Check dates and plurals"),
              note="Three of five parts are translated. Dates and plurals are still being checked by two subagents.",
              steps=((40, "wait", ""), (75, "task", "Dates"), (76, "task", "Plurals"), (300, "edit", "locales/es.json"))),
        agent(5, "Map tiles cache", "Atlas", "working", tx("Reading code and logs"), usd=1.07, quiet=12, model="gpt-6.3-astra", alone=True,
              note="Old tiles are never deleted, so the cache only grows. I am looking for the place that should do it.",
              steps=((12, "grep", "tileCache"), (31, "read", "src/map/cache.ts"), (64, "bash", "git log --oneline src/map"))),
        agent(6, "Crash on rotation", "Atlas", "waiting", tx("Waiting for its background job"), cpu=2.2, mem=.5, usd=4.55, quiet=130,
              note="I can repeat the crash. A build with the fix is running. I'll test it on the tablet next.",
              steps=((130, "bash", "pnpm build:android"), (190, "edit", "src/map/view.ts"))),
        agent(7, "Invoice PDF export", "Ledger", "waiting", tx("Turn ended, no jobs running (%s)") % whodo.lasted(1500), usd=2.31, quiet=1500,
              stuck=True, note="I started the export job and will continue when it reports back."),
        agent(8, "Tax rules for 2027", "Ledger", "idle", tx("Done, not viewed (%s)") % whodo.ago(240), usd=5.6, quiet=240,
              note="All 31 rules are in, each with its source. One needs a decision from you: rounding on split invoices."),
        agent(9, "Dark mode contrast", "Shop", "idle", tx("Done, not viewed (%s)") % whodo.ago(1080), usd=1.92, quiet=1080,
              note="All text now meets the 4.5:1 contrast target. I changed seven colors and left the layout alone."),
        agent(10, "Flaky login test", "Atlas", "idle", tx("Idle (%s)") % whodo.ago(5400), usd=.66, quiet=5400,
              note="It was a race in the test helper. Fixed, and it passed 200 runs in a row."),
    ]
    others = [
        other(tx("macOS file indexing (Spotlight)"), 11.2, .4, [("mds_stores", 8.1, .2, 90000), ("mds", 3.1, .1, 90000)]),
        other("Xcode" + tx(" (app)"), 6.3, 2.1, [("Xcode", 6.3, 2.1, 8000)]),
        other(tx("Kernel and small jobs"), 7.4, 5.2, [("WindowServer", 1.9, .3, 90000)])]
    total = sum(x["cpu"] for x in agents + others)
    hours, now = [2.1, 0, 0, 0, 0, 0, 0, 0, 1.4, 6.8, 9.9, 7.2, 3.1, 8.4, 11.6, 9.3, 5.2, 6.1, 3.3, 1.2, 0, 0, 0, 0], time.localtime().tm_hour
    hourly = [usd if i <= now else 0 for i, usd in enumerate(hours)]
    return dict(time=time.strftime("%H:%M:%S"), cpu=total, history=wave(total, 14, 11), today=sum(hourly), hourly=hourly, limits=LIMITS, omp=True, off="",
                shared=[("src/checkout/api.ts", ["Offline checkout", "Search results page"])],
                mem_free=48, disk_free=212.0, disk_total=994.0, agents=agents, others=others)


def machines(self):
    """The same agents on three computers, by project; a fourth cannot be reached."""
    s = self.collector.snapshot()
    looks = []
    for name, project, cpu, free, disk, today in (("here", "Shop", 34, 48, 212.0, 31.2), ("studio", "Atlas", 58, 61, 1480.0, 24.9),
                                                  ("frankfurt", "Ledger", 9, 37, 61.0, 9.4)):
        looks.append((tx(name), dict(s, cpu=cpu, history=wave(cpu, cpu * .5, 4 + len(name)), mem_free=free, disk_free=disk, today=today,
                                     agents=[a for a in s["agents"] if a["project"] == project], others=s["others"][:2] if name == "here" else [],
                                     shared=s["shared"] if name == "here" else []), ""))
    return whodo.merged(looks + [("old-laptop", None, tx("not reachable, trying again"))])


def main():
    whodo.Collector.snapshot = snapshot
    if "--machines" in sys.argv:
        whodo.Screen.look = machines
    whodo.Screen.carry_out = lambda self, ask: self.say(
        tx({"stop": "Stopped: ", "message": "Message sent: "}.get(ask["kind"]) or ("Allowed: " if ask["allow"] else "Denied: "))
        + ask["agent"]["name"])
    whodo.Screen.visit = lambda self: self.say(tx("Opening in Paseo: ") + "demo")
    whodo.notify = lambda text: None
    whodo.load_state = lambda: dict(sort=0, idle=False, alerts=False, last=time.time() - 2400, lang="")
    whodo.save_state = lambda kept: None
    whodo.RELAUNCH = [sys.executable, os.path.abspath(__file__)] + sys.argv[1:]
    sys.argv[1:] = []
    return whodo.main()


if __name__ == "__main__":
    sys.exit(main())
