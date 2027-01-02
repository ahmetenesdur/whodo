#!/usr/bin/env python3
"""See whether whodo still understands the real Claude Code, Codex, OpenCode, omp and Paseo, wherever they run and whatever they
wait for.

    python3 tests/live/run.py path/to/whodo [ssh-host] [--docker]

Needs claude, codex, node and tmux; OpenCode, omp and Paseo are left out where they are missing. The programs run in a folder of
their own, with a fake model, so this costs nothing and touches neither settings nor sessions of the user; OpenCode and Paseo
have servers of their own there. With an SSH host that is this computer, whodo looks at them from there as well. With `--docker`
each program also starts a container in the Docker of this computer, which has to run; these are gone at the end.
"""
import json, os, pathlib, shutil, sqlite3, subprocess, sys, tempfile, time

HERE = pathlib.Path(__file__).resolve().parent
PORT = 18900 + os.getpid() % 90
TMUX = ["tmux", "-L", "whodo-live", "-f", "/dev/null"]
COMMAND = "touch made-by-the-agent"

DONE = ("idle", "Done, your turn", "")
THINKS = ("working", "Thinking", "")
# Before its first answer omp keeps no log.
BUSY = ("working", "Working, details unavailable", "")
FAILED = ("needs", "Failed and stopped", "")
MAYBE = ("waiting", "May be waiting for your answer", None)
RUN = ("needs", "Needs your permission", COMMAND)
PERMISSION = ("needs", "Needs your permission", None)
SUBAGENT = ("needs", "Needs your permission", "")
COLOR = ("needs", "Asking you a question", "Which color?")
SEEN = ("idle", "Done, not viewed", "")
# It ended with a question; a worker's is for the agent that started it.
ENDED, ENDED_SEEN = (*DONE[:2], "Shall I push it?"), (*SEEN[:2], "Shall I push it?")
# It has made a to-do list of two things and stops with that; then both are done.
LEFT = ("idle", "2 left to do", "Find it · Ask for the key")
LIST = ("LIST", LEFT, "PLEASE TICK", DONE)
# Its turn is over, with a question, but it goes on by itself once a command in the background has ended, or a subagent. Nobody
# has answered then. A server never ends.
JOB, HELPER = ("waiting", "Waiting for its background job", "Shall I push it?"), ("working", "Its subagent is working", "Shall I push it?")
# Those of omp that need no permission for what they do.
FREE = ("PLAN", "JOB", "SERVER")
# It is not there any more.
GONE = ("", "gone", None)
# Its window is closed as soon as it is seen at work.
CLOSED = ("CLOSE", THINKS, "", GONE)
# It starts a container, which goes on when the command has ended.
DOCKER = ("DOCKER", PERMISSION, "Enter", DONE)

