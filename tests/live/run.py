#!/usr/bin/env python3
"""See whether whodo still understands the real Claude Code and Codex.

    python3 tests/live/run.py path/to/whodo [ssh-host]

Needs claude, codex, node and tmux. Both programs run in a folder of their own, with a fake model, so this costs
nothing and touches neither settings nor sessions of the user. With an SSH host that is this computer, whodo looks at
them from there as well.
"""
import json, os, pathlib, shutil, subprocess, sys, tempfile, time

HERE = pathlib.Path(__file__).resolve().parent
PORT = 18900 + os.getpid() % 90
TMUX = ["tmux", "-L", "whodo-live", "-f", "/dev/null"]


def run(*args, **more):
    return subprocess.run(args, check=True, text=True, stdout=subprocess.PIPE, **more).stdout


class App:
    """An app with a Codex of its own, like ChatGPT: they talk over its input and output, and nobody else can ask it."""

    def __init__(self, env):
        self.codex = subprocess.Popen(["codex", "app-server"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.calls = 0
        self.call("initialize", clientInfo={"name": "whodo-live", "title": "whodo", "version": "1"})
        self.send(method="initialized")

    def send(self, **message):
        self.codex.stdin.write(json.dumps(message) + "\n")
        self.codex.stdin.flush()

    def call(self, method, **params):
        self.calls += 1
        self.send(id=self.calls, method=method, params=params)
        for line in self.codex.stdout:
            said = json.loads(line)
            if said.get("id") == self.calls and "method" not in said:
                return said["result"]

    def chat(self, folder, text):
        folder.mkdir(exist_ok=True)
        thread = self.call("thread/start", cwd=str(folder))["thread"]["id"]
        self.call("turn/start", threadId=thread, input=[{"type": "text", "text": text}])


class Lab:
    def __init__(self, whodo, ssh):
        self.whodo, self.ssh = str(pathlib.Path(whodo).resolve()), ssh
        self.home = pathlib.Path(tempfile.mkdtemp(prefix="whodo-live-", dir="/tmp")).resolve()
        self.work = self.home / "live"
        self.work.mkdir()
        claude, codex = self.home / ".claude", self.home / ".codex"
        claude.mkdir()
        codex.mkdir()
        key = "sk-ant-none-none-none-none-none-none"
        trusted = {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True}
        about = {"hasCompletedOnboarding": True, "theme": "dark", "projects": {str(self.work): trusted},
                 "customApiKeyResponses": {"approved": [key[-20:]], "rejected": []}}
        for place in (self.home / ".claude.json", claude / ".claude.json"):
            place.write_text(json.dumps(about))
        (codex / "config.toml").write_text(f"""model = "gpt-5"
model_provider = "none"
approval_policy = "on-request"
sandbox_mode = "workspace-write"
check_for_update_on_startup = false
[analytics]
enabled = false
[model_providers.none]
name = "none"
base_url = "http://127.0.0.1:{PORT}/v1"
wire_api = "responses"
[projects."{self.work}"]
trust_level = "trusted"
""")
        kept = ("PATH", "LANG", "LC_ALL", "TMPDIR", "USER", "LOGNAME", "SHELL")
        self.env = {name: os.environ[name] for name in kept if name in os.environ}
        self.env |= {"HOME": str(self.home), "TERM": "xterm-256color", "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{PORT}", "ANTHROPIC_API_KEY": key,
                     "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "DISABLE_AUTOUPDATER": "1", "WHODO_LANG": "en"}
        self.failed = 0

    def open(self, name, *command):
        env = [f"{key}={value}" for key, value in self.env.items()]
        run(*TMUX, "new-session", "-d", "-s", name, "-x", "110", "-y", "40", "-c", str(self.work), "env", "-i", *env, *command)

    def say(self, name, text):
        run(*TMUX, "send-keys", "-t", f"={name}:", "-l", text)
        time.sleep(1)
        self.press(name, "Enter")

    def press(self, name, key):
        run(*TMUX, "send-keys", "-t", f"={name}:", key)

    def screen(self, name):
        return "\n".join(line for line in run(*TMUX, "capture-pane", "-p", "-t", f"={name}:").splitlines() if line.strip())

    def look(self):
        """What whodo finds on this computer; the user's own sessions are not meant."""
        if self.ssh:
            env = " ".join(f"{key}='{value}'" for key, value in self.env.items() if key != "SHELL")
            far = subprocess.Popen(["ssh", "-o", "BatchMode=yes", self.ssh, f"env {env} {self.whodo} --far"], stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, text=True)
            try:
                far.stdin.write("{}\n")
                far.stdin.flush()
                return json.loads(far.stdout.readline()).get("look", {}).get("agents", [])
            finally:
                far.kill()
                far.wait()
        said = subprocess.run([self.whodo, "--json"], env=self.env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        return json.loads(said.stdout)["agents"] if said.returncode == 0 else []

    def expect(self, window, tool, what, *also):
        """The only agent of this program reaches a state within a while."""
        end, seen = time.time() + 30, None
        while time.time() < end:
            seen = [(a["group"], a["doing"].split(" (")[0], a["question"]) for a in self.look() if a["tool"] == tool and a["project"] == "Live"]
            if seen and seen == [what]:
                return print(f"ok    {window}: {what}")
            time.sleep(1)
        self.failed += 1
        print(f"WRONG {window}: expected {what}, found {seen}\n{self.screen(window)}\n")

    def close(self):
        subprocess.run(TMUX + ["kill-server"], stderr=subprocess.DEVNULL)
        # Codex leaves its server running.
        subprocess.run(["pkill", "-f", str(self.home)], stderr=subprocess.DEVNULL)
        time.sleep(1)
        shutil.rmtree(self.home, ignore_errors=True)


def main():
    whodo, ssh = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else None
    lab = Lab(whodo, ssh)
    print(run("claude", "--version").strip(), "|", run("codex", "--version").strip(), "|", run(whodo, "--version").strip(), "| ssh:", ssh)
    command = "touch made-by-the-agent"
    done = ("idle", "Done, your turn", "")
    try:
        lab.open("model", "node", str(HERE / "model.mjs"), str(PORT))
        time.sleep(1)
        lab.open("claude", "claude", "--permission-mode", "default")
        lab.open("codex", "codex")
        time.sleep(12)
        lab.say("claude", "PLEASE SLOW")
        lab.expect("claude", "claude", ("working", "Thinking", ""))
        lab.expect("claude", "claude", done)
        lab.say("claude", "PLEASE RUN")
        lab.expect("claude", "claude", ("needs", "Needs your permission", command))
        lab.press("claude", "Escape")
        lab.expect("claude", "claude", done)
        lab.say("claude", "PLEASE ASK")
        lab.expect("claude", "claude", ("needs", "Asking you a question", "Which color?"))
        lab.press("claude", "Escape")
        lab.expect("claude", "claude", done)

        lab.say("codex", "PLEASE SLOW")
        lab.expect("codex", "codex", ("working", "Thinking", ""))
        lab.expect("codex", "codex", done)
        lab.say("codex", "PLEASE RUN")
        lab.expect("codex", "codex", ("needs", "Needs your permission", command))
        lab.press("codex", "Escape")
        lab.expect("codex", "codex", done)
        run(*TMUX, "kill-session", "-t", "=codex")

        # One that keeps its session to itself: only its log tells.
        lab.open("own", "codex", "--no-daemon")
        time.sleep(8)
        lab.say("own", "PLEASE RUN")
        end = time.time() + 30
        well, found = False, []
        while time.time() < end and not well:
            time.sleep(1)
            found = [(a["group"], a["doing"], a["question"]) for a in lab.look() if a["tool"] == "codex" and a["project"] == "Live"]
            well = ("needs", "Needs your permission", command) in found
        lab.failed += not well
        print("ok   " if well else "WRONG", "codex without a server:", found if well else f"{found}\n{lab.screen('own')}")
        run(*TMUX, "kill-session", "-t", "=own")

        # Two chats in an app.
        app = App(lab.env)
        app.chat(lab.home / "first", "PLEASE RUN")
        app.chat(lab.home / "second", "Hello")
        expected = {("First", "needs", command), ("Second", "idle", "")}
        end = time.time() + 30
        while time.time() < end and found != expected:
            time.sleep(1)
            found = {(a["project"], a["group"], a["question"]) for a in lab.look() if a["project"] in ("First", "Second")}
        app.codex.terminate()
        lab.failed += found != expected
        print("ok   " if found == expected else "WRONG", "codex in an app:", found)
    finally:
        lab.close()
    sys.exit(1 if lab.failed else 0)


if __name__ == "__main__":
    main()
