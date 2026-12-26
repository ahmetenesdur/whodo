"""What whodo tells its user must be true: states, costs, load, and who a message goes to."""
import ast, datetime, fcntl, json, os, re, shutil, subprocess, sys, tempfile, termios, threading, time, types, unittest
from unittest import mock

FOLDER = tempfile.mkdtemp()
os.environ.update(WHODO_LANG="en", XDG_CONFIG_HOME=FOLDER + "/config", XDG_STATE_HOME=FOLDER + "/state")
SOURCE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "whodo.py")
sys.path.insert(0, os.path.dirname(SOURCE))
import whodo


def at(ago):
    when = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(seconds=ago)
    return when.strftime("%Y-%m-%dT%H:%M:%S.000Z")


def message(role, ago, **fields):
    return dict(type="message", id=os.urandom(4).hex(), timestamp=at(ago), message=dict(role=role, **fields))


def said(ago, stop="toolUse", text="Done so far.", usd=0.0):
    return message("assistant", ago, stopReason=stop, content=[dict(type="text", text=text)], usage=dict(totalTokens=5000, cost=dict(total=usd)))


def started(call, tool, ago, **args):
    return event("tool_execution_start", ago, toolCallId=call, toolName=tool, args=args)


def event(kind, ago, **data):
    return dict(type="custom", customType=kind, timestamp=at(ago), data=data)


TASK = message("user", 5000, content=[dict(type="text", text="Fix the cart")])


