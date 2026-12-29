"""The real whodo with its made-up agents: start it, press keys, keep what it shows."""
import os
import shlex
import shutil
import subprocess
import tempfile
import time

CLOCK = "17:20:12"  # every recording begins at this time of day, so that all pictures belong together


def zone(clock, ahead=1):
    """A time zone in which it is this time of day when whodo starts, a second from now."""
    hours, minutes, seconds = (int(part) for part in clock.split(":"))
    behind = (int(time.time()) + ahead) % 86400 - (hours * 3600 + minutes * 60 + seconds)
    behind = (behind + 43200) % 86400 - 43200
    far = abs(behind)
    return "XXX%s%d:%02d:%02d" % ("-" if behind < 0 else "+", far // 3600, far // 60 % 60, far % 60)


class Program:
    """`with Program(...) as whodo:` runs whodo --demo in a tmux of its own, with a home folder of its own."""

    def __init__(self, binary, size, theme, options=()):
        self.binary, self.size, self.theme, self.options = os.path.abspath(binary), size, theme, options
        self.tmux = ["tmux", "-L", "whodo-how-%d" % os.getpid(), "-f", "/dev/null"]

    def run(self, *arguments):
        return subprocess.run(self.tmux + list(arguments), check=True, stdout=subprocess.PIPE).stdout.decode()

    def __enter__(self):
        self.home = tempfile.mkdtemp(prefix="whodo-how-")  # the key s saves the order: never in your own settings
        inside = "sleep 1; exec " + shlex.join([
            "env", "-u", "NO_COLOR", "HOME=" + self.home, "XDG_CONFIG_HOME=" + self.home + "/config", "XDG_STATE_HOME=" + self.home + "/state",
            "TERM=xterm-256color", "COLORTERM=truecolor", "WHODO_LANG=en", "TZ=" + zone(CLOCK), self.binary, "--demo", *self.options])
        self.run("new-session", "-d", "-x", str(self.size[0]), "-y", str(self.size[1]), inside)
        self.run("set", "-g", "window-style", "bg=%s,fg=%s" % self.theme[:2])  # whodo asks the terminal for its colors
        time.sleep(3.6)
        return self

    def __exit__(self, *_):
        subprocess.run(self.tmux + ["kill-server"], stderr=subprocess.DEVNULL)
        shutil.rmtree(self.home, ignore_errors=True)

    def press(self, key):
        self.run("send-keys", key)

    def screen(self):
        return self.run("capture-pane", "-pe").rstrip("\n")


def still(binary, size, theme, keys=(), options=(), then=None):
    """The screen after these keys; `then`: the size that the window gets after them."""
    with Program(binary, size, theme, options) as whodo:
        for key in keys:
            whodo.press(key)
            time.sleep(2.6 if key == "s" else 1)  # after s a note covers the last line for 1.5 seconds
        if then:
            whodo.run("resize-window", "-x", str(then[0]), "-y", str(then[1]))
            time.sleep(1)
        return whodo.screen()


def sitting(binary, size, theme, keys, seconds):
    """Every change of the screen while the keys are pressed at their seconds: [(second, screen), ...]."""
    seen, waiting = [], list(keys)
    with Program(binary, size, theme) as whodo:
        start = time.monotonic()
        while (now := time.monotonic() - start) < seconds:
            if waiting and now >= waiting[0][0]:
                whodo.press(waiting.pop(0)[1])
                continue
            screen = whodo.screen()
            if not seen or screen != seen[-1][1]:
                seen.append((time.monotonic() - start, screen))
            time.sleep(.012)
    # whodo answers a key within a few hundredths of a second: put its picture on the very moment of the key.
    exact = []
    for second, screen in seen:
        moment = [at for at, _ in keys if 0 <= second - at < .15]
        exact.append((0. if not exact else moment[0] if moment else round(second, 2), screen))
    return exact