# What the model is asked to do; what whodo has to say then: group, words and question (None: any); the key the user
# presses or the words he writes, and what it has to say after that.
SHARED = [("HELLO", DONE), ("SLOW", THINKS, "", DONE), ("END", ENDED)]
TABLE = {
    "claude": SHARED + [
        ("RUN", RUN, "Escape", DONE), ("ASK", COLOR, "Escape", DONE), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", PERMISSION, "Enter", DONE),
        ("LIMIT", FAILED), ("CREDIT", FAILED), ("MENU", DONE), LIST, DOCKER, CLOSED, ("JOB", HELPER, "", ENDED), ("SERVER", DONE),
    ],
    "claude in an app": [("HELLO", DONE), ("END", ENDED), ("RUN", RUN), ("ASK", COLOR), ("LIMIT", FAILED)],
    "codex": SHARED + [
        ("RUN", RUN, "Escape", DONE), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", PERMISSION, "Enter", DONE), ("ALLOW", PERMISSION),
        ("LIMIT", FAILED), LIST, DOCKER, (*CLOSED[:3], DONE),  # it goes on in its server
    ],
    # One that keeps its session to itself: only its log tells.
    "codex --no-daemon": SHARED + [
        ("RUN", RUN, "Enter", DONE), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", MAYBE, "Enter", DONE), ("ALLOW", PERMISSION), ("LIMIT", FAILED), CLOSED,
    ],
    "codex in an app": [("HELLO", DONE), ("END", ENDED), ("RUN", RUN), ("TWO", PERMISSION), ("SUB", SUBAGENT), ("MCP", MAYBE), ("ALLOW", PERMISSION), ("LIMIT", FAILED)],
    "omp": SHARED + [
        ("RUN", RUN, "Escape", DONE), ("ASK", COLOR), ("CODE", PERMISSION), ("PLAN", MAYBE, "Escape", None), ("LIMIT", FAILED), DOCKER, CLOSED,
        ("LIST", LEFT, "/todo done", DONE),  # the user changes the list himself
        ("JOB", JOB, "", ENDED), ("SERVER", DONE),
    ],
    # `y` is a key of whodo's: it allows what whodo shows.
    "opencode": SHARED + [
        ("RUN", RUN, "y", DONE), ("ASK", COLOR, "Escape", DONE), ("SUB", RUN, "y", DONE), ("LIMIT", FAILED), LIST, DOCKER,
        (*CLOSED[:3], SEEN),  # it goes on in its server, and nobody has looked at it there
    ],
    "claude in paseo": [
        ("HELLO", SEEN), ("SLOW", THINKS, "", SEEN), ("END", ENDED_SEEN), ("RUN", RUN, "y", SEEN), ("ASK", PERMISSION), ("SUB", PERMISSION), ("LIMIT", FAILED),
        ("LIST", LEFT),
    ],
    "codex in paseo": [("HELLO", SEEN), ("SLOW", THINKS, "", SEEN), ("END", ENDED_SEEN), ("RUN", PERMISSION), ("LIMIT", FAILED)],
    "omp in paseo": [
        ("HELLO", SEEN), ("SLOW", BUSY, "", SEEN), ("END", ENDED_SEEN), ("WORKER", SEEN), ("RUN", RUN, "y", SEEN), ("ASK", COLOR), ("LIMIT", FAILED),
        ("LIST", LEFT), ("SERVER", SEEN),
    ],
    # Listing all requests takes Paseo long then, and whodo asks in another way.
    "claude in old paseo": [("HELLO", SEEN), ("RUN", RUN, "y", SEEN), ("SUB", PERMISSION), ("ASK", PERMISSION)],
    "omp in old paseo": [("RUN", RUN), ("ASK", COLOR)],
}
# How Paseo starts them, so that they ask before they do something.
PASEO = {"claude": ["claude", "--mode", "default"], "codex": ["codex", "--mode", "auto"], "omp": ["omp/fake/fake-1", "--mode", "ask"]}
OLD = 8000


def run(*args, **more):
    return subprocess.run(args, check=True, text=True, stdout=subprocess.PIPE, **more).stdout


