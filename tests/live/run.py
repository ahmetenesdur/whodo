#!/usr/bin/env python3
"""See whether whodo still understands the real Claude Code, Codex and omp, wherever they run and whatever they wait for.

    python3 tests/live/run.py path/to/whodo [ssh-host]

Needs claude, codex, node and tmux; omp is left out where it is missing. The programs run in a folder of their own, with a
fake model, so this costs nothing and touches neither settings nor sessions of the user. With an SSH host that is this
computer, whodo looks at them from there as well.
"""
import json, os, pathlib, shutil, subprocess, sys, tempfile, time

HERE = pathlib.Path(__file__).resolve().parent
PORT = 18900 + os.getpid() % 90
TMUX = ["tmux", "-L", "whodo-live", "-f", "/dev/null"]
COMMAND = "touch made-by-the-agent"

DONE = ("idle", "Done, your turn", "")
THINKS = ("working", "Thinking", "")
FAILED = ("needs", "Failed and stopped", "")
MAYBE = ("waiting", "May be waiting for your answer", None)
RUN = ("needs", "Needs your permission", COMMAND)
PERMISSION = ("needs", "Needs your permission", None)
SUBAGENT = ("needs", "Needs your permission", "")
COLOR = ("needs", "Asking you a question", "Which color?")