class Files(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = folder.name

    def write(self, name, records, mode="w"):
        path = os.path.join(self.folder, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, mode, encoding="utf-8") as f:
            for r in records:
                f.write((r if isinstance(r, str) else json.dumps(r, separators=(",", ":"))) + "\n")
        return path


class States(Files):
    def state(self, records, status="running", attention=None, tools=(), cpu=0, queue=None, subs=(), busy=False):
        session = whodo.Session(self.write("s.jsonl", records))
        session.update()
        return whodo.doing(status, attention, session, tools, cpu, whodo.seconds_since(session.when), queue, subs, busy)

    def test_needs_the_user(self):
        asks = [TASK, said(9), started("a", "bash", 5, command="git push"), event("tool_approval_requested", 5, toolCallId="a")]
        self.assertEqual(self.state(asks), ("needs", "Needs your permission", False))
        self.assertEqual(self.state(asks + [event("tool_approval_resolved", 1, toolCallId="a")])[0], "working")
        self.assertEqual(self.state([TASK, said(9), started("a", "ask", 5)])[1], "Asking you a question")
        self.assertEqual(self.state([TASK], "idle", "error")[:2], ("needs", "Failed and stopped"))

    def test_a_long_command_is_not_stuck(self):
        self.assertEqual(self.state([TASK, said(1500), started("a", "bash", 1500, command="make all")]),
                         ("working", "Running a command (25 min)", False))

    def test_waiting_is_told_from_stuck(self):
        waits = [TASK, said(2400), started("a", "wait", 2400)]
        self.assertEqual(self.state(waits, busy=True), ("waiting", "Waiting for its background job", False))
        self.assertEqual(self.state(waits, subs=["X"])[1], "Waiting for its subagents")
        self.assertEqual(self.state(waits), ("waiting", "Waiting for an update (40 min)", True))
        self.assertEqual(self.state([TASK, said(360, "stop")]), ("waiting", "Turn ended, no jobs running (6 min)", True))
        self.assertEqual(self.state([TASK, said(20, "stop")])[2], False)

    def test_silent_model(self):
        result = message("toolResult", 700, toolCallId="a", isError=False)
        self.assertEqual(self.state([TASK, said(720), started("a", "read", 710), result])[2], True)
        result["timestamp"] = at(9)
        self.assertEqual(self.state([TASK, said(20), started("a", "read", 15), result])[1], "Thinking")

    def test_a_request_cut_by_omp_is_completed_from_the_log(self):
        command = "echo 😀; " * 300 + "rm -rf /precious"
        size = len(command.encode("utf-16-le")) // 2
        cut = lambda text, more=0: "%s[…%dch elided…]" % (text[:1000], size - len(text[:1000].encode("utf-16-le")) // 2 + more)
        calls = [dict(type="toolCall", id=i, name="bash", arguments=dict(command=c)) for i, c in (("a", command), ("b", "ls"))]
        session = whodo.Session(self.write("s.jsonl", [TASK, message("assistant", 9, stopReason="toolUse", content=calls),
                                                       started("a", "bash", 5, command=command[:80] + "…")]))
        session.update()
        known = session.commands.values()
        self.assertEqual(whodo.uncut(cut(command), known), (command, True))
        self.assertEqual(whodo.uncut("ls", known), ("ls", True))
        for unknown in (cut(command, 1), "x" + cut(command), "[…5ch elided…]"):
            self.assertEqual(whodo.uncut(unknown, known), (unknown, False))
        self.assertFalse(whodo.uncut(cut(command), list(known) + [command[:-1] + "!"])[1])  # two fit

    def test_records_it_does_not_know_are_skipped(self):
        odd = ["[1]", "{half", '"x"', '{"message":{"role":"assistant","content":[{"type":"text","text":null}]}}']
        self.assertEqual(self.state([TASK] + odd + [said(5), started("a", "edit", 4)])[1], "Editing files")

    def test_reading_goes_on_where_it_stopped(self):
        path = self.write("s.jsonl", [TASK, said(9)])
        session = whodo.Session(path)
        session.update()
        with open(path, "a") as f:
            f.write(json.dumps(said(3, "stop", "All done."))[:40])
        session.update()
        self.assertEqual(session.note, "Done so far.")  # half a line is left for the next round
        self.write("s.jsonl", [TASK, said(1, "stop", "Fresh.")])
        session.update()
        self.assertEqual((session.task, session.note, session.turn_over), ("Fix the cart", "Fresh.", True))

    def test_a_last_record_longer_than_the_tail_is_read(self):
        with mock.patch.object(whodo, "TAIL", 2000):
            session = whodo.Session(self.write("s.jsonl", [TASK, said(900), "x" * 3000, said(9, text="y" * 9000)]))
            session.update()
        self.assertEqual((session.task, session.note), ("Fix the cart", "y" * len(session.note)))
        self.assertTrue(session.note)

    def test_a_pipe_is_not_waited_for(self):
        path = os.path.join(self.folder, "pipe.jsonl")
        os.mkfifo(path)
        with self.assertRaises(OSError):
            whodo.Session(path).update()

    def test_configured_wait(self):
        process = lambda parent, args, age=5: dict(ppid=parent, args=args, age=age)
        rule = dict(match=["take-turn.sh"], name="Waiting to run tests", about="")
        waiting = {1: process(0, "/bin/bash take-turn.sh npm test", 90), 2: process(1, "sleep 10")}
        with mock.patch.dict(whodo.RULES, wait=[rule]):
            self.assertEqual(whodo.queued([1, 2], waiting, {1: [2]}), ("Waiting to run tests", 90))
            waiting[2] = process(1, "node --test a.js")
            self.assertIsNone(whodo.queued([1, 2], waiting, {1: [2]}))


def claude(kind, seconds, content, **more):
    return dict(type=kind, timestamp=at(seconds), cwd="/w/shop", message=dict(role=kind, content=content, **more))


def codex(kind, seconds, **payload):
    return dict(type=kind, timestamp=at(seconds), payload=payload)


class OtherLogs(Files):
    def read(self, kind, records):
        session = kind(self.write("s.jsonl", records))
        session.update()
        return session

    def test_plan_files_and_name(self):
        tasks = [dict(content="Find it", status="completed"), dict(content="Mend it", status="in_progress"), dict(content="Dropped", status="abandoned")]
        calls = [dict(type="toolCall", id=i, name=name, arguments=args) for i, name, args in (
            ("a", "edit", dict(input="@@:open src/a.ts\n@@:find\nx\n*** Update File: b.ts")), ("b", "write", dict(path="/w/c.ts", content="")),
            ("c", "write", dict(path="proc://x/kill", content="")))]
        result = lambda i, wrong=False, **more: message("toolResult", 4, toolCallId=i, isError=wrong, **more)
        s = self.read(whodo.Session, [dict(type="title", title="Old"), dict(type="session", cwd="/w/shop"), TASK, message("assistant", 9, stopReason="toolUse", content=calls),
                                      result("a"), result("b", True), result("c"), result("d", toolName="todo", details=dict(phases=[dict(tasks=tasks)])),
                                      dict(type="title_change", title="Mend the cart", timestamp=at(3))])
        self.assertEqual((s.title, s.cwd, s.plan), ("Mend the cart", "/w/shop", (1, 2, "Mend it")))
        self.assertEqual(sorted(s.edits), ["/w/shop/b.ts", "/w/shop/src/a.ts"])  # b failed, c is no file

    def test_claude_code(self):
        use = lambda i, name, **args: dict(type="tool_use", id=i, name=name, input=args)
        log = [claude("user", 60, "Fix the cart"), claude("assistant", 50, [use("a", "Bash", command="npm test", description="Run tests")], stop_reason="tool_use",
                                                          model="claude-x", usage=dict(input_tokens=2, cache_read_input_tokens=40, output_tokens=8))]
        s = self.read(whodo.ClaudeSession, log)
        self.assertEqual((s.task, s.cwd, s.context, s.model, s.turn_over), ("Fix the cart", "/w/shop", 50, "claude-x", False))
        self.assertEqual(whodo.doing("running", None, s, (), 0, 50, None, (), False)[1], "Running tests")
        self.assertEqual(whodo.unsaid("Bash", s), ("npm test", True))
        self.assertEqual(whodo.unsaid("Edit", s), ("Edit", False))
        log += [claude("user", 40, [dict(type="tool_result", tool_use_id="a", is_error=True)]),
                claude("assistant", 30, [use("b", "Edit", file_path="/w/shop/a.ts"), use("c", "Edit", file_path="/w/shop/b.ts")], stop_reason="tool_use")]
        s = self.read(whodo.ClaudeSession, log)
        self.assertEqual((list(s.running), list(s.failed), whodo.unsaid("Edit", s)), (["b", "c"], [True], ("Edit", False)))  # either may be meant
        s = self.read(whodo.ClaudeSession, log + [claude("user", 20, [dict(type="tool_result", tool_use_id="b")]), dict(claude("assistant", 15, "aside"), isSidechain=True)])
        self.assertEqual((whodo.unsaid("Edit", s), list(s.edits), s.note), (("Edit /w/shop/b.ts", False), ["/w/shop/a.ts"], ""))
        s = self.read(whodo.ClaudeSession, log + [claude("assistant", 10, [dict(type="text", text="**Done.**")], stop_reason="end_turn"), dict(type="cost-state", totalCostUSD=1.5)])
        self.assertEqual((s.turn_over, s.note, s.usd), (True, "Done.", 1.5))

    def test_codex(self):
        said = lambda kind, text: dict(type="item_completed", item=dict(type=kind, content=[dict(type="text", text=text)]))
        meta, begin = codex("session_meta", 90, cwd="/w/shop"), codex("event_msg", 89, type="task_started")
        call = codex("response_item", 50, type="custom_tool_call", call_id="a", name="exec", input='tools.exec_command({cmd:"npm test -- \\"cart\\"", x:1})')
        s = self.read(whodo.CodexSession, [meta, begin, codex("event_msg", 80, **said("UserMessage", "<environment_context>")), codex("event_msg", 80, **said("UserMessage", "Fix the cart")), call])
        self.assertEqual((s.task, s.cwd, s.commands, len(s.steps)), ("Fix the cart", "/w/shop", {}, 0))  # a script may run more than what is found in it
        self.assertEqual(s.running["a"][1:], ("bash", 'npm test -- "cart"'))
        done = [codex("response_item", 40, type="custom_tool_call_output", call_id="a"),
                codex("event_msg", 40, type="item_completed", item=dict(type="CommandExecution", command=["zsh", "-lc", "npm test"], exit_code=1)),
                codex("event_msg", 30, type="item_completed", item=dict(type="FileChange", changes={"/w/shop/a.ts": {}})),
                codex("event_msg", 20, type="token_count", info=dict(last_token_usage=dict(total_tokens=900)),
                      rate_limits=dict(limit_id="codex", primary=dict(used_percent=41, window_minutes=300, resets_at=5), secondary=None)),
                codex("event_msg", 10, type="task_complete", last_agent_message="All **good**.")]
        s = self.read(whodo.CodexSession, [meta, begin, codex("event_msg", 80, **said("UserMessage", "Fix the cart")), call] + done)
        self.assertEqual(([step[1:] for step in s.steps], s.running, list(s.failed), list(s.edits)), ([("bash", "npm test"), ("edit", "/w/shop/a.ts")], {}, [True], ["/w/shop/a.ts"]))
        self.assertEqual((s.context, s.note, s.turn_over, s.limits[0]["accounts"][0]["windows"][0]["used"]), (900, "All good.", True, 41))
        listed = lambda **args: self.read(whodo.CodexSession, [codex("response_item", 5, type="function_call", call_id="a", name="shell", arguments=json.dumps(args))]).commands
        self.assertEqual(listed(command=["python", "a b.py", "in.txt"]), {"a": "python 'a b.py' in.txt"})
        old = codex("response_item", 80, type="message", role="user", content=[dict(type="input_text", text="Fix the cart")])
        s = self.read(whodo.CodexSession, [meta, old, call])
        self.assertEqual((s.task, [step[1] for step in s.steps]), ("Fix the cart", ["bash"]))  # before Codex wrote items


class WithoutPaseo(Files):
    """whodo's look at a home folder of its own, with the processes made up."""
    ID, OTHER = "01a2b3a6-fe7e-727d-8b76-732b8c883830", "01a2b3a6-fe7e-727d-8b76-732b8c883831"

    def look(self, log, listing=([], "missing"), processes=None, metas=None, answers="[]", age=600):
        path = self.write(".omp/agent/sessions/-shop/2026_%s.jsonl" % self.ID, [dict(type="session", cwd="/w/shop")] + log)
        self.write(".omp/agent/terminal-sessions/ttys001", ["/w/shop", path])
        one = lambda args, ppid=1: dict(ppid=ppid, cpu=0, spent=0, age=age, reaped=0, mem=.1, args=args)
        procs = {n: one(*v) for n, v in (processes or {10: ("omp", 1)}).items()}
        c = whodo.Collector()
        for name, value in dict(HOME=self.folder, DB=self.folder + "/none", processes=lambda known: (procs, {1: list(procs)}), open_files=lambda pids: [],
                                agent_ids=lambda pids: {}, terminals=lambda pids: {10: "ttys001"} if 10 in pids else {}, run=lambda *cmd: answers if cmd[0] == "paseo" else "{}").items():
            patch = mock.patch.object(whodo, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        c.listing, c.agent_meta = lambda: listing, lambda i: (metas or {}).get(i, {})
        self.collector, self.log = c, path
        return c.snapshot()

    def test_an_omp_in_a_terminal(self):
        a, = self.look([TASK, said(9), started("a", "bash", 5, command="npm test")])["agents"]
        self.assertEqual((a["alone"], a["full"], a["name"], a["project"], a["group"], a["pid"]), (True, self.ID, "Fix the cart", "Shop", "working", 10))
        a, = self.look([TASK, said(9, "stop", "Done.")])["agents"]
        self.assertEqual((a["group"], a["doing"], a["new"]), ("idle", "Done, your turn (just now)", False))
        a, = self.look([TASK, message("assistant", 60, stopReason="error", errorMessage="No credit", content=[])])["agents"]
        self.assertEqual((a["group"], a["doing"], a["note"]), ("needs", "Failed and stopped", "No credit"))
        call = dict(type="toolCall", id="a", name="bash", arguments=dict(command="git push"))
        a, = self.look([TASK, message("assistant", 9, stopReason="toolUse", content=[call]), event("tool_approval_requested", 5, toolCallId="a")])["agents"]
        self.assertEqual((a["group"], a["question"], a["requests"]), ("needs", "git push", []))  # only its terminal can answer

    def test_what_is_no_session_of_its_own_is_left_out(self):
        self.assertEqual(self.look([TASK], processes={10: ("omp --extension /tmp/paseo-omp-integration", 1)})["agents"], [])
        self.assertEqual(self.look([])["agents"], [])  # nothing asked yet
        self.assertEqual(self.look([TASK], age=-60)["agents"], [])  # the note is from an omp that ran there before

    def test_paseo_missing_closed_or_there(self):
        self.assertEqual(self.look([TASK])["off"], "")
        self.assertEqual([what for _, what, _ in whodo.alarms(self.look([TASK], ([], "closed")))], ["Paseo is not running"])
        with self.assertRaises(whodo.Closed):
            self.look([], ([], "closed"))

    def paseo(self, provider, i="p1"):
        return dict(id=i, shortId=i, status="running", name="Pay", cwd="/w/shop", provider=provider + "/x", thinking="high")

    def test_claude_waiting_for_permission(self):
        """Its log cannot tell that from a command that runs, and Paseo's file does not say it."""
        meta = {"p1": dict(provider="claude", persistence=dict(nativeHandle=self.OTHER), sessionMetrics=[dict(label="Cost", value="$1,234.5")])}
        with mock.patch.object(whodo, "CLAUDE", self.folder + "/claude"):
            self.write("claude/projects/w/%s.jsonl" % self.OTHER, [claude("user", 60, "Pay"), claude("assistant", 50, [dict(type="tool_use", id="a", name="Bash", input=dict(command="rm -r x"))])])
            see = lambda answers: next(a for a in self.look([TASK], ([self.paseo("claude")], ""), metas=meta, answers=answers)["agents"] if not a["alone"])
            asked = json.dumps([dict(id="r", agentId="p1", name="Bash", description="-")])
            a = see(asked)
            self.assertEqual((a["group"], a["requests"], a["usd"]), ("needs", [dict(id="r", tool="Bash", text="rm -r x", complete=False)], 1234.5))
            self.assertEqual(see("[]")["group"], "working")
            self.assertFalse(see(asked.replace("Bash", "Edit"))["requests"][0]["complete"])

    def test_a_command_can_be_allowed_only_when_it_surely_is_the_one_asked_for(self):
        use = lambda i, command: claude("assistant", 5, [dict(type="tool_use", id=i, name="Bash", input=dict(command=command))])
        path = self.write("c.jsonl", [claude("user", 60, "Pay"), use("a", "sleep 99")])
        session, c = whodo.ClaudeSession(path), whodo.Collector()
        ask = lambda *ids: [r["complete"] for r in c.told([dict(id=i, tool="Bash", text="") for i in ids], session)]
        self.assertEqual(ask("r"), [False])  # just seen: its own call may not be in the log yet
        c.guessed["r"] = "sleep 99", time.monotonic() - 2
        self.assertEqual(ask("r"), [True])
        self.assertEqual(ask("r", "q"), [False, False])  # which is which?
        self.write("c.jsonl", [use("b", "rm -r x")], "a")
        self.assertEqual(ask("r"), [False])  # the log is read again: two calls now
        c.guessed["e"] = "Edit", 1
        self.assertFalse(c.told([dict(id="e", tool="Edit", text="")], session)[0]["complete"])

    def test_a_command_from_before_the_request_is_not_the_one_asked_for(self):
        path = self.write("c.jsonl", [claude("assistant", 30, [dict(type="tool_use", id="a", name="Bash", input=dict(command="sleep 99"))])])
        session, c = whodo.ClaudeSession(path), whodo.Collector()
        c.guessed["r"] = "sleep 99", time.monotonic() - 2
        ask = lambda: c.told([dict(id="r", tool="Bash", text="")], session)[0]["complete"]
        self.assertTrue(ask())
        asked = json.dumps([dict(id="r", agentId="p1", name="Bash", description="-")])
        c.asked_at = time.time() - 40  # nothing was asked then, and the command began after that
        for answer in ("", "broken", asked):
            with mock.patch.object(whodo, "run", lambda *cmd: answer):
                c.questions()
            self.assertTrue(ask())
        c.absent, c.asked_at = {}, time.time() - 10  # it ran already while nothing was asked
        for _ in range(100):
            with mock.patch.object(whodo, "run", lambda *cmd: asked):
                c.questions()
        self.assertFalse(ask())
        c.absent = {}
        os.remove(path)
        self.assertFalse(ask())  # the log cannot be read again

    def test_paseo_is_asked_rarely_its_files_always(self):
        row, asked, meta = self.paseo("omp"), [], {}
        self.write("agents/shop/p1.json", [])
        with mock.patch.object(whodo, "PASEO", self.folder):
            c = whodo.Collector()
            c.ask_listing = lambda: asked.append(1) or ([row], "")
            c.agent_meta = lambda i: meta
            self.assertEqual(c.listing(), ([row], ""))
            meta["lastStatus"] = "idle"
            self.assertEqual((c.listing()[0][0]["status"], len(asked)), ("idle", 1))
            meta["archivedAt"] = at(1)
            self.assertEqual((c.listing()[0], len(asked)), ([], 1))
            self.write("agents/shop/p2.json", [])  # a new agent
            c.listing()
            self.assertEqual(len(asked), 2)
            c.listed_at -= 11
            c.listing()
            self.assertEqual(len(asked), 3)

    def test_the_latest_codex_limits_count(self):
        limits = lambda ago, used, resets=3600: dict(timestamp=at(ago), type="event_msg", payload=dict(type="token_count", rate_limits=dict(
            primary=dict(used_percent=used, window_minutes=300, resets_at=time.time() + resets))))
        for one, two, expected in ((limits(9, 80), limits(600, 30), 80), (limits(600, 30), limits(9, 80), 80), (limits(9, 80, -5), limits(600, 30), 0)):
            for i, record in ((self.ID, one), (self.OTHER, two)):
                self.write("codex/sessions/2026/01/01/rollout-%s.jsonl" % i, [record])
            metas = {i: dict(persistence=dict(nativeHandle=i)) for i in (self.ID, self.OTHER)}
            with mock.patch.object(whodo, "CODEX", self.folder + "/codex"):
                s = self.look([TASK], ([self.paseo("codex", i) for i in (self.ID, self.OTHER)], ""), metas=metas)
            self.assertEqual([w["used"] for w in s["limits"][0]["accounts"][0]["windows"]], [expected])

    def test_a_session_known_before_its_first_message(self):
        self.assertEqual(self.look([])["agents"], [])
        self.write(self.log, [TASK, said(5)], "a")
        self.assertEqual([a["name"] for a in self.collector.snapshot()["agents"]], ["Fix the cart"])

    def test_a_terminal_that_needs_the_user_does_not_ask_paseo(self):
        with mock.patch.object(whodo.Collector, "questions", side_effect=FileNotFoundError):
            self.assertEqual(self.look([TASK, said(9), started("a", "ask", 5)])["agents"][0]["group"], "needs")

    def test_a_word_about_paseo_hides_nobody(self):
        self.assertEqual(len(self.look([TASK], processes={10: ("omp review the paseo integration", 1)})["agents"]), 1)

    def test_emoji_do_not_shift_a_row(self):
        for text, drawn, width in (("🖥️ Mac", "Mac", 3), ("🖥 Mac", "Mac", 3), ("⚠️ Mac", "Mac", 3), ("🎉 done", "🎉 done", 7), ("☕️ tea", "☕ tea", 6), ("👍🏽 ok", "👍 ok", 5),
                                   ("🇹🇷 tr", "tr", 2), ("1️⃣ x", "1 x", 3), ("e\u0301te", "e\u0301te", 3), ("店舗", "店舗", 4), ("● ▲ ✓ ◐", "● ▲ ✓ ◐", 7)):
            self.assertEqual((whodo.steady(text), whodo.cells(text), whodo.cells(drawn)), (drawn, width, width), text)

    def test_rex_is_believed_only_when_its_app_switched(self):
        block, asked = "block:" + self.ID, []
        answers = {"session": dict(session_id="S", label="work"), "block": dict(block=dict(window_id="W")),
                   "client": dict(clients=[dict(client_id="mac", info=dict(kind="app"), session_ids=["S"]), dict(client_id="far", info=dict(kind="app"), session_ids=[]),
                                           dict(client_id="cli", info=dict(kind="cli"), session_ids=["S"])])}
        for refused in (0, 1):
            def answer(command, **options):
                asked.append(command[3:])
                return types.SimpleNamespace(returncode=refused if "do" in command else 0, stdout=json.dumps(answers.get(command[3], {})).encode())
            with mock.patch.object(whodo.subprocess, "run", answer), mock.patch.object(whodo.shutil, "which", lambda *a, **k: "/rex"), \
                    mock.patch.dict(os.environ, REX_BLOCK=block):
                there, place = whodo.go_to_rex(block)
                self.assertIsNone(whodo.go_to_rex("block:x; rm"))
            self.assertEqual(there, not refused)
            self.assertIn("Remote Control" if refused else "work", place)
        self.assertEqual([a for a in asked if "do" in a], 2 * [["-C", "mac", "do", "session.select", "session_id=S", "window_id=W"]])

    def test_passwords_stay_out_of_the_steps(self):
        self.assertNotIn("hunter22", whodo.job_name("deploy --password hunter22 web"))
        self.assertNotIn("hunter22", whodo.job_name("deploy --token=hunter22 web"))
        for command, shown in (("curl -H 'Authorization: Bearer abc123def456' x", "curl -H 'Authorization: Bearer •••' x"), ("API_KEY=abcdef123 run", "API_KEY=••• run"),
                               ("gh auth ghp_abcdefghijklmnop123", "gh auth •••"), ("TOKEN=$TOKEN run", "TOKEN=$TOKEN run"), ("npm test tokenizer", "npm test tokenizer")):
            self.assertEqual(whodo.discreet(command), shown)

    def test_two_agents_on_one_file(self):
        call = dict(type="toolCall", id="a", name="write", arguments=dict(path="cart.ts", content=""))
        edit = lambda seconds: [message("assistant", seconds, stopReason="toolUse", content=[call]), message("toolResult", seconds, toolCallId="a", isError=False)]
        for seconds, expected in ((60, [("/w/shop/cart.ts", ["Fix the cart", "Pay"])]), (4000, [])):
            other = self.write("other_%s.jsonl" % self.OTHER, [dict(type="session", cwd="/w/shop"), TASK] + edit(seconds))
            meta = {"p1": dict(provider="omp", persistence=dict(nativeHandle=other))}
            self.assertEqual(self.look([TASK] + edit(60), ([self.paseo("omp")], ""), metas=meta)["shared"], expected)


class Costs(Files):
    def test_subagents_and_side_calls_count_once(self):
        side = dict(type="model_usage", id="side", timestamp=at(10), usage=dict(cost=dict(total=.25)))
        first = said(20, usd=1.0)
        main = self.write("s.jsonl", [TASK, first, side])
        self.write("s/Child.jsonl", [said(15, usd=2.0)])
        self.write("s/Child/Child.Grandchild.jsonl", [said(12, usd=4.0)])
        self.write("s/changes.jsonl", [said(12, usd=100.0)])  # not an agent
        fork = self.write("fork.jsonl", [TASK, first, said(5, usd=8.0)])
        children = whodo.child_logs(main[:-6])
        self.assertEqual(sorted(map(os.path.basename, children)), ["Child.Grandchild.jsonl", "Child.jsonl"])
        collector = whodo.Collector()
        self.assertEqual(collector.spent([main], "")[0], 1.25)
        self.assertEqual(collector.spent(children, "")[0], 6.0)
        collector.spent([main], "")  # reading again adds nothing
        collector.spent([fork], "")
        self.assertEqual(sum(collector.ledger.hours.values()), 15.25)  # the record both share is counted once

    def test_today_begins_at_midnight_in_every_zone(self):
        """In Kathmandu a day begins at 18:15 UTC."""
        c = whodo.Costs(self.write("s.jsonl", []), whodo.Ledger())
        c.update()
        day = at(86400)[:10]
        for i, (clock, usd) in enumerate((("18:14:59", 1), ("18:15:00", 2), ("23:59:59", 4))):
            c.add(dict(id=str(i), timestamp="%sT%s.5Z" % (day, clock), usage=dict(cost=dict(total=usd))))
        for wrong in ("9999", "2026-13-01T00:00:00Z", 5, None):
            c.add(dict(id="x", timestamp=wrong, usage=dict(cost=dict(total=100))))
        self.assertEqual(sum(usd for when, usd in c.ledger.hours.items() if when >= whodo.quarter(day + "T18:15")), 6)
        self.assertEqual(sum(c.ledger.by_hour(whodo.quarter(day + "T18:15"))), 6)
        old = (datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=3)).strftime("%Y-%m-%dT%H:00")
        c.ledger.hours[old], c.ledger.seen[old] = 5, {1}
        c.ledger.roll()
        self.assertFalse(old in c.ledger.hours or old in c.ledger.seen)

    def test_only_open_turns_are_at_work(self):
        self.assertTrue(whodo.at_work(self.write("a.jsonl", [said(5), started("a", "bash", 4)])))
        self.assertFalse(whodo.at_work(self.write("b.jsonl", [said(5, "stop")])))
        self.assertFalse(whodo.at_work(self.write("c.jsonl", [said(5), event("session_exit", 1)])))


class Load(unittest.TestCase):
    def rounds(self, *rounds):
        """CPU percent per process after each round of 1 second; a process is (parent, own seconds, seconds of ended children)."""
        collector, out = whodo.Collector(), []
        with mock.patch.object(whodo, "cpu_ticks", lambda: [0, 0, 0, 0]), mock.patch.object(whodo.time, "monotonic", iter(range(99)).__next__):
            for processes in rounds:
                procs = {p: dict(ppid=v[0], spent=v[1], reaped=v[2], cpu=0) for p, v in processes.items()}
                collector.measure(procs)
                out.append({p: round(v["cpu"]) for p, v in procs.items()})
        return out

    def test_short_jobs_belong_to_who_started_them(self):
        self.assertEqual(self.rounds({1: (0, 0, 0)}, {1: (0, 0, .8)})[-1], {1: 80})

    def test_a_long_job_is_not_counted_again_when_it_ends(self):
        running = {1: (0, 0, 0), 2: (1, 0, 0), 3: (2, 60, 0)}
        self.assertEqual(self.rounds(running, {**running, 3: (2, 61, 0)}, {1: (0, 0, 61.5)})[1:], [{1: 0, 2: 0, 3: 100}, {1: 50}])

    def test_time_collected_a_round_late(self):
        self.assertEqual(self.rounds({1: (0, 0, 0), 2: (1, 60, 0)}, {1: (0, 0, 0)}, {1: (0, 0, 60)})[1:], [{1: 0}, {1: 0}])


class Limits(unittest.TestCase):
    def report(self, *accounts, provider="anthropic"):
        """`accounts`: per account its limits, (hours, share used, hours until it renews[, tier])."""
        limit = lambda hours, used, left, tier=None: dict(
            window=dict(durationMs=hours * 3600000, resetsAt=(1000 + left * 3600) * 1000), amount=dict(usedFraction=used), scope=dict(tier=tier))
        return dict(reports=[dict(provider=provider, metadata=dict(email="a%d*" % i, subscriptionPlan="Pro"), limits=[limit(*one) for one in limits])
                             for i, limits in enumerate(accounts)])

    def test_accounts_count_together(self):
        limits = whodo.limits_of(self.report([(5, .9, 1), (168, 1.2, 30), (168, .2, 30, "fable")], [(5, .1, 2), (168, 1, 9)]), 1000)
        self.assertEqual([p["name"] for p in limits], ["Claude"])
        self.assertEqual([(key // 3600, tier, round(used), renews) for key, tier, used, renews in whodo.used_together(limits[0])],
                         [(5, "", 50, 1000 + 3600), (168, "", 100, 1000 + 9 * 3600), (168, "fable", 20, 0)])

    def test_providers_keep_their_order(self):
        reports = [r for name in ("venice", "openai-codex", "anthropic") for r in self.report([(5, .1, 1)], provider=name)["reports"]]
        self.assertEqual([p["name"] for p in whodo.limits_of(dict(reports=reports), 0)], ["Claude", "Codex", "Venice"])

    def test_a_window_that_renewed_since_is_empty(self):
        limits = whodo.limits_of(self.report([(5, .9, 1)]), 1000 + 2 * 3600)
        self.assertEqual(limits[0]["accounts"][0]["windows"][0]["used"], 0)

    def test_what_is_no_limit_is_left_out(self):
        balance = dict(provider="venice", limits=[dict(window=None, amount=dict(remaining=1.2, unit="usd")), dict(amount=None)], metadata=None)
        self.assertEqual(whodo.limits_of(dict(reports=[balance, dict(provider="x")]), 0), [])
        self.assertEqual(whodo.limits_of({}, 0), [])

    def test_the_user_hears_of_it_only_when_all_accounts_are_nearly_used_up(self):
        look = lambda *accounts: dict(agents=[], others=[], mem_free=90, disk_free=500, disk_total=900,
                                      limits=whodo.limits_of(self.report(*accounts), 1000))
        self.assertEqual(whodo.notices(look([(5, 1, 1)], [(5, .1, 1)])), [])
        with mock.patch.object(whodo.time, "time", lambda: 1000):
            self.assertEqual(whodo.notices(look([(5, 1, 3)], [(5, .9, 2)])),
                             [(True, "Claude 5 h limit almost used up", "95% used, next reset in 2 h")])
            both = whodo.news(look([(5, .95, 3), (168, .95, 90)]))
        self.assertEqual(len(both), 2)  # one does not hide the other

    def test_a_missing_omp_is_no_problem(self):
        collector = whodo.Collector()
        for answer in (FileNotFoundError(), "", "[1]", "oops", '{"reports": [1]}'):
            collector.asked = 0
            with mock.patch.object(whodo, "run", side_effect=[answer]):
                collector.ask_limits()
                whodo.wait([collector.asking])
                self.assertEqual(collector.ask_limits(), [])


class System(unittest.TestCase):
    """Against the real system the tests run on."""

    def start(self, command, **options):
        child = subprocess.Popen(command, **options)
        self.addCleanup(child.wait)
        self.addCleanup(child.kill)
        return child

    def test_a_process_and_what_it_leaves_to_its_parent(self):
        reaped = lambda: whodo.processes()[0][os.getpid()]["reaped"]
        before = reaped()
        child = self.start([sys.executable, "-c", "import time\nwhile time.process_time() < .6: pass\nprint(1, flush=True)\ntime.sleep(60)"],
                           stdout=subprocess.PIPE)
        self.addCleanup(child.stdout.close)
        child.stdout.readline()
        procs, kids = whodo.processes()
        seen = procs[child.pid]
        self.assertEqual(seen["ppid"], os.getpid())
        self.assertIn(child.pid, kids[os.getpid()])
        self.assertAlmostEqual(seen["spent"], .6, delta=.2)
        self.assertTrue(.001 < seen["mem"] < 1 and 0 <= seen["age"] < 60, seen)
        self.assertIn("process_time", seen["args"])
        child.kill()
        child.wait()
        self.assertAlmostEqual(reaped() - before, .6, delta=.3)

    def test_the_machine(self):
        first = whodo.cpu_ticks()
        time.sleep(.3)
        self.assertGreater(sum(whodo.cpu_ticks()), sum(first))
        self.assertTrue(0 < whodo.memory_free() <= 100)

    def test_the_terminal_of_a_process(self):
        ours, theirs = os.openpty()
        self.addCleanup(os.close, ours)
        with tempfile.TemporaryDirectory() as home:
            inside = subprocess.Popen(["/bin/sleep", "60"], stdin=theirs, stdout=theirs, stderr=theirs, start_new_session=True,
                                      preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0))
            self.addCleanup(lambda: (inside.kill(), inside.wait()))
            device = os.ttyname(theirs)
            os.close(theirs)
            outside = self.start(["/bin/sleep", "60"], stdin=subprocess.DEVNULL, start_new_session=True)
            time.sleep(.2)
            ttys = whodo.terminals([inside.pid, outside.pid])
            self.assertEqual(ttys, {inside.pid: device[5:]})
            note = home + "/.omp/agent/terminal-sessions/" + device[5:].replace("/", "-")  # as omp names it
            os.makedirs(os.path.dirname(note))
            log = home + "/s_%s.jsonl" % WithoutPaseo.ID
            with open(note, "w") as f:
                f.write("/w/shop\n%s\n" % log)
            with mock.patch.object(whodo, "HOME", home):
                self.assertEqual(whodo.noted_sessions(ttys, {inside.pid: dict(age=5)}), {inside.pid: log})

    @unittest.skipIf(whodo.MAC, "macOS does not show it for its own programs")
    def test_an_idle_omp_is_found_by_its_agent_id(self):
        first = self.start(["omp", "60"], executable="/bin/sleep", env=dict(PASEO_AGENT_ID="agent-1"))
        time.sleep(.1)
        self.start(["omp", "61"], executable="/bin/sleep", env=dict(PASEO_AGENT_ID="agent-1"))
        self.assertEqual(whodo.Collector().owner_pids(whodo.processes()[0])["agent-1"], first.pid)

    @unittest.skipIf(whodo.MAC, "ps does it")
    def test_an_ended_process_is_not_a_job(self):
        child = self.start(["/bin/true"])
        time.sleep(.3)
        args = whodo.processes()[0][child.pid]["args"]
        self.assertEqual((args, whodo.helper(args)), ("[true] <defunct>", True))

    def test_a_closed_paseo_is_told_from_a_broken_one(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        for said, expected in (('{"error": {"code": "DAEMON_NOT_RUNNING"}}', "not running"), ("boom", "not responding")):
            with open(folder.name + "/paseo", "w") as f:
                f.write("#!/bin/sh\necho '%s' >&2\nexit 1\n" % said)
            os.chmod(folder.name + "/paseo", 0o755)
            done = subprocess.run([sys.executable, SOURCE], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  env=dict(os.environ, PATH=folder.name + ":/usr/bin:/bin", HOME=folder.name))
            self.assertEqual((done.returncode, done.stdout), (1, b""))
            self.assertIn(expected, done.stderr.decode())

    def test_every_way_to_start_omp(self):
        for args, expected in (("omp --mode rpc-ui", "omp --mode rpc-ui"), ("/opt/homebrew/bin/omp", "omp"), ("bun /usr/local/bin/omp -p", "omp -p"),
                               ("/a/bun.exe /b/@oh-my-pi/pi-coding-agent/dist/cli.js __omp_worker_daemon", "omp __omp_worker_daemon"),
                               ("bun /home/me/omp.ts", "bun /home/me/omp.ts"), ("cat /usr/local/bin/omp", "cat /usr/local/bin/omp")):
            self.assertEqual(whodo.plain_args(args), expected)


class Actions(unittest.TestCase):
    """Messages and stops reach a real agent, so nothing but the user's own answer may send one."""

    def setUp(self):
        self.screen = s = whodo.Screen.__new__(whodo.Screen)
        agents = [dict(id=i, full="full-" + i, name="Agent " + i, project="Shop", group=g, doing="", tools=[], cpu=0, history=[0], usd=0, quiet=0,
                       question="", requests=[], ended="2026-01-01T00:00:00Z")
                  for i, g in (("a", "working"), ("b", "working"), ("c", "idle"))]
        s.view = s.data = dict(agents=agents, others=[])
        s.detail = s.ask = s.draft = s.summary = s.away = None
        s.help, s.typing, s.answered, s.machines, s.collector = False, False, set(), {}, types.SimpleNamespace()
        s.groups, s.fresh, s.welcome = {}, {}, False
        s.query, s.selected, s.moved, s.scroll, s.said_until = "", "b", True, 0, 0
        s.kept, s.wake = dict(sort=0, idle=True, alerts=False, last=time.time(), lang=""), threading.Event()
        s.win = types.SimpleNamespace(getmaxyx=lambda: (40, 120))
        s.waiting = lambda: None
        self.sent, self.code = [], 0
        for patch in (mock.patch.object(whodo.subprocess, "run", self.run_command),
                      mock.patch.object(whodo.threading, "Thread", lambda target, args, daemon: types.SimpleNamespace(start=lambda: target(*args)))):
            patch.start()
            self.addCleanup(patch.stop)

    def run_command(self, command, **options):
        self.sent.append(command)
        return types.SimpleNamespace(returncode=self.code)

    def keys(self, *keys):
        for key in keys:
            self.screen.press(key)

    def later(self):
        self.screen.ask["at"] -= 1

    def test_message_goes_to_the_selected_agent(self):
        self.keys("m", *"-run the tests", "\n")
        self.later()
        self.assertEqual(self.sent, [])
        self.screen.selected = "a"  # the list moving under the question changes nothing
        self.keys("y")
        self.assertEqual(self.sent, [["paseo", "send", "--no-wait", "--behavior", "steer", "--prompt=-run the tests", "full-b"]])

    def test_other_keys_send_nothing(self):
        self.keys("x")
        self.later()
        self.keys("\n", "x", "n", " ", "q")
        self.assertEqual(self.sent, [])
        self.keys("\x1b")
        self.assertIsNone(self.screen.ask)

    def test_a_paste_cannot_answer(self):
        self.keys("m", *"hello", "\n", *"yes yyy")
        self.assertEqual(self.sent, [])

    def test_stop(self):
        self.keys("x")
        self.later()
        self.keys("y")
        self.assertEqual(self.sent, [["paseo", "stop", "full-b"]])

    def asks(self, *texts):
        self.screen.data["agents"][1]["requests"] = [dict(id="req-%d" % i, tool="bash", text=text, complete="elided" not in text) for i, text in enumerate(texts, 1)]

    def test_an_answer_goes_to_the_request_on_the_screen(self):
        self.asks("touch one", "touch two")
        self.keys("a")
        self.assertEqual(self.screen.request_page(self.screen.ask), ["touch one"])
        self.asks("something else")  # a refresh while the question is open
        self.later()
        self.keys("y")
        self.assertEqual(self.sent, [["paseo", "permit", "allow", "full-b", "req-1"]])
        self.asks("touch one", "touch two")  # Paseo still lists the first
        self.keys("a")
        self.assertEqual(self.screen.request_page(self.screen.ask), ["touch two"])
        self.later()
        self.keys("n")
        self.assertEqual(self.sent[1:], [["paseo", "permit", "deny", "full-b", "req-2"]])
        self.keys("a")
        self.assertIsNone(self.screen.ask)

    def test_only_a_clear_yes_allows(self):
        self.asks("touch one")
        self.keys("a", "y")  # too fast to have read it
        self.screen.request_page(self.screen.ask)
        self.keys("y")
        self.later()
        self.keys("\n", " ", "a", "m", "x", "q", "\x1b")
        self.assertEqual(self.sent, [])
        self.assertIsNone(self.screen.ask)

    def test_a_long_request_is_read_to_its_end_first(self):
        self.asks("\n".join("echo %d" % i for i in range(60)) + "\nrm -rf /precious")
        self.keys("a")
        self.assertNotIn("rm -rf /precious", self.screen.request_page(self.screen.ask))
        self.later()
        self.keys("y")
        self.assertEqual(self.sent, [])
        self.keys(whodo.curses.KEY_END)  # goes one page, 30 lines; the last one is number 61
        self.assertNotIn("rm -rf /precious", self.screen.request_page(self.screen.ask))
        self.keys(whodo.curses.KEY_END)
        self.assertIn("rm -rf /precious", self.screen.request_page(self.screen.ask))
        self.keys("y")
        self.assertEqual(len(self.sent), 1)

    def test_a_request_known_in_part_cannot_be_allowed(self):
        self.asks("echo 1; echo[…4912ch elided…]")
        self.keys("a")
        self.screen.request_page(self.screen.ask)
        self.later()
        self.keys("y")
        self.assertEqual(self.sent, [])
        self.keys("n")
        self.assertEqual(self.sent, [["paseo", "permit", "deny", "full-b", "req-1"]])

    def test_nothing_hides_in_a_request(self):
        self.screen.win.getmaxyx = lambda: (40, 60)
        shown = self.screen.whole("# just a comment\nrm\x1b[8m a\u202eb\u200b\n" + "x" * 200 + "END\n" + "漢" * 100 + "END")
        self.assertEqual(shown[:2], ["# just a comment", "rm\\x1b[8m a\\u202eb\\u200b"])
        self.assertTrue(all(whodo.cells(line) <= 56 for line in shown))
        self.assertEqual("".join(shown[2:]), "x" * 200 + "END" + "漢" * 100 + "END")

    def test_an_answer_that_failed_can_be_repeated(self):
        self.asks("touch one")
        self.code = 1
        self.keys("a")
        self.screen.request_page(self.screen.ask)
        self.later()
        self.keys("y")
        self.assertFalse(self.screen.said_well)
        self.keys("a")
        self.assertEqual(self.screen.ask["request"]["id"], "req-1")

    def test_a_request_shows_every_character(self):
        for hidden, shown in (("rm \u202eab", "\\u202e"), ("a\u200bb", "\\u200b"), ("a\ufe0fb", "\\ufe0f"), ("\U0001f5a5", "\\u1f5a5"), ("a\x1b[2J", "\\x1b"), ("a\rb", "\\x0d")):
            self.assertIn(shown, whodo.visible(hidden))
            self.assertEqual(whodo.steady(whodo.visible(hidden)), whodo.visible(hidden))
        self.assertEqual(whodo.visible("çığ 店 é\n🎉"), "çığ 店 é\n🎉")

    def test_drafts_and_answers_belong_to_one_machine(self):
        one, two = (dict(machine=m, full="same") for m in ("one", "two"))
        self.assertNotEqual(self.screen.whose(one, "r"), self.screen.whose(two, "r"))

    def test_a_notification_is_sent_once_and_names_no_command(self):
        agent = dict(id="a", name="Pay", group="needs", doing="Needs your permission", question="rm -r secret", failing=False)
        s = dict(agents=[agent], others=[], limits=[], mem_free=50, disk_free=50, disk_total=100)
        self.assertEqual(whodo.news(s), {("a", "Needs your permission"): "Pay: Needs your permission"})
        full = [whodo.news(dict(s, disk_free=free)).keys() for free in (1.0, .9)]
        self.assertEqual(full[0], full[1])

    def test_two_windows_keep_each_others_choices(self):
        for change in (dict(sort=2, last=9e9), dict(alerts=True, last=8e9)):
            whodo.save_state(change)
        kept = whodo.load_state()
        os.remove(whodo.STATE)
        self.assertEqual((kept["sort"], kept["alerts"], kept["last"]), (2, True, 9e9))

    def test_a_question_cannot_be_allowed(self):
        listed = [dict(id="1", agentId="b", name="OMP ask", description="Which database?"),
                  dict(id="2", agentId="b", name="bash", description="Command: a\nb")]
        with mock.patch.object(whodo, "run", lambda *command: json.dumps(listed)):
            self.assertEqual(whodo.Collector().questions()["b"][1], dict(id="2", tool="bash", text="a\nb"))
        self.screen.data["agents"][1]["question"] = "Which database?"
        self.keys("a")
        self.assertIsNone(self.screen.ask)

    def test_idle_agents_cannot_be_stopped(self):
        self.screen.selected = "c"
        self.keys("x")
        self.assertIsNone(self.screen.ask)

    def test_a_failed_message_is_kept(self):
        self.code = 1
        self.keys("m", *"hello", "\n")
        self.later()
        self.keys("y")
        self.assertFalse(self.screen.said_well)
        self.keys("m")
        self.assertEqual(self.screen.ask["text"], "hello")
        self.code = 0
        self.keys(*" world", "\n")
        self.later()
        self.keys("y", "m")
        self.assertEqual((self.sent[-1][-2], self.screen.ask["text"]), ("--prompt=hello world", ""))

    def test_hidden_results_are_counted(self):
        s = self.screen
        s.view["agents"] += [dict(s.view["agents"][2], id=i, new=True, quiet=n) for n, i in enumerate("jihgfed")]
        title = lambda w: "".join(part[1] for part in s.group_heading("idle", "IDLE", s.agents(), w)).rstrip("─")
        self.assertEqual(title(100), "○ IDLE8")  # all of them are shown
        s.kept["idle"] = False
        self.assertEqual([a["id"] for a in s.agents()], ["a", "b", *"jihgf"])  # the latest results stay
        s.view["agents"][3]["ended"] = None  # j: nobody knows when
        self.assertEqual([a["id"] for a in s.agents()], ["a", "b", *"ihgfe"])
        s.view["agents"][3]["ended"] = "2026-01-01T00:00:00Z"
        s.selected, s.kept["idle"] = "h", True
        self.keys("i")
        self.assertTrue(s.moved)  # it is still there, so the next key means the same agent
        self.assertEqual(title(100), "○ IDLE8  3 hidden, 2 not viewed, i to show")
        self.assertEqual(title(48), "○ IDLE8  3 hidden, 2 not viewed")
        self.assertIsNone(s.group_heading("needs", "NEEDS YOU", s.agents(), 100))

    def test_who_just_finished_stays_in_sight(self):
        s = self.screen
        s.kept["idle"], s.selected = False, "a"
        s.notice_finished()
        self.assertEqual([a["id"] for a in s.agents()], ["a", "b"])  # c was idle all along
        s.view["agents"][1]["group"] = "idle"
        s.notice_finished()
        s.notice_finished()
        self.assertEqual([a["id"] for a in s.agents()], ["a", "b"])
        s.fresh["b"] -= 61
        self.assertEqual([a["id"] for a in s.agents()], ["a"])
        s.selected = "b"  # nor does the one being looked at disappear
        self.assertEqual([a["id"] for a in s.agents()], ["a", "b"])
        s.kept["idle"] = True
        self.keys("i")
        self.assertEqual([a["id"] for a in s.agents()], ["a"])

    def test_opening_in_paseo(self):
        opened = []
        agent = self.screen.view["agents"][1]
        with mock.patch.object(whodo.subprocess, "Popen", lambda command, **options: opened.append(command[1:]) or types.SimpleNamespace(wait=lambda t: 1)):
            agent["server"] = ""
            self.keys("p")
            self.assertEqual(opened, [])
            agent["server"] = "srv_1"
            self.keys("p")
            self.assertFalse(self.screen.said_well)  # the system could not open it
            agent["server"] = "../x?a#b"  # as another machine might claim
            self.keys("p")
        self.assertEqual(opened, [["paseo://h/srv_1/agent/full-b"], ["paseo://h/..%2Fx%3Fa%23b/agent/full-b"]])
        self.assertEqual(self.sent, [])

    def test_an_agent_without_paseo_gets_no_orders(self):
        agent = self.screen.view["agents"][1]
        agent.update(alone=True, pid=5, group="needs")
        with mock.patch.object(whodo, "go_to", lambda pid: (pid == 5, "tmux main:1")):
            self.keys("m", "x", "a", "p")
        self.assertIsNone(self.screen.ask)
        self.assertEqual(self.sent, [])
        self.assertIn("tmux main:1", self.screen.said)

    def test_taps(self):
        s = self.screen
        s.zones = [(5, 0, 48, ("row", "a")), (9, 1, 12, "y"), (9, 12, 24, "n")]
        tap = lambda x, y, what=whodo.curses.BUTTON1_PRESSED: mock.patch.object(whodo.curses, "getmouse", lambda: (0, x, y, 0, what))
        for x, y, expected in ((2, 9, "y"), (12, 9, "n"), (30, 9, None), (3, 7, None), (20, 5, "\n")):
            with tap(x, y):
                self.assertEqual(s.tap(), expected)
        self.assertEqual(s.selected, "a")
        with tap(20, 5, whodo.curses.BUTTON4_PRESSED):
            self.assertEqual(s.tap(), whodo.curses.KEY_UP)
        s.detail = dict(id="a")
        with tap(20, 5, whodo.WHEEL_DOWN):
            s.tap()
        self.assertEqual(s.scroll, 3)

    def test_enter_opens_details(self):
        self.keys("\n")
        self.assertEqual(self.screen.detail["id"], "b")
        self.keys("q")
        self.assertIsNone(self.screen.detail)


class Configuration(unittest.TestCase):
    def read(self, text, lang="en"):
        os.makedirs(os.path.dirname(whodo.CONFIG), exist_ok=True)
        with open(whodo.CONFIG, "w", encoding="utf-8") as f:
            f.write(text)
        self.addCleanup(lambda: os.path.exists(whodo.CONFIG) and os.remove(whodo.CONFIG))
        with mock.patch.dict(whodo.RULES, load=[], wait=[], machine=[]), mock.patch.object(whodo, "LANG", lang):
            whodo.read_config()
            return dict(whodo.RULES)

    def test_the_example_works_once_uncommented(self):
        self.assertEqual(self.read(whodo.EXAMPLE), dict(load=[], wait=[], machine=[]))
        rules = self.read(re.sub(r"(?m)^# (?=\[|(?:match|name|about|ssh) = )|^#(?= +/)", "", whodo.EXAMPLE))
        self.assertEqual(rules["machine"], [dict(name="server", ssh="me@server.example.com")])
        self.assertEqual([r["name"] for r in rules["load"] + rules["wait"]], ["Nightly build", "Waiting to run tests"])
        self.assertEqual(rules["wait"][0]["match"], ["scripts/take-turn.sh", "/flock"])

    def test_language(self):
        text = "[load.x]\nmatch = 100%\nname = Build\nname.tr = Derleme\n"
        self.assertEqual([self.read(text, lang)["load"][0]["name"] for lang in ("en", "tr")], ["Build", "Derleme"])

    def test_mistakes_are_named(self):
        for text, expected in (("[lod.x]\n", "lod.x"), ("[load.x]\nmatc = a\n", "matc"), ("[wait.x]\nmatch = a\n", "name"), ("oops\n", "line: 1"),
                               ("[machine.x]\nname = x\n", "ssh"), ("[machine.x]\nssh = -oProxyCommand=boom\n", "~/.ssh/config"),
                               ("[machine.x]\nssh = a -p 22\n", "~/.ssh/config"), ("[machine.here]\nssh = a\n", "here"),
                               ("[machine.x]\nssh = a\n[machine.y]\nssh = b\nname = x\n", "'x'")):
            with self.assertRaises(whodo.ConfigError) as caught:
                self.read(text)
            self.assertIn(expected, str(caught.exception))


PASEO = """#!/bin/sh
echo "$MACHINE $*" >> "%(folder)s/calls"
[ -e "%(folder)s/closed-$MACHINE" ] && { echo '{"error":{"code":"DAEMON_NOT_RUNNING"}}' >&2; exit 1; }
case "$1" in
ls) echo '[{"id":"0000-same","shortId":"0000","name":"Agent of '$MACHINE'","status":"running","provider":"omp/a/b","cwd":"/shop","thinking":"high"}]' ;;
permit) [ "$2" = ls ] && echo '[]' ;;
stop) [ "$MACHINE" != two ] ;;
esac
"""
# Instead of connecting, runs what ssh would run over there; the greeting and the missing PATH are what real servers do.
SSH = """#!/bin/sh
for last; do target=$far; far=$last; done
[ "$target" = refused ] && { echo "Permission denied (publickey)." >&2; exit 255; }
[ "$target" = stranger ] && { echo "Host key verification failed." >&2; exit 255; }
[ "$target" = changed ] && { echo "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @
Host key verification failed." >&2; exit 255; }
[ "$target" = away ] && { echo "connect to host away port 22: Operation timed out" >&2; exit 255; }
[ "$target" = typo ] && { echo "ssh: Could not resolve hostname typo: Name or service not known" >&2; exit 255; }
[ "$target" = old ] && exit 127
echo "Welcome to $target"
MACHINE=$target exec sh -c "$far"
"""


class Machines(unittest.TestCase):
    """The real far end, in a process of its own, behind a stand-in for ssh."""

    def setUp(self):
        self.folder = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)  # the far end may still be writing its last line
        for name, text in (("ssh", SSH), ("paseo", PASEO % dict(folder=self.folder)), ("omp", "#!/bin/sh\nexit 1\n")):
            with open(os.path.join(self.folder, name), "w") as f:
                f.write(text)
            os.chmod(f.name, 0o755)
        for patch in (mock.patch.dict(os.environ, PATH=self.folder + ":" + os.environ["PATH"], HOME=self.folder), mock.patch.object(whodo, "EVERY", .2)):
            patch.start()
            self.addCleanup(patch.stop)

    def machine(self, name):
        machine = whodo.Machine(name, name)
        self.addCleanup(lambda: machine.pipe and machine.pipe.close())
        return machine.start()

    def until(self, condition, seconds=20):
        end = time.monotonic() + seconds
        while not condition():
            self.assertLess(time.monotonic(), end, "took too long")
            time.sleep(.05)

    def calls(self, word):
        with open(self.folder + "/calls") as f:
            return [line.strip() for line in f if word in line]

    def test_orders_reach_only_the_machine_of_the_agent(self):
        machines = {name: self.machine(name) for name in ("one", "two")}
        self.until(lambda: all(m.data for m in machines.values()))
        view = whodo.merged([(m.name,) + m.look() for m in machines.values()])
        self.assertEqual([(a["id"], a["name"], a["machine"]) for a in view["agents"]],
                         [("one/0000", "Agent of one", "one"), ("two/0000", "Agent of two", "two")])
        for agent in view["agents"]:  # both have the same id in Paseo, as on a copied server
            screen = whodo.Screen.__new__(whodo.Screen)
            screen.machines, screen.wake, screen.draft, screen.collector = machines, threading.Event(), None, types.SimpleNamespace()
            screen.carry_out(dict(kind="stop", agent=agent))
            self.assertEqual(screen.said_well, agent["machine"] == "one")  # it fails on "two", and that is told
        self.assertEqual(self.calls("stop"), ["one stop 0000-same", "two stop 0000-same"])

    def test_text_arrives_as_it_was_written(self):
        one = self.machine("one")
        self.until(lambda: one.data)
        self.assertTrue(one.act(["paseo", "send", "--prompt=$(touch x); 'a' \"b\" çığ", "id"]))
        self.assertEqual(self.calls("send"), ["one send --prompt=$(touch x); 'a' \"b\" çığ id"])

    def test_a_lost_connection_comes_back(self):
        one = self.machine("one")
        self.until(lambda: one.data)
        first = one.at
        self.assertFalse(one.act(["sh", "-c", "kill -9 $PPID"]))  # the far end dies while it works on an order
        self.until(lambda: one.problem)
        self.assertFalse(one.act(["paseo", "stop", "id"]))
        self.assertTrue(one.look()[0])  # for a minute the last known agents stay
        with mock.patch.object(whodo.time, "monotonic", lambda: first + 100):
            self.assertIsNone(one.look()[0])
        self.until(lambda: not one.problem and one.at > first)

    def test_limits_arrive_once_and_stay(self):
        with open(self.folder + "/omp", "w") as f:
            f.write("""#!/bin/sh
echo '{"reports":[{"provider":"anthropic","limits":[{"window":{"durationMs":18000000},"amount":{"usedFraction":0.4}}]}]}'
""")
        os.chmod(f.name, 0o755)
        one = self.machine("one")
        self.until(lambda: one.data and one.data["limits"])
        first = one.at
        self.until(lambda: one.at > first + .5)
        view = whodo.merged([("here", None, "Paseo is not running"), ("one",) + one.look()])
        self.assertEqual([(p["name"], p["accounts"][0]["windows"][0]["used"]) for p in view["limits"]], [("Claude", 40)])

    def test_problems_are_told_apart(self):
        open(self.folder + "/closed-one", "w").close()
        for name, expected in (("one", "Paseo is not running"), ("refused", "ssh-copy-id refused"), ("old", "Python 3.9"), ("away", "not reachable"), ("typo", "not reachable"),
                               ("stranger", "Connect once: ssh stranger"), ("changed", "identity changed")):
            machine = self.machine(name)
            self.until(lambda: machine.problem != "connecting…")
            self.assertIsNone(machine.look()[0])
            self.assertIn(expected, machine.problem)

    def add(self, *args):
        """(exit code, what it said, the configuration afterwards) of whodo --add-machine."""
        done = subprocess.run([sys.executable, SOURCE, "--add-machine"] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              env=dict(os.environ, XDG_CONFIG_HOME=self.folder))
        path = self.folder + "/whodo/config.ini"
        if not os.path.exists(path):
            return done.returncode, done.stdout.decode(), None
        with open(path) as f:
            return done.returncode, done.stdout.decode(), f.read()

    def test_adding_a_machine(self):
        self.assertEqual(self.add("refused")[::2], (1, None))  # nothing is written for a machine that does not work
        self.assertIn("no computer has this address: typo", self.add("typo")[1])
        os.mkdir(self.folder + "/whodo")
        with open(self.folder + "/whodo/config.ini", "w") as f:
            f.write("# mine\n[load.x]\nmatch = a\nname = b")  # no line end
        code, said, text = self.add("me@web.example.com")
        self.assertEqual((code, text), (0, "# mine\n[load.x]\nmatch = a\nname = b\n\n[machine.web]\nssh = me@web.example.com\n"), said)
        self.assertIn("Open agents: 1", said)
        self.assertEqual(self.add("me@web.example.com")[::2], (0, text))  # once is enough
        for wrong in (("other", "web"), ("-oProxyCommand=boom",), ("a b",)):
            self.assertEqual(self.add(*wrong)[::2], (2, text))
        open(self.folder + "/closed-me@10.0.0.7", "w").close()  # Paseo may be started later
        code, said, text = self.add("me@10.0.0.7", "my.server")
        self.assertTrue(text.endswith("\n\n[machine.my.server]\nssh = me@10.0.0.7\n"), said)
        with open(self.folder + "/whodo/config.ini") as f, mock.patch.dict(whodo.RULES, load=[], wait=[], machine=[]):
            whodo.read_config(f.read())
            self.assertEqual([m["name"] for m in whodo.RULES["machine"]], ["web", "my.server"])

    def test_unchanged_facts_are_sent_once_and_kept(self):
        one = whodo.Machine("one", "one")
        full = dict.fromkeys(("name", "full", "server", "project", "doing", "question", "note", "task", "asked", "model"), "A")
        full.update(dict.fromkeys(("mem", "quiet", "context", "subs_total"), 0), group="working", steps=[[None, "bash", "ls"]],
                    **dict.fromkeys(("failing", "stuck", "found", "new", "alone", "priced"), False), **dict.fromkeys(whodo.NULLABLE + ("pid",)))
        full.update({key: [] for key in ("jobs", "requests", "tools", "services", "subagents", "shared")})
        look = lambda *agents: json.dumps(dict(look=dict(cpu=1, disk_free=1, disk_total=2, mem_free=50, today=None, limits=[], off="", omp=True, time="", hourly=[],
                                                         others=[], agents=agents))).encode()
        one.hear(look(dict(full, id="a", cpu=1)))
        one.hear(look(dict(id="a", cpu=2)))
        self.assertEqual(one.look()[0]["agents"], [dict(full, id="a", cpu=2, history=[2])])
        self.assertEqual(one.look()[0]["agents"][0]["history"], [2, 2])
        for wrong in (dict(cpu="2"), dict(group="new"), dict(steps=[[1, 2]]), dict(name=None), dict(usd="1")):
            with self.assertRaises((ValueError, TypeError)):  # another version, or a broken one
                one.hear(look(dict(full, id="a", cpu=2, **wrong) if "cpu" not in wrong else dict(full, id="a", **wrong)))
        broken = dict(full, id="b")
        del broken["failing"]
        with self.assertRaises(ValueError):
            whodo.Machine("two", "two").hear(look(broken))
        one.rows = {}
        one.hear(look())
        self.assertEqual(one.look()[0]["agents"], [])

    def test_a_silent_connection_is_given_up(self):
        one = whodo.Machine("one", "one")
        one.data, one.at, one.problem = dict(agents=[], others=[], cpu=0), 1000, ""
        one.process, ended = types.SimpleNamespace(terminate=lambda: ended.append(1)), []
        for now, shown, problem in ((1040, True, False), (1050, True, True), (1100, False, True)):
            with mock.patch.object(whodo.time, "monotonic", lambda: now):
                data, said = one.look()
            self.assertEqual((bool(data), bool(said), bool(ended)), (shown, problem, now == 1100))


class Words(unittest.TestCase):
    def test_every_text_is_translated(self):
        with open(SOURCE, encoding="utf-8") as f:
            calls = [n for n in ast.walk(ast.parse(f.read())) if isinstance(n, ast.Call) and getattr(n.func, "id", "") == "tx"]
        used = {n.args[0].value for n in calls if isinstance(n.args[0], ast.Constant)}
        self.assertEqual(used ^ set(whodo.TURKISH), set())
        fields = lambda text: sorted(re.findall(r"%[\d.]*[sdf]", text.replace("%%", "")))
        for english, turkish in whodo.TURKISH.items():
            self.assertEqual(fields(english), fields(turkish), english)

    def test_shell_commands(self):
        for command, expected in (("cd /a && git diff | head", "Reading code and logs"), ("cd /a; pnpm test cart", "Running tests"),
                                  ("X=1 python3 - <<'E'\nadb\nE", "Running a script"), ("git commit -m 'x'", "Saving its changes"),
                                  ("cat > a.md <<'E'", "Preparing files"), ("ffmpeg -i a b", "Running a command")):
            self.assertEqual(whodo.purpose(command), expected, command)

    def test_names_of_other_load(self):
        for args, expected in (("[kworker/0:1-events]", "Linux kernel"), ("nginx: worker process", "nginx"), ("(Paseo Helper)", "Paseo"),
                               ("omp -p", "omp (other sessions)"), ("/opt/google/chrome/chrome --type=gpu", "chrome")):
            self.assertEqual(whodo.other_name(dict(args=args, ppid=0), {}), expected)

    def test_numbers_follow_the_region(self):
        for decimal, thousands, expected in ((".", ",", ("$1,818", "$9.15")), (",", ".", ("$1.818", "$9,15"))):
            with mock.patch.multiple(whodo, DECIMAL=decimal, THOUSANDS=thousands):
                self.assertEqual((whodo.money(1818.2), whodo.money(9.15)), expected)


if __name__ == "__main__":
    unittest.main()