class Docker:
    """The engine that the user's `docker` command talks to. Only what is started here is removed."""

    IMAGE = "busybox:1.37"

    def __init__(self):
        self.host = os.environ.get("DOCKER_HOST") or run("docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}").strip()
        if not self.host.startswith("unix://"):
            sys.exit(f"That Docker is on another computer: {self.host}")
        self.ask("info")
        self.was_there = self.ask("images", "-q", self.IMAGE)
        self.names = {name: f"whodo-live-{os.urandom(4).hex()}-{name}" for name in ("claude", "codex", "opencode", "omp")}
        if not self.was_there:
            self.ask("pull", "-q", self.IMAGE)

    def ask(self, *args, **more):
        return run("docker", "--host", self.host, *args, **more).strip()

    def close(self):
        for args in [("rm", "-f", *self.names.values())] + [("rmi", self.IMAGE)] * (not self.was_there):
            subprocess.run(["docker", "--host", self.host, *args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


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
    def __init__(self, whodo, ssh, docker):
        self.whodo, self.ssh, self.docker = str(pathlib.Path(whodo).resolve()), ssh, docker
        self.containers, self.used = {}, {}
        self.home = pathlib.Path(tempfile.mkdtemp(prefix="whodo-live-", dir="/tmp")).resolve()
        # Every session has a folder of its own, by which whodo names its project.
        self.rows = {f"{''.join(filter(str.isalpha, where))}{row[0].lower()}": (where, row) for where, rows in TABLE.items() for row in rows
                     if self.docker or row[0] != "DOCKER"}
        for name in self.rows:
            (self.home / name).mkdir()
        claude, codex, opencode, omp = (self.home / folder for folder in (".claude", ".codex", ".config/opencode", ".omp/agent"))
        for folder in (claude, codex, opencode, omp):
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
[tools.update_plan]
enabled = true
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
        (opencode / "opencode.json").write_text(json.dumps({
            "model": "fake/fake-1", "permissions": [{"action": "shell", "resource": "*", "effect": "ask"}], "experimental": {"todo": True},
            "providers": {"fake": {
                "package": "@opencode/ai/providers/anthropic-compatible",
                "settings": {"baseURL": f"http://127.0.0.1:{PORT}/opencode/v1", "apiKey": "none"},
                "models": {"fake-1": {"name": "Fake", "limit": {"context": 128000, "output": 8000}}}}}}))
        # The usual port is that of the user's own server.
        (opencode / "service.json").write_text(json.dumps({"port": PORT + 200}))
        (opencode / "service.json").chmod(0o600)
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
                     "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "DISABLE_AUTOUPDATER": "1", "ENABLE_TOOL_SEARCH": "false",
                     "CLAUDE_CODE_ENABLE_TODO_TOOLS": "1", "WHODO_LANG": "en"}
        if self.docker:
            self.env["DOCKER_HOST"] = self.docker.host
        self.failed, self.apps, self.more, self.old, self.rest, self.in_tmp = 0, [], {}, False, None, None
        self.paseo_home = self.home / ".paseo"

    def paseo(self, *args, **env):
        """Ask the Paseo of this folder, never the user's."""
        return run("paseo", *args, stderr=subprocess.DEVNULL, env=self.env | {"PASEO_HOME": str(self.paseo_home)} | env)

    def start_paseo(self):
        self.paseo_home.mkdir()
        about = {"version": 1, "daemon": {"listen": f"127.0.0.1:{PORT + 100}", "relay": {"enabled": False}},
                 "agents": {"providers": {"omp": {"enabled": True}}}}
        (self.paseo_home / "config.json").write_text(json.dumps(about))
        self.paseo("daemon", "start", "--home", str(self.paseo_home))

    def grow_old(self):
        """Paseo has had many agents: the same one again and again, in its archive."""
        db = sqlite3.connect(self.paseo_home / "paseo.db", timeout=30)
        names = [column[1] for column in db.execute("pragma table_info(agents)")]
        one = dict(zip(names, db.execute("select * from agents limit 1").fetchone()))
        when = "2026-01-01T00:00:00.000Z"

        def copy(number):
            new = {"id": f"00000000-0000-4000-8000-{number:012d}", "archived_at": when, "last_status": "closed"}
            record = json.loads(one["record_json"]) | {"id": new["id"], "archivedAt": when, "lastStatus": "closed"}
            return list((one | new | {"record_json": json.dumps(record)}).values())

        with db:
            db.executemany(f"insert into agents ({','.join(names)}) values ({','.join('?' * len(names))})", map(copy, range(OLD)))
        db.close()

    def allow(self, name):
        """Allow in whodo what this one asks, as the user does. The others wait for something else."""
        self.open("whodo", self.whodo)
        try:
            self.until("whodo", "NEEDS YOU")
            self.say("whodo", f"/{name}")
            time.sleep(1)  # right behind a line break it would be the next line of a pasted text
            self.press("whodo", "a")
            self.until("whodo", "y yes, allow")  # the y comes once whodo is sure what is asked
            if COMMAND not in self.screen("whodo"):
                raise RuntimeError("whodo does not show the command")
            time.sleep(2)
            self.press("whodo", "y")
            end = time.time() + 30
            while not (self.home / name / "made-by-the-agent").exists():
                if time.time() > end:
                    raise RuntimeError("what was allowed did not run")
                time.sleep(1)
        except RuntimeError as why:
            self.failed += 1
            print("WRONG", name, why, self.screen("whodo"), sep="\n")
        subprocess.run([*TMUX, "kill-session", "-t", "=whodo"], stderr=subprocess.DEVNULL)

    def until(self, name, words):
        end = time.time() + 40
        while words not in self.screen(name):
            if time.time() > end:
                raise RuntimeError(f"no {words!r} on the screen")
            time.sleep(1)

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
        """What whodo finds on this computer, by project; the user's own sessions are not meant. None if it could not look."""
        if self.ssh:
            # What the user's own shell there sets would lead to his own programs.
            unset = " ".join(f"-u {name}" for name in ("XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "PASEO_HOME"))
            env = " ".join([unset, *(f"{key}='{value}'" for key, value in self.env.items() if key != "SHELL")])
            far = subprocess.Popen(["ssh", "-o", "BatchMode=yes", self.ssh, f"env {env} {self.whodo} --far"], stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, text=True)
            try:
                far.stdin.write("{}\n")
                far.stdin.flush()
                look = json.loads(far.stdout.readline()).get("look")
            finally:
                far.kill()
                far.wait()
        else:
            said = subprocess.run([self.whodo, "--json"], env=self.env | self.more, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            look = json.loads(said.stdout) if said.returncode == 0 else None
        if look is None:
            return None
        found, self.rest = {}, look.get("rest")
        # Project of an agent -> its containers; and in the row of Docker the name of the agent -> the same.
        self.containers = {a["project"].lower(): [c["name"] for c in a.get("containers", [])] for a in look.get("agents", [])}
        used = [(user, c["name"]) for row in look.get("others", []) for c in row.get("containers", []) for user in c["used_by"]]
        # Where two have the same name, their projects tell them apart.
        names = lambda a: (a["name"], f"{a['name']} ({a['project']})")
        self.used = {a["project"].lower(): [name for user, name in used if user in names(a)] for a in look.get("agents", [])}
        for a in look.get("agents", []):
            asks = a["question"] or a.get("asks") or " · ".join(a.get("unfinished", []))
            doing = (a["group"], a["doing"].split(" (")[0], asks)
            found.setdefault(a["project"].lower(), []).append((*doing, a["may_ask"], a["awake"], a["ends_with"], a.get("in_tmp", False)))
        return found

    def leaves(self, name, one):
        """Whether whodo knows what this one does once the user is gone."""
        where, row = self.rows[name]
        # All were started or set so that they ask for permissions, except for these of omp.
        is_free = where.startswith("omp") and row[0] in FREE
        asks = one[3] == (not is_free)
        # Whether it keeps a Mac awake while it works. Claude Code renews what does that, with a gap in between.
        awake = {"claude": "barely", "omp": "yes", "omp in paseo": "yes"}.get(where, "no")
        mac = sys.platform == "darwin"
        # tmux and a Paseo without its app outlive every window. All of this is in /tmp, which a Mac empties when it starts.
        self.in_tmp = one[6]
        lasts = (where.endswith("app") or one[5] == "") and (one[6] or not mac)
        return asks and lasts and (one[0] != "working" or not mac or one[4] == awake)

    def expect(self, wanted, when, seconds):
        """All of these at once; what only passes by, like the thinking, once."""
        end, passed, right, seen = time.time() + seconds, set(), set(), {}
        fits = lambda name, one, what: one[:2] == what[:2] and what[2] in (None, one[2]) and self.leaves(name, one)
        # Beside a worker is the agent that started it.
        count = lambda name: 0 if wanted[name] == GONE else 2 if self.rows[name][1][0] == "WORKER" else 1
        while time.time() < end:
            seen = self.look()
            if seen is None:
                seen, right = {}, set()
                time.sleep(1)
                continue
            right = {name for name, what in wanted.items() if [fits(name, one, what) for one in seen.get(name, [])] == [True] * count(name)}
            passed |= {name for name in right if wanted[name][0] == "working"}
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

    def expect_container(self, name, container):
        """whodo knows for whom it runs, on the page of the agent and on that of Docker."""
        end = time.time() + 30
        while not (well := self.containers.get(name) == self.used.get(name) == [container]) and time.time() < end:
            time.sleep(1)
            self.look()
        self.failed += not well
        print("ok   " if well else "WRONG", f"{self.rows[name][0]:18} {container}", "" if well else f"found {self.containers} and {self.used}\n{self.screen(name)}")

    def passes(self, name):
        """What only passes by comes last."""
        return self.rows[name][1][0] == "SLOW"

    def start(self, where, names):
        if where.endswith("paseo"):
            if not self.paseo_home.exists():
                self.start_paseo()
            for name in sorted(names, key=self.passes):
                word, above = self.rows[name][1][0], {}
                *how, mode = PASEO[where.split()[0]]
                begin = lambda word, **env: self.paseo(
                    "run", "--detach", "--provider", *how, "full" if word in FREE else mode,
                    "--cwd", str(self.home / name), f"PLEASE {word}", **env)
                if word == "WORKER":
                    # An agent that starts another one gives its own id along, and both are in its folder.
                    begin("HELLO")
                    above["PASEO_AGENT_ID"] = next(a["id"] for a in json.loads(self.paseo("ls", "--json")) if a["cwd"].endswith(name))
                begin(word, **above)
            if "old" in where and not self.old:
                self.old = True
                self.grow_old()
            return None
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
            mode = "yolo" if self.rows[name][1][0] in FREE else "always-ask"
            more = {"claude": ["--permission-mode", "default"], "omp": ["--no-title", "--approval-mode", mode]}
            self.open(name, *where.split(), *more.get(where, []))
            time.sleep(0.3)
        self.ready(names)
        for name in sorted(names, key=self.passes):
            word = self.rows[name][1][0]
            if word == "PLAN":
                self.say(name, "/plan")
                time.sleep(2)
            self.say(name, "Hello" if word == "MENU" else f"PLEASE {word}")
            if word == "MENU":
                time.sleep(5)
                self.say(name, "/model")

    def try_all(self, where):
        names = [name for name, (there, _) in self.rows.items() if there == where]
        closing = [name for name in names if self.rows[name][1][0] == "CLOSE"]
        names = [name for name in names if name not in closing]
        # Who has only the app has no `claude` to ask.
        self.more = {"PATH": "/usr/bin:/bin"} if where == "claude in an app" else {}
        self.start(where, names)
        self.expect({name: self.rows[name][1][1] for name in names}, "", 75)
        answered = [name for name in names if len(self.rows[name][1]) > 2]
        for name in answered:
            key = self.rows[name][1][2]
            if key == "y":
                self.allow(name)
            elif " " in key:
                self.say(name, key)
            elif key:
                self.press(name, key)
        then = {name: self.rows[name][1][3] for name in answered if self.rows[name][1][3]}
        if then:
            self.expect(then, "then", 45)
        for name in names:
            if self.rows[name][1][0] == "DOCKER":
                self.expect_container(name, self.docker.names[where])
        for name in names:
            subprocess.run([*TMUX, "kill-session", "-t", f"={name}"], stderr=subprocess.DEVNULL)
        for app in self.apps:
            app.terminate()
            app.wait()
        self.apps = []
        if closing:
            self.start(where, closing)
            self.expect({name: self.rows[name][1][1] for name in closing}, "", 60)
            for name in closing:
                run(*TMUX, "kill-session", "-t", f"={name}")
            self.expect({name: self.rows[name][1][3] for name in closing}, "closed", 45)

    def close(self):
        if self.paseo_home.exists():
            try:
                self.paseo("daemon", "stop", "--home", str(self.paseo_home))
            except subprocess.CalledProcessError as why:
                print("Paseo does not stop:", why)
        for app in self.apps:
            app.kill()
        subprocess.run(TMUX + ["kill-server"], stderr=subprocess.DEVNULL)
        # Only now: an open window of OpenCode would start its server again.
        if (self.home / ".local/state/opencode/service.json").exists():
            stopped = subprocess.run(["opencode", "service", "stop"], env=self.env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            if stopped.returncode != 0:
                print("OpenCode's server does not stop:", stopped.stdout)
        # Codex leaves its server running, and that takes no gentle word.
        subprocess.run(["pkill", "-9", "-f", str(self.home)], stderr=subprocess.DEVNULL)
        time.sleep(1)
        shutil.rmtree(self.home, ignore_errors=True)


def main():
    whodo, ssh = ([arg for arg in sys.argv[1:] if arg != "--docker"] + [None])[:2]
    programs = [name for name in ("claude", "codex", "opencode", "omp", "paseo") if shutil.which(name)]
    print(*(run(name, "--version").strip() for name in programs), run(whodo, "--version").strip(), sep=" | ", end=f" | ssh: {ssh}\n")
    docker = Docker() if "--docker" in sys.argv else None
    try:
        lab = Lab(whodo, ssh, docker)
        try:
            lab.open("model", "node", str(HERE / "model.mjs"), str(PORT), *(docker.names.values() if docker else ()))
            time.sleep(1)
            for where in TABLE:
                if all(name in programs or name not in where for name in ("opencode", "omp", "paseo")):
                    lab.try_all(where)
        finally:
            lab.close()
    finally:
        if docker:
            docker.close()
    print("When this computer goes to sleep:", lab.rest, "| whodo says that a restart empties /tmp:", lab.in_tmp)
    print(f"{lab.failed} wrong" if lab.failed else "All right.")
    sys.exit(1 if lab.failed else 0)


if __name__ == "__main__":
    main()