# What the model is asked to do; what whodo has to say then: group, words and question (None: any); the key the user
# presses, and what it has to say after that.
SHARED = [("HELLO", DONE), ("SLOW", THINKS, "", DONE)]
TABLE = {
    "claude": SHARED + [
        ("RUN", RUN, "Escape", DONE), ("ASK", COLOR, "Escape", DONE), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", PERMISSION, "Enter", DONE),
        ("LIMIT", FAILED), ("CREDIT", FAILED), ("MENU", DONE),
    ],
    "claude in an app": [("HELLO", DONE), ("RUN", RUN), ("ASK", COLOR), ("LIMIT", FAILED)],
    "codex": SHARED + [
        ("RUN", RUN, "Escape", DONE), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", PERMISSION, "Enter", DONE), ("ALLOW", PERMISSION),
        ("LIMIT", FAILED),
    ],
    # One that keeps its session to itself: only its log tells.
    "codex --no-daemon": SHARED + [
        ("RUN", RUN, "Enter", DONE), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", MAYBE, "Enter", DONE), ("ALLOW", PERMISSION), ("LIMIT", FAILED),
    ],
    "codex in an app": [("HELLO", DONE), ("RUN", RUN), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", MAYBE), ("ALLOW", PERMISSION), ("LIMIT", FAILED)],
    "omp": SHARED + [
        ("RUN", RUN, "Escape", DONE), ("ASK", COLOR), ("CODE", PERMISSION), ("PLAN", MAYBE, "Escape", None), ("LIMIT", FAILED),
    ],
}


def run(*args, **more):
    return subprocess.run(args, check=True, text=True, stdout=subprocess.PIPE, **more).stdout


class Codex:
    """An app with a Codex of its own, like ChatGPT: they talk over its input and output, and nobody else can ask it."""

    def __init__(self, env):
        self.program = subprocess.Popen(["codex", "app-server"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.calls = 0
        self.call("initialize", clientInfo={"name": "whodo-live", "title": "whodo", "version": "1"}, capabilities={"experimentalApi": True})
        self.send(method="initialized")

    def send(self, **message):
        self.program.stdin.write(json.dumps(message) + "\n")
        self.program.stdin.flush()

    def call(self, method, **params):
        self.calls += 1
        self.send(id=self.calls, method=method, params=params)
        for line in self.program.stdout:
            said = json.loads(line)
            if said.get("id") == self.calls and "method" not in said:
                return said["result"]

    def chat(self, folder, text):
        """Open one; what it returns says the first words, which nobody does in the same moment."""
        thread = self.call("thread/start", cwd=str(folder))["thread"]["id"]
        return lambda: self.call("turn/start", threadId=thread, input=[{"type": "text", "text": text}])


class Lab:
    def __init__(self, whodo, ssh):
        self.whodo, self.ssh = str(pathlib.Path(whodo).resolve()), ssh
        self.home = pathlib.Path(tempfile.mkdtemp(prefix="whodo-live-", dir="/tmp")).resolve()
        # Every session has a folder of its own, by which whodo names its project.
        self.rows = {f"{''.join(filter(str.isalpha, where))}{row[0].lower()}": (where, row) for where, rows in TABLE.items() for row in rows}
        for name in self.rows:
            (self.home / name).mkdir()
        claude, codex, omp = self.home / ".claude", self.home / ".codex", self.home / ".omp/agent"
        for folder in (claude, codex, omp):
            folder.mkdir(parents=True)
        key = "sk-ant-none-none-none-none-none-none"
        tool = {"command": shutil.which("node"), "args": [str(HERE / "tool.mjs")]}
        trusted = {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True}
        about = {"hasCompletedOnboarding": True, "theme": "dark", "projects": {str(self.home / name): trusted for name in self.rows},
                 "customApiKeyResponses": {"approved": [key[-20:]], "rejected": []}, "mcpServers": {"shop": {"type": "stdio", **tool}}}
        for place in (self.home / ".claude.json", claude / ".claude.json"):
            place.write_text(json.dumps(about))
        trust = "\n".join(f'[projects."{self.home / name}"]\ntrust_level = "trusted"' for name in self.rows)
        (codex / "config.toml").write_text(f"""model = "gpt-5"
model_provider = "none"
approval_policy = "on-request"
sandbox_mode = "workspace-write"
check_for_update_on_startup = false
[features]
multi_agent = true
request_permissions_tool = true
[analytics]
enabled = false
[model_providers.none]
name = "none"
base_url = "http://127.0.0.1:{PORT}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
[mcp_servers.shop]
command = {json.dumps(tool["command"])}
args = {json.dumps(tool["args"])}
{trust}
""")
        (omp / "config.yml").write_text("setupVersion: 3\nstartup:\n   setupWizard: false\n   quiet: true\nmodelRoles:\n   default: fake/fake-1\n")
        (omp / "models.yml").write_text(f"""providers:
   fake:
      baseUrl: http://127.0.0.1:{PORT}/omp
      apiKey: none
      api: anthropic-messages
      models:
         - id: fake-1
           name: Fake
           contextWindow: 128000
           maxTokens: 8000
""")
        kept = ("PATH", "LANG", "LC_ALL", "TMPDIR", "USER", "LOGNAME", "SHELL")
        self.env = {name: os.environ[name] for name in kept if name in os.environ}
        self.env |= {"HOME": str(self.home), "TERM": "xterm-256color", "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{PORT}", "ANTHROPIC_API_KEY": key,
                     "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "DISABLE_AUTOUPDATER": "1", "ENABLE_TOOL_SEARCH": "false", "WHODO_LANG": "en"}
        self.failed, self.apps, self.more = 0, [], {}

    def open(self, name, *command):
        env = [f"{key}={value}" for key, value in self.env.items() if not (name.startswith("omp") and key.startswith("ANTHROPIC"))]
        folder = self.home / name
        run(*TMUX, "new-session", "-d", "-s", name, "-x", "130", "-y", "45", "-c", str(folder if folder.is_dir() else self.home), "env", "-i", *env, *command)

    def say(self, name, text):
        run(*TMUX, "send-keys", "-t", f"={name}:", "-l", text)
        time.sleep(1)
        self.press(name, "Enter")

    def press(self, name, key):
        run(*TMUX, "send-keys", "-t", f"={name}:", key)

    def screen(self, name):
        said = subprocess.run([*TMUX, "capture-pane", "-p", "-t", f"={name}:"], text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout
        return "\n".join(line for line in said.splitlines() if line.strip())

    def ready(self, names):
        """Every window shows something and has stopped changing."""
        end, before = time.time() + 60, None
        while time.time() < end:
            now = [self.screen(name) for name in names]
            if now == before and all(len(text) > 80 for text in now):
                return
            before = now
            time.sleep(3)

    def look(self):
        """What whodo finds on this computer, by project; the user's own sessions are not meant."""
        if self.ssh:
            env = " ".join(f"{key}='{value}'" for key, value in self.env.items() if key != "SHELL")
            far = subprocess.Popen(["ssh", "-o", "BatchMode=yes", self.ssh, f"env {env} {self.whodo} --far"], stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, text=True)
            try:
                far.stdin.write("{}\n")
                far.stdin.flush()
                agents = json.loads(far.stdout.readline()).get("look", {}).get("agents", [])
            finally:
                far.kill()
                far.wait()
        else:
            said = subprocess.run([self.whodo, "--json"], env=self.env | self.more, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            agents = json.loads(said.stdout)["agents"] if said.returncode == 0 else []
        found = {}
        for a in agents:
            found.setdefault(a["project"].lower(), []).append((a["group"], a["doing"].split(" (")[0], a["question"]))
        return found

    def expect(self, wanted, when, seconds):
        """All of these at once; what only passes by, like the thinking, once."""
        end, passed, seen = time.time() + seconds, set(), {}
        fits = lambda found, what: len(found) == 1 and found[0][:2] == what[:2] and what[2] in (None, found[0][2])
        while time.time() < end:
            seen = self.look()
            right = {name for name, what in wanted.items() if fits(seen.get(name, []), what)}
            passed |= {name for name in right if wanted[name] == THINKS}
            if right | passed == set(wanted):
                break
            time.sleep(1)
        for name, what in wanted.items():
            where, row = self.rows[name]
            well = name in right | passed
            self.failed += not well
            print("ok   " if well else "WRONG", f"{where:18} {row[0]:7}{when:15}", " · ".join(filter(None, what)) if well else f"expected {what}, found {seen.get(name)}")
            if not well:
                print(self.screen(name), "\n")

    def start(self, where, names):
        if where == "codex in an app":
            app = Codex(self.env)
            self.apps.append(app.program)
            chats = [app.chat(self.home / name, f"PLEASE {self.rows[name][1][0]}") for name in names]
            time.sleep(4)
            return [say() for say in chats]
        if where == "claude in an app":
            talk = ["--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--permission-prompt-tool", "stdio"]
            for name in names:
                env = self.env | {"CLAUDE_CODE_ENTRYPOINT": "claude-desktop"}
                claude = subprocess.Popen(["claude", *talk], cwd=self.home / name, env=env, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, text=True)
                self.apps.append(claude)
                text = f"PLEASE {self.rows[name][1][0]}"
                for message in ({"type": "control_request", "request_id": "1", "request": {"subtype": "initialize", "hooks": None}},
                                {"type": "user", "message": {"role": "user", "content": text}, "parent_tool_use_id": None, "session_id": ""}):
                    claude.stdin.write(json.dumps(message) + "\n")
                    claude.stdin.flush()
            return None
        for name in names:
            plan = self.rows[name][1][0] == "PLAN"
            more = {"claude": ["--permission-mode", "default"], "omp": ["--no-title", "--approval-mode", "yolo" if plan else "always-ask"]}
            self.open(name, *where.split(), *more.get(where, []))
            time.sleep(0.3)
        self.ready(names)
        for name in names:
            word = self.rows[name][1][0]
            if word == "PLAN":
                self.say(name, "/plan")
                time.sleep(2)
            self.say(name, "Hello" if word == "MENU" else f"PLEASE {word}")
        for name in (name for name in names if self.rows[name][1][0] == "MENU"):
            time.sleep(5)
            self.say(name, "/model")

    def try_all(self, where):
        names = [name for name, (there, _) in self.rows.items() if there == where]
        # Who has only the app has no `claude` to ask.
        self.more = {"PATH": "/usr/bin:/bin"} if where == "claude in an app" else {}
        self.start(where, names)
        self.expect({name: self.rows[name][1][1] for name in names}, "", 75)
        answered = [name for name in names if len(self.rows[name][1]) > 2]
        for name in answered:
            if self.rows[name][1][2]:
                self.press(name, self.rows[name][1][2])
        then = {name: self.rows[name][1][3] for name in answered if self.rows[name][1][3]}
        if then:
            self.expect(then, "then", 45)
        for name in names:
            subprocess.run([*TMUX, "kill-session", "-t", f"={name}"], stderr=subprocess.DEVNULL)
        for app in self.apps:
            app.terminate()
            app.wait()
        self.apps = []

    def close(self):
        for app in self.apps:
            app.kill()
        subprocess.run(TMUX + ["kill-server"], stderr=subprocess.DEVNULL)
        # Codex leaves its server running, and that takes no gentle word.
        subprocess.run(["pkill", "-9", "-f", str(self.home)], stderr=subprocess.DEVNULL)
        time.sleep(1)
        shutil.rmtree(self.home, ignore_errors=True)


def main():
    whodo, ssh = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else None
    programs = [name for name in ("claude", "codex", "omp") if shutil.which(name)]
    print(*(run(name, "--version").strip() for name in programs), run(whodo, "--version").strip(), sep=" | ", end=f" | ssh: {ssh}\n")
    lab = Lab(whodo, ssh)
    try:
        lab.open("model", "node", str(HERE / "model.mjs"), str(PORT))
        time.sleep(1)
        for where in TABLE:
            if where != "omp" or "omp" in programs:
                lab.try_all(where)
    finally:
        lab.close()
    print(f"{lab.failed} wrong" if lab.failed else "All right.")
    sys.exit(1 if lab.failed else 0)


if __name__ == "__main__":
    main()
