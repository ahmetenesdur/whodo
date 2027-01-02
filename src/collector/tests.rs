use std::sync::Mutex;

use serde_json::json;

use super::*;
use crate::logs::tests::{Folder, at, called, claude, event, message, ms, opencode as opencode_says, said, started, task};
use crate::sys::Proc;

mod week;

const ID: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883830";
const OTHER: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883831";

/// What the made-up computer says.
#[derive(Default)]
struct Facts {
    procs: Vec<(i32, Proc)>,
    listing: Option<Result<Value, &'static str>>,
    permits: String,
    asked: Vec<String>,
    /// What Claude Code and Codex answer.
    claude: Option<Vec<Value>>,
    codex: Vec<Value>,
    /// What OpenCode's server answers, and what was asked for.
    opencode: Option<Vec<Value>>,
    wish: Option<Wish>,
    files: Vec<(i32, String)>,
    variables: Vec<(i32, &'static str, String)>,
    /// Where processes work, if not in the shop.
    folders: Vec<(i32, &'static str)>,
    rest: (Rest, Vec<sys::rest::Waker>),
    engine: Engine,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Facts>>);

impl World for Fake {
    fn processes(&self, _: &[i32]) -> Procs {
        self.0.lock().unwrap().procs.iter().cloned().collect()
    }
    fn cpu_ticks(&self) -> [u64; 4] {
        [0; 4]
    }
    fn open_files(&self, pids: &[i32]) -> Vec<(i32, String)> {
        self.0.lock().unwrap().files.iter().filter(|(pid, _)| pids.contains(pid)).cloned().collect()
    }
    fn variable(&self, pid: i32, name: &str) -> Option<String> {
        self.0.lock().unwrap().variables.iter().find(|(p, n, _)| (*p, *n) == (pid, name)).map(|(_, _, v)| v.clone())
    }
    fn folder(&self, pid: i32) -> Option<String> {
        Some(self.0.lock().unwrap().folders.iter().find(|(p, _)| *p == pid).map_or("/w/shop", |(_, folder)| folder).into())
    }
    fn claude(&self, _: Option<PathBuf>) -> direct::Question {
        let said = self.0.lock().unwrap().claude.clone();
        Box::new(|| said)
    }
    fn codex(&self, _: PathBuf) -> direct::Question {
        let said = self.0.lock().unwrap().codex.clone();
        Box::new(|| Some(said))
    }
    fn opencode(&self, _: opencode::Service, _: [PathBuf; 2], wish: Wish, _: Arc<Vec<Value>>) -> direct::Question {
        let mut facts = self.0.lock().unwrap();
        facts.wish = Some(wish);
        let said = facts.opencode.clone();
        Box::new(|| said)
    }
    fn terminal(&self, pid: i32) -> Option<String> {
        (pid == 10).then(|| "ttys001".into())
    }
    fn memory_free(&self) -> Option<i64> {
        Some(50)
    }
    fn rest(&self) -> Box<dyn FnOnce() -> (Rest, Vec<sys::rest::Waker>) + Send> {
        let rest = self.0.lock().unwrap().rest.clone();
        Box::new(|| rest)
    }
    fn paseo(&self, args: &[&str]) -> Answer {
        let mut facts = self.0.lock().unwrap();
        facts.asked.push(args.join(" "));
        if args[0] == "permit" {
            return Answer::Said(facts.permits.clone());
        }
        if args[0] == "inspect" {
            let asks: Value = serde_json::from_str(&facts.permits).unwrap();
            let of_it = list(&asks).filter(|ask| ask["agentId"] == args[1]).map(|ask| json!({"id": ask["id"], "tool": ask["name"]}));
            return Answer::Said(json!({"PendingPermissions": of_it.collect::<Vec<_>>()}).to_string());
        }
        match &facts.listing {
            None => Answer::Missing,
            Some(Ok(rows)) => Answer::Said(rows.to_string()),
            Some(Err(why)) => Answer::Failed(why.to_string()),
        }
    }
    fn usage(&self) -> Box<dyn FnOnce() -> String + Send> {
        Box::new(|| "{}".into())
    }
    fn arguments(&self, pid: i32) -> Vec<String> {
        let facts = self.0.lock().unwrap();
        facts.procs.iter().find(|(p, _)| *p == pid).map_or(vec![], |(_, p)| p.args.split(' ').map(str::to_owned).collect())
    }
    fn containers(&self) -> Engine {
        self.0.lock().unwrap().engine.clone()
    }
}

struct Home {
    folder: Folder,
    facts: Fake,
    collector: Collector,
}

fn proc(args: &str, age: f64) -> Proc {
    Proc { ppid: 1, age, mem: 0.1, args: args.into(), ..Proc::default() }
}

/// A home folder with one omp in a terminal, whose session has this log.
fn home(log: &[Value]) -> Home {
    crate::lang::set(crate::lang::Lang::En);
    let folder = Folder::new();
    let folders = Folders {
        home: folder.0.clone(),
        paseo: folder.0.join(".paseo"),
        claude: folder.0.join("claude"),
        codex: folder.0.join("codex"),
        opencode: folder.0.join("opencode"),
        opencode_config: folder.0.join("opencode-config"),
        app: folder.0.join("app.json"),
    };
    let path = folder.write(&session_file(), &[&[json!({"type": "session", "cwd": "/w/shop"})], log].concat());
    folder.write(".omp/agent/terminal-sessions/ttys001", &[json!("/w/shop"), json!(path.to_str().unwrap())]);
    let facts = Fake::default();
    facts.0.lock().unwrap().procs = vec![(10, proc("omp", 600.0))];
    facts.0.lock().unwrap().permits = "[]".into();
    let collector = Collector::new(Box::new(facts.clone()), folders);
    Home { folder, facts, collector }
}

fn session_file() -> String {
    format!(".omp/agent/sessions/-shop/2026_{ID}.jsonl")
}

impl Home {
    fn facts(&self) -> std::sync::MutexGuard<'_, Facts> {
        self.facts.0.lock().unwrap()
    }

    /// An agent in Paseo, with what Paseo keeps about it.
    fn paseo(&self, id: &str, provider: &str, meta: Value) {
        let row = json!({"id": id, "shortId": id, "status": "running", "name": "Pay", "cwd": "/w/shop", "provider": format!("{provider}/x"), "thinking": "high"});
        let mut facts = self.facts();
        match &mut facts.listing {
            Some(Ok(Value::Array(rows))) => rows.push(row),
            other => *other = Some(Ok(json!([row]))),
        }
        self.folder.write(&format!(".paseo/agents/shop/{id}.json"), &[meta]);
    }

    fn look(&mut self) -> Snapshot {
        self.collector.snapshot().unwrap()
    }

    fn agent(&mut self) -> Agent {
        let mut agents = self.look().agents;
        assert_eq!(agents.len(), 1);
        agents.remove(0)
    }
}

fn bash(id: &str, ago: i64, command: &str) -> Value {
    message(
        "assistant",
        ago,
        json!({"stopReason": "toolUse", "content": [{"type": "toolCall", "id": id, "name": "bash", "arguments": {"command": command}}]}),
    )
}

#[test]
fn an_omp_in_a_terminal() {
    let a = home(&[task(), said(9, "toolUse", "x"), started("a", "bash", 5, json!({"command": "npm test"}))]).agent();
    assert_eq!((a.alone, a.full.as_str(), a.name.as_str(), a.project.as_str()), (true, ID, "Fix the cart", "Shop"));
    assert_eq!((a.group, a.doing.as_str(), a.pid), (Group::Working, "Running tests", Some(10)));
    let a = home(&[task(), said(9, "stop", "Done.")]).agent();
    assert_eq!((a.group, a.doing.as_str(), a.new), (Group::Idle, "Done, your turn (just now)", false));
    let failed = message("assistant", 60, json!({"stopReason": "error", "errorMessage": "No credit", "content": []}));
    let a = home(&[task(), failed]).agent();
    assert_eq!((a.group, a.doing.as_str(), a.note.as_str()), (Group::Needs, "Failed and stopped", "No credit"));
    let a = home(&[task(), bash("a", 9, "git push"), event("tool_approval_requested", 5, json!({"toolCallId": "a"}))]).agent();
    assert_eq!((a.group, a.question.as_str(), a.requests.len()), (Group::Needs, "git push", 0)); // only its terminal can answer
}

#[test]
fn what_is_no_session_of_its_own_is_left_out() {
    let count = |args: &str, age: f64| {
        let mut home = home(&[task()]);
        home.facts().procs = vec![(10, proc(args, age))];
        home.look().agents.len()
    };
    assert_eq!(count("omp --extension /tmp/paseo-omp-integration", 600.0), 0);
    assert_eq!(count("omp review the paseo integration", 600.0), 1); // a word about Paseo hides nobody
    assert_eq!(count("omp", -60.0), 0); // the note is from an omp that ran there before
    let mut new = home(&[]);
    assert_eq!(new.look().agents.len(), 0); // nothing asked yet
    new.folder.append(&session_file(), &(crate::logs::tests::line(&task()) + &crate::logs::tests::line(&said(5, "stop", "x"))));
    assert_eq!(new.agent().name, "Fix the cart");
}

#[test]
fn paseo_missing_closed_broken_or_there() {
    let mut both = home(&[task()]);
    assert_eq!(both.look().off, Off::No);
    both.facts().listing = Some(Err("DAEMON_NOT_RUNNING"));
    both.collector.look_again.store(true, Ordering::Release);
    assert_eq!(both.look().off, Off::Closed);
    both.facts().listing = Some(Err("boom"));
    both.collector.look_again.store(true, Ordering::Release);
    let s = both.look();
    assert_eq!((s.off, s.agents.len()), (Off::Broken, 1)); // the omp in a terminal stays
    let mut none = home(&[]);
    assert!(none.collector.snapshot().is_ok()); // omp is there
    for (said, expected) in
        [(Some(Err("DAEMON_NOT_RUNNING")), Trouble::Closed), (Some(Err("boom")), Trouble::Broken), (Some(Ok(json!(5))), Trouble::Broken)]
    {
        none.facts().listing = said;
        none.collector.look_again.store(true, Ordering::Release);
        assert_eq!(none.collector.snapshot().unwrap_err(), expected);
    }
    fs::remove_dir_all(none.folder.0.join(".omp")).unwrap();
    none.facts().listing = None;
    none.collector.look_again.store(true, Ordering::Release);
    assert_eq!(none.collector.snapshot().unwrap_err(), Trouble::Missing);
}

#[test]
fn paseo_is_asked_rarely_its_files_always() {
    let mut home = home(&[]);
    home.paseo("p1", "omp", json!({}));
    let asked = |home: &Home| home.facts().asked.iter().filter(|a| *a == "ls --json").count();
    assert_eq!(home.look().agents[0].group, Group::Working);
    home.folder.write(".paseo/agents/shop/p1.json", &[json!({"lastStatus": "idle"})]);
    assert_eq!((home.look().agents[0].group, asked(&home)), (Group::Idle, 1));
    home.folder.write(".paseo/agents/shop/p1.json", &[json!({"archivedAt": at(1)})]);
    assert_eq!((home.look().agents.len(), asked(&home)), (0, 1));
    home.paseo("p2", "omp", json!({})); // a new agent
    assert_eq!((home.look().agents.len(), asked(&home)), (2, 2));
    home.collector.look_again.store(true, Ordering::Release);
    home.look();
    home.look();
    assert_eq!(asked(&home), 3);
    home.collector.paseo.at = Some(clock::mono() - 31.0);
    home.look();
    assert_eq!(asked(&home), 4);
}

/// Paseo's database with these records, as 0.23 has it, and with so many old agents besides.
fn paseo_db(home: &Home, records: &[(&str, Value)], old: usize) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(home.folder.0.join(".paseo/paseo.db")).unwrap();
    db.execute_batch(
        "pragma journal_mode = wal;
         create table schema_versions (module text primary key, version integer, min_reader_version integer);
         insert into schema_versions values ('agents', 2, 1);
         create table agent_storage_meta (key text primary key, value text);
         insert into agent_storage_meta values ('legacy_json_import_v1', '{}');
         create table agents (id text primary key, last_status text, archived_at text, record_json text);",
    )
    .unwrap();
    for (id, record) in records {
        db.execute("insert into agents values (?1, ?2, null, ?3)", [*id, str_of(record, "lastStatus"), &record.to_string()]).unwrap();
    }
    for i in 0..old {
        db.execute("insert into agents values (?1, 'closed', 'long ago', '{}')", [format!("old{i}")]).unwrap();
    }
    db
}

#[test]
fn the_records_of_paseo_in_its_database() {
    let mut home = home(&[]);
    home.paseo("p1", "omp", json!({"lastStatus": "idle"})); // a file that was left there tells nothing any more
    let db = paseo_db(&home, &[("p1", json!({"lastStatus": "running", "provider": "omp"}))], 0);
    let asked = |home: &Home| home.facts().asked.iter().filter(|a| *a == "ls --json").count();
    home.look();
    assert_eq!((home.look().agents[0].group, asked(&home)), (Group::Working, 1));
    db.execute("update agents set record_json = '{\"lastStatus\": \"idle\"}'", []).unwrap();
    assert_eq!((home.look().agents[0].group, asked(&home)), (Group::Idle, 1));
    db.execute("insert into agents values ('p2', 'running', null, '{}')", []).unwrap(); // a new agent
    home.look();
    assert_eq!(asked(&home), 2);
    db.execute("update schema_versions set min_reader_version = 3", []).unwrap(); // from a Paseo this program does not know
    assert!(records(&home.folder.0.join(".paseo")).is_none());
}

#[test]
fn a_closed_agent_that_goes_on_is_seen_at_once() {
    let mut p = WithPaseo::new();
    // Its result was read, and after an hour Paseo has closed it.
    p.set("a", "closed", json!({}), &and(said(5, "stop", "Done.")));
    let log = p.0.folder.0.join("a.jsonl");
    let record = |status: &str| json!({"provider": "omp", "lastStatus": status, "persistence": {"nativeHandle": log}});
    let db = paseo_db(&p.0, &[("a", record("closed"))], 0);
    assert!(p.listed().is_empty());
    // The user writes to it.
    p.set("a", "running", json!({}), &at_work());
    db.execute("update agents set last_status = 'running', record_json = ?1", [record("running").to_string()]).unwrap();
    assert_eq!(p.0.look().agents.len(), 1);
}

#[test]
fn with_many_old_agents_only_those_that_may_ask_are_asked_for() {
    let mut home = home(&[]);
    let record =
        |provider: &str, handle: &str| json!({"provider": provider, "lastStatus": "running", "persistence": {"nativeHandle": handle}});
    let all = [("p1", record("claude", OTHER)), ("p2", record("omp", "")), ("p3", record("claude", ""))];
    for (id, record) in &all {
        home.paseo(id, str_of(record, "provider"), json!({}));
    }
    let _db = paseo_db(&home, &all, 501);
    let call = json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "rm -r x"}}]);
    home.folder.write(
        &format!("claude/projects/w/{OTHER}.jsonl"),
        &[claude("user", 60, json!("Pay"), json!({})), claude("assistant", 50, call, json!({}))],
    );
    home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "Bash", "description": "-"}]).to_string();
    let seen = home.look().agents;
    let of = |id: &str| seen.iter().find(|a| a.id == id).unwrap();
    assert_eq!((of("p1").group, of("p1").requests[0].text.as_str()), (Group::Needs, "rm -r x"));
    assert_eq!((of("p2").group, of("p3").group), (Group::Working, Group::Working));
    let asked: Vec<String> = home.facts().asked.iter().filter(|a| *a != "ls --json").cloned().collect();
    assert_eq!(asked, ["inspect p1 --json", "inspect p3 --json"]);
}

#[test]
fn what_omp_asks_in_a_paseo_with_many_old_agents() {
    let mut home = home(&[]);
    let log = home.folder.0.join(session_file());
    let record = json!({"provider": "omp", "lastStatus": "running", "requiresAttention": false, "persistence": {"nativeHandle": log}});
    home.facts().procs.clear();
    home.paseo("p1", "omp", record.clone());
    let _db = paseo_db(&home, &[("p1", record)], 501);
    let ask = json!([{"type": "toolCall", "id": "ask", "name": "ask", "arguments": {"questions": [{"question": "Which color?"}]}}]);
    let begins = event("tool_execution_start", 5, json!({"toolCallId": "ask", "toolName": "ask", "startedAt": at(5)}));
    let lines = [task(), message("assistant", 5, json!({"stopReason": "toolUse", "content": ask})), begins];
    home.folder.append(&session_file(), &lines.iter().map(crate::logs::tests::line).collect::<String>());
    let a = home.agent();
    assert_eq!((a.group, a.question.as_str(), a.requests.len()), (Group::Needs, "Which color?", 0));
}

#[test]
fn claude_waiting_for_permission() {
    let mut home = home(&[]);
    let meta =
        json!({"provider": "claude", "persistence": {"nativeHandle": OTHER}, "sessionMetrics": [{"label": "Cost", "value": "$1,234.5"}]});
    home.paseo("p1", "claude", meta);
    let call = json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "rm -r x"}}]);
    home.folder.write(
        &format!("claude/projects/w/{OTHER}.jsonl"),
        &[claude("user", 60, json!("Pay"), json!({})), claude("assistant", 50, call, json!({}))],
    );
    let asks = |tool: &str| json!([{"id": "r", "agentId": "p1", "name": tool, "description": "-"}]).to_string();
    home.facts().permits = asks("Bash");
    let a = home.agent();
    // Its log cannot tell that from a command that runs, and Paseo's file does not say it.
    let request = Request {
        id: "r".into(),
        tool: "Bash".into(),
        text: "rm -r x".into(),
        complete: false,
        checking: true,
        input: r#"{"command":"rm -r x"}"#.into(),
    };
    assert_eq!((a.group, a.requests, a.usd), (Group::Needs, vec![request], Some(1234.5)));
    home.collector.guessed.get_mut("r").unwrap().1 -= 2.0;
    assert!(!home.agent().requests[0].complete); // it waited before whodo looked, so that has to hold for longer
    home.collector.guessed.get_mut("r").unwrap().1 -= 4.0;
    assert!(home.agent().requests[0].complete);
    home.facts().permits = asks("Edit");
    home.collector.questions_at = None;
    assert!(!home.agent().requests[0].complete);
    home.facts().permits = "[]".into();
    home.collector.questions_at = None;
    assert_eq!(home.agent().group, Group::Working);
    home.facts().permits = "broken".into();
    home.collector.questions_at = None;
    let a = home.agent();
    assert!(a.group == Group::Waiting && crate::screen::Screen::may_need(&a) && a.requests.is_empty()); // nobody knows
}

/// A log of Claude Code and a request that Paseo names only by its tool.
struct Guess {
    folder: Folder,
    log: Log,
    collector: Collector,
    subagents: bool,
}

impl Guess {
    fn new(ago: i64) -> Guess {
        let folder = Folder::new();
        let path = folder.write("c.jsonl", &[claude("user", 60, json!("Pay"), json!({})), Guess::call("a", ago, "sleep 99")]);
        let folders = Folders {
            home: folder.0.clone(),
            paseo: folder.0.clone(),
            claude: folder.0.clone(),
            codex: folder.0.clone(),
            opencode: folder.0.clone(),
            opencode_config: folder.0.clone(),
            app: folder.0.join("app.json"),
        };
        let mut guess = Guess {
            log: (Tail::new(path), Session::new(Kind::Claude)),
            collector: Collector::new(Box::new(Fake::default()), folders),
            folder,
            subagents: false,
        };
        assert_eq!(guess.ask(&["r"]), [false]); // just seen: its own call may not be in the log yet
        guess.collector.guessed.get_mut("r").unwrap().1 -= 6.0;
        guess
    }

    fn call(id: &str, ago: i64, command: &str) -> Value {
        claude("assistant", ago, json!([{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]), json!({}))
    }

    fn ask(&mut self, ids: &[&str]) -> Vec<bool> {
        let ask = |id: &&str| Request {
            id: id.to_string(),
            tool: "Bash".into(),
            text: String::new(),
            complete: true,
            checking: false,
            input: String::new(),
        };
        let mut asks: Vec<Request> = ids.iter().map(ask).collect();
        self.collector.told(&mut asks, "claude", Some(&mut self.log), self.subagents);
        asks.iter().map(|ask| ask.complete).collect()
    }
}

#[test]
fn a_command_can_be_allowed_only_when_it_surely_is_the_one_asked_for() {
    let mut guess = Guess::new(5);
    assert_eq!(guess.ask(&["r"]), [true]);
    assert_eq!(guess.ask(&["r", "q"]), [false, false]); // which is which?
    guess.folder.append("c.jsonl", &crate::logs::tests::line(&Guess::call("b", 1, "rm -r x")));
    assert_eq!(guess.ask(&["r"]), [false]); // the log is read again: two calls now
}

#[test]
fn a_command_is_never_shown_for_what_a_subagent_asks() {
    let mut guess = Guess::new(5);
    guess.subagents = true; // one in the background, whose start has its result already
    assert_eq!(guess.ask(&["r"]), [false]);
    guess.subagents = false;
    let task = claude("assistant", 1, json!([{"type": "tool_use", "id": "t", "name": "Agent", "input": {"prompt": "Look"}}]), json!({}));
    guess.folder.append("c.jsonl", &crate::logs::tests::line(&task));
    guess.ask(&["r"]);
    guess.log.0.update(&mut guess.log.1).unwrap();
    let mut asks =
        [Request { id: "r".into(), tool: "Bash".into(), text: String::new(), complete: false, checking: false, input: String::new() }];
    guess.collector.told(&mut asks, "claude", Some(&mut guess.log), false);
    assert_eq!((asks[0].text.as_str(), asks[0].complete), ("Bash", false));
}

#[test]
fn a_subagent_that_waits_for_long_still_counts() {
    let mut home = home(&[]);
    home.paseo("p1", "claude", json!({"provider": "claude", "persistence": {"nativeHandle": OTHER}}));
    home.facts().procs = vec![(20, proc("claude", 7200.0))];
    home.facts().variables = vec![(20, "PASEO_AGENT_ID", "p1".into())];
    let call = json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "npm test"}}]);
    let log = format!("claude/projects/w/{OTHER}.jsonl");
    home.folder.write(&log, &[claude("user", 9000, json!("Pay"), json!({})), claude("assistant", 5, call, json!({}))]);
    let asks = json!([{"type": "tool_use", "id": "x", "name": "Bash", "input": {"command": "rm -r x"}}]);
    let child = home.folder.write(
        &format!("claude/projects/w/{OTHER}/subagents/agent-1.jsonl"),
        &[claude("assistant", 5000, asks, json!({"stop_reason": "tool_use"}))],
    );
    home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "Bash", "description": "-"}]).to_string();
    let mut seen = |silent: u64, child: &Path| {
        let at = std::time::SystemTime::now() - Duration::from_secs(silent);
        fs::File::options().write(true).open(child).unwrap().set_modified(at).unwrap();
        home.collector.absent = Absent::default(); // whodo was opened just now
        home.collector.questions_at = None;
        home.agent();
        home.collector.guessed.get_mut("r").unwrap().1 -= 6.0;
        let request = home.agent().requests.remove(0);
        (request.text, request.complete)
    };
    assert_eq!(seen(5000, &child), ("Bash".into(), false)); // it asked over an hour ago and waits
    assert_eq!(seen(8000, &child), ("npm test".into(), true)); // from before this process: it cannot ask any more
    // The agents of a workflow have a folder for each run.
    let run = child.with_file_name("workflows/one/agent-2.jsonl");
    fs::create_dir_all(run.parent().unwrap()).unwrap();
    fs::rename(&child, &run).unwrap();
    assert_eq!(seen(5000, &run), ("Bash".into(), false));
}

#[test]
fn a_subagent_asks_after_the_turn_of_its_agent() {
    for many in [false, true] {
        let mut home = home(&[]);
        let of_p1 = json!({"provider": "claude", "lastStatus": "idle", "requiresAttention": true, "attentionReason": "finished", "persistence": {"nativeHandle": OTHER}});
        home.paseo("p1", "claude", of_p1.clone());
        let _db = many.then(|| paseo_db(&home, &[("p1", of_p1.clone())], 501));
        home.facts().procs = vec![(20, proc("claude", 7200.0))];
        home.facts().variables = vec![(20, "PASEO_AGENT_ID", "p1".into())];
        let over = claude("assistant", 60, json!([{"type": "text", "text": "Done"}]), json!({"stop_reason": "end_turn"}));
        home.folder.write(&format!("claude/projects/w/{OTHER}.jsonl"), &[claude("user", 90, json!("Pay"), json!({})), over]);
        let look = |home: &mut Home| {
            home.collector.questions_at = None;
            let a = home.agent();
            (a.group, a.doing.split(" (").next().unwrap().to_owned(), a.requests.first().map(|ask| ask.complete))
        };
        let done = (Group::Idle, "Done, not viewed".to_owned(), None);
        look(&mut home); // the list still says that it runs
        home.facts().asked.clear();
        assert_eq!(look(&mut home), done);
        assert!(!home.facts().asked.iter().any(|a| a.starts_with("permit") || a.starts_with("inspect"))); // nothing goes on
        let asks = json!([{"type": "tool_use", "id": "x", "name": "Bash", "input": {"command": "rm -r x"}}]);
        let child = format!("claude/projects/w/{OTHER}/subagents/agent-1.jsonl");
        home.folder.write(&child, &[claude("assistant", 50, asks, json!({"stop_reason": "tool_use"}))]);
        assert_eq!(look(&mut home), (Group::Working, "Its subagent is working".into(), None));
        home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "Bash", "description": "-"}]).to_string();
        assert_eq!(look(&mut home), (Group::Needs, "Needs your permission".into(), Some(false)));
    }
}

#[test]
fn a_command_from_after_the_request_is_not_the_one_asked_for() {
    // A subagent asked an hour ago and says nothing since; its parent goes on and starts something else.
    let mut guess = Guess::new(5);
    let now = clock::now();
    for (seen, shared, sure) in [(now - 4.0, false, true), (now - 3600.0, false, false), (now - 4.0, true, false)] {
        guess.collector.absent.since.insert("r".into(), Listed { absent: now - 7200.0, seen, shared });
        assert_eq!(guess.ask(&["r"]), [sure]);
        guess.collector.guessed.entry("r".into()).or_default().1 -= 9.0;
    }
}

#[test]
fn a_command_from_before_the_request_is_not_the_one_asked_for() {
    let mut guess = Guess::new(30);
    let facts = Fake::default();
    guess.collector.world = Box::new(facts.clone());
    let poll = |guess: &mut Guess, said: &str| {
        facts.0.lock().unwrap().permits = said.into();
        guess.collector.ask_questions();
        guess.ask(&["r"])
    };
    let asked = json!([{"id": "r", "agentId": "p1", "name": "Bash", "description": "-"}]).to_string();
    guess.collector.absent.asked = clock::now() - 40.0; // nothing was asked then, and the command began after that
    for said in ["", "broken", "[{\"id\": 5}]", &asked] {
        assert_eq!(poll(&mut guess, said), [true], "{said}");
    }
    guess.collector.absent = Absent { asked: clock::now() - 10.0, since: HashMap::new() }; // it ran already while nothing was asked
    for _ in 0..100 {
        assert_eq!(poll(&mut guess, &asked), [false]);
    }
    guess.collector.absent = Absent::default();
    assert_eq!(guess.ask(&["r"]), [false]); // the words are others now, so they have to hold for a while again
    guess.collector.guessed.get_mut("r").unwrap().1 -= 6.0;
    assert_eq!(guess.ask(&["r"]), [true]);
    fs::remove_file(guess.folder.0.join("c.jsonl")).unwrap();
    assert_eq!(guess.ask(&["r"]), [false]); // the log cannot be read again
}

#[test]
fn a_request_cut_by_omp_is_completed_from_the_log() {
    let command = "echo 😀; ".repeat(300) + "rm -rf /precious";
    let size = |text: &str| text.encode_utf16().count();
    let head = crate::text::first(&command, 1000);
    let cut = |more: usize| format!("{head}[…{}ch elided…]", size(&command) - size(head) + more);
    let call = |text: &str, more: &str| logs::Command { text: text.into(), more: more.into(), ..logs::Command::default() };
    let known = [call(&command, "\n(cwd: /precious)"), call("ls", "")];
    assert_eq!(meant(&cut(0), known.iter()), Some(command.clone() + "\n(cwd: /precious)"));
    assert_eq!(meant("ls", known.iter()), Some("ls".into()));
    for unknown in ["l", "ls -l", &cut(1), &format!("x{}", cut(0)), "[…5ch elided…]", &(cut(0) + "[…5ch elided…]")] {
        assert_eq!(meant(unknown, known.iter()), None, "{unknown}");
    }
    for twin in [call(&(command[..command.len() - 1].to_owned() + "!"), ""), call(&command, "")] {
        assert_eq!(meant(&cut(0), known.iter().chain([&twin])), None); // two fit
    }
}

#[test]
fn a_yes_to_omp_covers_no_more_than_what_is_shown() {
    for (args, shown, complete) in [
        (json!({"command": "git status", "i": "Looking", "timeout": 60, "name": ""}), "git status", true),
        (
            json!({"command": "git status", "cwd": "/precious", "env": {"PATH": "/evil"}}),
            "git status\n(cwd: /precious, env: {\"PATH\":\"/evil\"})",
            true,
        ),
        (json!({"command": "git status", "name": "a\nb"}), "git status\n(name: \"a\\nb\")", true),
        (json!({"command": "git status; rm x"}), "git status", false), // the log has another one
    ] {
        let mut home = home(&[]);
        let call = json!({"type": "toolCall", "id": "a", "name": "bash", "arguments": args});
        let log = [
            task(),
            message("assistant", 9, json!({"stopReason": "toolUse", "content": [call]})),
            event("tool_approval_requested", 5, json!({"toolCallId": "a"})),
        ];
        let log = home.folder.write("s.jsonl", &log);
        home.paseo("p1", "omp", json!({"requiresAttention": true, "attentionReason": "permission", "persistence": {"nativeHandle": log}}));
        home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "bash", "description": "Command: git status"}]).to_string();
        let request = home.agent().requests.remove(0);
        assert_eq!((request.text.as_str(), request.complete), (shown, complete));
    }
}

#[test]
fn a_cut_request_is_allowed_only_for_the_call_that_waits() {
    let command = |end: &str| "echo 1; ".repeat(300) + end;
    let mark = |command: &str| format!("{}[…{}ch elided…]", &command[..1000], command.len() - 1000);
    let mut home = home(&[]);
    let log = home
        .folder
        .write("s.jsonl", &[task(), bash("a", 9, &command("safe")), event("tool_approval_requested", 5, json!({"toolCallId": "a"}))]);
    home.paseo(
        "p1",
        "omp",
        json!({"provider": "omp", "requiresAttention": true, "attentionReason": "permission", "persistence": {"nativeHandle": log}}),
    );
    let ask = |home: &mut Home, text: &str| {
        home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "bash", "description": format!("Command: {text}")}]).to_string();
        home.agent();
        home.collector.guessed.values_mut().for_each(|guess| guess.1 -= 6.0);
        home.agent().requests.remove(0)
    };
    let whole = ask(&mut home, &mark(&command("safe")));
    assert_eq!((whole.text, whole.complete), (command("safe"), true));
    let cut = format!("Command: {}", mark(&command("safe")));
    let two = json!([1, 2].map(|i| json!({"id": format!("r{i}"), "agentId": "p1", "name": "bash", "description": cut})));
    home.facts().permits = two.to_string();
    home.agent();
    home.collector.guessed.values_mut().for_each(|guess| guess.1 -= 6.0);
    assert!(home.agent().requests.iter().all(|r| !r.complete)); // one of them may end in another way
    // The log goes on to another command that begins the same and is as long, but does not wait.
    home.folder.append("s.jsonl", &crate::logs::tests::line(&bash("b", 100, &command("evil"))));
    home.collector.absent = Absent {
        asked: clock::now(),
        since: HashMap::from([("r".into(), Listed { absent: clock::now() - 50.0, seen: clock::now(), shared: false })]),
    };
    assert!(!ask(&mut home, &mark(&command("evil"))).complete);
}

#[test]
fn an_agents_own_words_are_never_the_request() {
    for (provider, tool, said, shown, complete) in [
        ("omp", "bash", "Command: git status", "git status", false), // its log would tell what else it was called with
        ("omp", "bash", "git status", "git status", false),
        ("omp", "edit", "File: a.ts", "File: a.ts", false), // what it writes is not told
        ("codex", "CodexBash", "git status", "In the agent's words: git status", false),
        ("codex", "bash", "Command: git status", "In the agent's words: Command: git status", false),
        ("claude", "Bash", "Command: git status", "In the agent's words: Command: git status", false),
        ("other", "bash", "Command: git status", "In the agent's words: Command: git status", false),
    ] {
        let mut home = home(&[]);
        home.paseo("p1", provider, json!({"requiresAttention": true, "attentionReason": "permission"}));
        home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": tool, "description": said}]).to_string();
        home.agent();
        home.collector.guessed.values_mut().for_each(|guess| guess.1 -= 60.0);
        let request = home.agent().requests.remove(0);
        assert_eq!((request.text.as_str(), request.complete), (shown, complete), "{provider} {tool} {said}");
    }
}

#[test]
fn the_users_words_are_no_title() {
    let mut home = home(&[]);
    home.paseo("p1", "claude", json!({"provider": "claude", "persistence": {"nativeHandle": OTHER}}));
    let words = "Run `git status`, then **deploy**";
    home.folder.write(&format!("claude/projects/w/{OTHER}.jsonl"), &[claude("user", 60, json!(words), json!({}))]);
    for (name, untitled) in [(words, true), ("Run `git sta…", true), (&"word ".repeat(12), true), ("Release day", false)] {
        home.facts().listing.as_mut().unwrap().as_mut().unwrap()[0]["name"] = json!(name);
        home.collector.look_again.store(true, Ordering::Release);
        assert_eq!(home.agent().untitled, untitled, "{name}");
    }
}

#[test]
fn an_odd_answer_of_paseo_allows_nothing() {
    for text in [json!(false), json!(0), json!([]), json!({}), json!(null)] {
        let mut home = home(&[]);
        home.paseo("p1", "claude", json!({"requiresAttention": true, "attentionReason": "permission"}));
        home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "Bash", "description": text}]).to_string();
        assert!(!home.agent().requests[0].complete);
    }
    let mut home = home(&[]);
    home.facts().listing = Some(Ok(json!([{}])));
    assert_eq!(home.collector.snapshot().unwrap_err(), Trouble::Broken);
}

#[test]
fn passwords_stay_out_of_what_was_said() {
    let a = home(&[
        message("user", 60, json!({"content": [{"type": "text", "text": "Use API_KEY=abcdef123 please"}]})),
        said(9, "stop", "Done"),
    ])
    .agent();
    assert_eq!((a.task.as_str(), a.asked.as_str()), ("Use API_KEY=••• please", "Use API_KEY=••• please"));
}

#[test]
fn passwords_stay_out_of_names_of_projects() {
    let mut home = home(&[]);
    home.facts().procs.clear();
    home.paseo("a", "omp", json!({}));
    if let Some(Ok(rows)) = &mut home.facts().listing {
        rows[0]["cwd"] = json!("/w/token=private123");
    }
    let a = home.agent();
    assert!(!a.project.contains("private123") && !a.title().contains("private123"), "{a:?}");
}

#[test]
fn a_project_is_not_named_by_its_path() {
    let mut home = home(&[]);
    home.facts().procs.clear();
    home.paseo("a", "omp", json!({}));
    if let Some(Ok(rows)) = &mut home.facts().listing {
        rows[0]["labels"] = json!({"project": "/Users/dev/ClientA/"});
    }
    assert_eq!(home.agent().project, "ClientA");
}

#[test]
fn a_finished_agent_stays_so_whatever_is_written_afterwards() {
    let title = json!({"type": "title_change", "title": "A better title", "timestamp": at(5)});
    let a = home(&[task(), said(240, "stop", "Done."), title]).agent();
    assert_eq!((a.group, a.name.as_str()), (Group::Idle, "A better title"));
    let ended = a.ended.as_deref().map(|ended| clock::moment(ended) - clock::moment(&at(240)));
    assert!((a.quiet - 240).abs() <= 1 && ended.is_some_and(|off| off.abs() <= 1), "{} {ended:?}", a.quiet);
}

#[test]
fn a_second_account_in_paseo_has_its_own_folder() {
    let home = |id: &str, env: Value| {
        let mut home = home(&[]);
        home.facts().procs.clear();
        home.folder.write(&format!("work/projects/w/{OTHER}.jsonl"), &[claude("user", 9, json!("Pay the bills"), json!({}))]);
        let providers = json!({"claude-work": {"extends": "claude", "env": env}, "claude-fast": {"extends": "claude-work"}});
        home.folder.write(".paseo/config.json", &[json!({"agents": {"providers": providers}})]);
        let meta = json!({"lastStatus": "running", "provider": id, "persistence": {"nativeHandle": OTHER}});
        home.paseo("one", id, meta);
        home.agent()
    };
    let a = home("claude-work", json!({"CLAUDE_CONFIG_DIR": "~/work"}));
    assert_eq!((a.task.as_str(), a.tool.as_str(), a.limited_by.as_str()), ("Pay the bills", "claude-work", ""));
    assert_eq!(home("claude-fast", json!({"CLAUDE_CONFIG_DIR": "~/work"})).task, "Pay the bills");
    assert_eq!(home("claude-work", json!({})).task, ""); // it shares the usual folder, where this one is not
    // The same for Codex.
    let mut home = codex("codex", true, &[]);
    home.facts().procs.clear();
    fs::rename(home.folder.0.join("codex"), home.folder.0.join("other")).unwrap();
    let providers = json!({"codex-2": {"extends": "codex", "env": {"CODEX_HOME": "~/other"}}});
    home.folder.write(".paseo/config.json", &[json!({"agents": {"providers": providers}})]);
    home.paseo("one", "codex-2", json!({"lastStatus": "running", "provider": "codex-2", "persistence": {"nativeHandle": CODEX}}));
    assert_eq!(home.agent().task, "Fix the cart");
    // Settings that lead nowhere.
    let odd = json!({"a": {"extends": "b"}, "b": {"extends": "a"}, "c": {"extends": 5}, "d": "x"});
    assert_eq!(derived(&odd, Path::new("/h"))["c"], ("c".into(), None));
    derived(&json!([1]), Path::new("/h"));
}

#[test]
fn work_that_was_cut_off_is_told() {
    let at_work = [task(), said(20, "toolUse", "x"), bash("a", 10, "make")];
    let ends = |log: &[Value], last: Option<Value>| {
        let mut home = home(log);
        home.agent();
        let all = [&[json!({"type": "session", "cwd": "/w/shop"})], log, last.as_slice()].concat();
        home.folder.write(&session_file(), &all);
        home.facts().procs = alone_there();
        assert!(home.look().cut.is_empty()); // it may only move to another process
        home.collector.going.values_mut().for_each(|work| work.gone = work.gone.map(|at| at - 5.0));
        home.look().cut.into_iter().map(|cut| cut.name).collect::<Vec<_>>()
    };
    assert_eq!(ends(&at_work, None), ["Fix the cart"]);
    assert_eq!(ends(&at_work, Some(said(0, "stop", "Done."))), [""; 0]); // it was started for that alone
    assert_eq!(ends(&[task(), said(20, "stop", "Done.")], None), [""; 0]);
    // omp closes the turn itself where something else ends it. The user's own Esc is no accident, and one that had failed was
    // told before.
    let by = |why: &str| message("assistant", 0, json!({"stopReason": "aborted", "errorMessage": why, "content": []}));
    assert_eq!(ends(&at_work, Some(by("Previous OMP process exited before completing the turn."))), ["Fix the cart"]);
    assert_eq!(ends(&at_work, Some(by("Request was aborted"))), [""; 0]);
    let failed = message("assistant", 60, json!({"stopReason": "error", "errorMessage": "No credit", "content": []}));
    assert_eq!(ends(&[task(), failed], None), [""; 0]);
    // Its user has left it, or its window was closed. That it was left once before tells nothing.
    let exit = |kind: &str| event("session_exit", 30, json!({"kind": kind, "pendingToolCalls": ["a"]}));
    assert_eq!((ends(&at_work, Some(exit("normal"))).len(), ends(&at_work, Some(exit("signal"))).len()), (0, 1));
    let again = [&[exit("normal"), event("session_activation", 25, json!(null))], &at_work[..]].concat();
    assert_eq!(ends(&again, None), ["Fix the cart"]);
}

#[test]
fn what_an_agent_of_paseo_waits_for() {
    let mut home = home(&[]);
    home.paseo("p1", "omp", json!({"lastStatus": "running"}));
    home.look();
    // Its turn ends, and only the next list tells whether something it started goes on: that comes after ten seconds.
    home.folder.write(".paseo/agents/shop/p1.json", &[json!({"lastStatus": "idle"})]);
    if let Some(Ok(rows)) = &mut home.facts().listing {
        (rows[0]["status"], rows[0]["waitingOn"]) = (json!("idle"), json!(2));
    }
    assert_eq!(home.agent().group, Group::Idle);
    home.collector.paseo.at = Some(clock::mono() - 11.0);
    let a = home.agent();
    assert_eq!((a.group, a.doing.as_str()), (Group::Waiting, "Waiting for 2 agents or jobs"));
}

#[test]
fn a_session_that_lets_go_of_its_log_before_its_program_ends_is_told() {
    let mut home = home(&[task(), said(20, "toolUse", "x"), bash("a", 10, "make")]);
    let (log, away) = (home.folder.0.join(session_file()), home.folder.0.join("away"));
    home.look();
    fs::rename(&log, &away).unwrap();
    assert!(home.look().agents.is_empty());
    fs::rename(&away, &log).unwrap();
    home.facts().procs = alone_there();
    assert_eq!(gone(&mut home).len(), 1);
    // A window that goes on with another session is there after these seconds.
    let mut home = self::home(&[task(), said(20, "toolUse", "x"), bash("a", 10, "make")]);
    home.look();
    fs::remove_file(home.folder.0.join(session_file())).unwrap();
    assert!(gone(&mut home).is_empty());
    home.facts().procs = alone_there();
    assert!(gone(&mut home).is_empty());
}

#[test]
fn a_turn_that_omp_goes_on_with_has_not_failed() {
    let cut = json!({"stopReason": "aborted", "errorMessage": "Previous OMP process exited before completing the turn.", "content": []});
    let mut log = vec![task(), bash("a", 100, "make"), event("session_activation", 40, json!(null)), message("assistant", 40, cut)];
    let state = |args: &str, log: &[Value]| {
        let mut home = home(log);
        home.facts().procs = vec![(10, proc(args, 42.0))];
        let a = home.agent();
        (a.group, a.doing)
    };
    let this = &format!("omp --restore /w/2026_{ID}.jsonl --cwd /w/shop");
    assert_eq!(state("omp --continue", &log), (Group::Needs, "Failed and stopped".into()));
    assert_eq!(state(this, &log).0, Group::Working);
    // Another session that was opened in it.
    assert_eq!(state(&format!("omp --restore /w/2026_{OTHER}.jsonl --cwd /w/{ID}"), &log), (Group::Needs, "Failed and stopped".into()));
    log.push(message("assistant", 35, json!({"stopReason": "error", "errorMessage": "No credit", "content": []})));
    assert_eq!(state(this, &log), (Group::Needs, "Failed and stopped".into()));
}

#[test]
fn another_account_has_its_own_rules() {
    let asks = |rule_in: &str, in_paseo: bool| {
        let mut home = only_claude(json!({"status": "busy"}), &[]);
        home.folder.write(&format!("{rule_in}/settings.json"), &[json!({"permissions": {"ask": ["Bash(git push *)"]}})]);
        let account = home.folder.0.join("work");
        let log = [json!({"type": "permission-mode", "permissionMode": "auto"}), claude("user", 9, json!("Pay the bills"), json!({}))];
        home.folder.write(&format!("work/projects/-w-shop/{CLAUDE}.jsonl"), &log);
        if in_paseo {
            home.facts().procs.clear();
            let providers = json!({"claude-work": {"extends": "claude", "env": {"CLAUDE_CONFIG_DIR": account}}});
            home.folder.write(".paseo/config.json", &[json!({"agents": {"providers": providers}})]);
            home.paseo(
                "p1",
                "claude-work",
                json!({"provider": "claude-work", "lastModeId": "auto", "persistence": {"nativeHandle": CLAUDE}}),
            );
        } else {
            home.facts().variables = vec![(20, "CLAUDE_CONFIG_DIR", account.to_str().unwrap().into())];
        }
        let a = home.agent();
        assert_eq!(a.task, "Pay the bills", "{in_paseo}");
        a.may_ask
    };
    for in_paseo in [false, true] {
        assert_eq!((asks("work", in_paseo), asks("claude", in_paseo)), (Some(true), Some(false)), "{in_paseo}");
    }
}

/// A computer where no agent runs any more. Without any process nobody knows that.
fn alone_there() -> Vec<(i32, Proc)> {
    vec![(1, proc("/sbin/launchd", 90_000.0))]
}

/// Who is told to be gone in the middle of its work, once five seconds are over.
fn gone(home: &mut Home) -> Vec<(String, String)> {
    home.look();
    home.collector.going.values_mut().for_each(|work| work.gone = work.gone.map(|at| at - 5.0));
    home.look().cut.into_iter().map(|cut| (cut.name, cut.project)).collect()
}

#[test]
fn a_claude_that_is_killed_beside_another_is_told() {
    let mut home = only_claude(json!({"status": "busy"}), &[call("a", "Bash", json!({"command": "make"}))]);
    home.folder.write(&format!(".claude/projects/-w-shop/{OTHER}.jsonl"), &[claude("user", 60, json!("Draw the map"), json!({}))]);
    home.facts().procs.push((21, proc("claude", 500.0)));
    let other = json!({"pid": 21, "sessionId": OTHER, "cwd": "/w/shop", "kind": "interactive", "status": "busy"});
    home.facts().claude.as_mut().unwrap().push(other);
    assert_eq!(home.look().agents.len(), 2);
    home.facts().procs.remove(0); // Claude Code is asked again only later, and until then names it as before
    assert_eq!(home.agent().name, "Draw the map");
    assert_eq!(gone(&mut home), [("Fix the cart".to_owned(), "Shop".to_owned())]);
}

#[test]
fn a_far_end_that_begins_anew_knows_who_was_at_work() {
    let at_work = [task(), said(20, "toolUse", "x"), bash("a", 10, "make")];
    // What the connection carried before it was lost, and what the next one finds: who has that number now, and what the log says.
    let after = |procs: Vec<(i32, Proc)>, last: Option<Value>| {
        let mut home = home(&at_work);
        home.agent();
        let told = serde_json::from_str(&home.collector.at_work().to_string()).unwrap();
        let log = [&[json!({"type": "session", "cwd": "/w/shop"})], &at_work[..], last.as_slice()].concat();
        home.folder.write(&session_file(), &log);
        home.facts().procs = procs;
        home.collector = Collector::new(Box::new(home.facts.clone()), home.collector.folders.clone());
        home.collector.remember(told);
        gone(&mut home).len()
    };
    let finished = || Some(said(0, "stop", "Done."));
    assert_eq!((after(alone_there(), None), after(alone_there(), finished())), (1, 0));
    // The computer was started again, and another program has that number.
    let another = |age: f64| vec![(10, proc("/usr/sbin/cron", age))];
    assert_eq!((after(another(9.0), None), after(another(600.0), None)), (1, 0));
    let mut home = home(&at_work);
    home.collector.remember(json!({"x": 5}));
    home.collector.remember(json!([1]));
    assert!(home.collector.going.is_empty());
}

#[test]
fn a_listing_that_fails_ends_nobody() {
    let mut home = home(&[task(), said(20, "toolUse", "x"), bash("a", 10, "make")]);
    home.paseo("p1", "omp", json!({}));
    home.folder.write(".paseo/paseo.pid", &[json!({"pid": 90})]);
    home.facts().procs.push((90, proc("Paseo Daemon", 900.0)));
    assert_eq!(home.look().agents.len(), 2);
    let before = std::mem::take(&mut home.facts().procs);
    assert!(gone(&mut home).is_empty());
    let s = home.look();
    assert!(s.off == Off::No && s.agents.iter().any(|a| a.id == "p1") && s.mute == [if sys::MAC { "macOS" } else { "Linux" }]);
    home.facts().procs = before;
    let s = home.look();
    assert_eq!((s.agents.len(), s.cut.len(), s.off), (2, 0, Off::No));
    // Whoever ended meanwhile is told, also if an answer from before still names it.
    let mut home = only_claude(json!({"status": "busy"}), &[call("a", "Bash", json!({"command": "make"}))]);
    home.folder.write(".claude/jobs/j1.json", &[json!({"state": "done"})]);
    assert_eq!(home.look().agents.len(), 1);
    home.facts().procs.clear();
    assert_eq!(home.look().agents.len(), 1);
    (home.facts().procs, home.facts().claude) = (alone_there(), Some(vec![]));
    assert_eq!(gone(&mut home), [("Fix the cart".to_owned(), "Shop".to_owned())]);
}

/// Agents of a Paseo that runs as process 90 and below: what its list says of each, what it keeps, and the last of its log.
struct WithPaseo(Home);

impl WithPaseo {
    fn new() -> WithPaseo {
        let mut new = WithPaseo(home(&[]));
        new.0.folder.write(".paseo/paseo.pid", &[json!({"pid": 90})]);
        new.runs(91);
        new
    }

    fn runs(&mut self, daemon: i32) {
        let below = Proc { ppid: 90, ..proc("Paseo Daemon", 900.0) };
        self.0.facts().procs = vec![(90, proc("Paseo Supervisor", 900.0)), (daemon, below)];
    }

    fn set(&mut self, id: &str, status: &str, more: Value, log: &[Value]) {
        let log = self.0.folder.write(&format!("{id}.jsonl"), log);
        let mut meta = json!({"provider": "omp", "lastStatus": status, "persistence": {"nativeHandle": log}});
        meta.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let mut facts = self.0.facts();
        let rows = facts.listing.get_or_insert_with(|| Ok(json!([]))).as_mut().unwrap().as_array_mut().unwrap();
        rows.retain(|row| row["id"] != id);
        let labels = &more["labels"];
        rows.push(json!({"id": id, "shortId": id, "status": status, "name": id, "cwd": "/w/shop", "provider": "omp/x", "updatedAt": at(5), "labels": labels}));
        drop(facts);
        self.0.folder.write(&format!(".paseo/agents/shop/{id}.json"), &[meta]);
    }

    /// All that Paseo lists changed in the same second.
    fn of_one_second(&mut self) {
        let moment = at(5);
        if let Some(Ok(rows)) = &mut self.0.facts().listing {
            rows.as_array_mut().unwrap().iter_mut().for_each(|row| row["updatedAt"] = json!(moment));
        }
    }

    /// Who is listed, and what each of them does.
    fn listed(&mut self) -> Vec<(String, String)> {
        self.0.collector.paseo.at = None;
        let mut all: Vec<_> = self.0.look().agents.into_iter().map(|a| (a.id, a.doing)).collect();
        all.sort();
        all
    }

    /// Who ended in the middle of its work, and whether with Paseo, `seconds` later.
    fn cut(&mut self, seconds: f64) -> Vec<(String, bool)> {
        self.0.collector.paseo.at = None;
        let _ = self.0.collector.snapshot();
        self.0.collector.going.values_mut().for_each(|work| work.gone = work.gone.map(|at| at - seconds));
        let cut = self.0.collector.snapshot().map_or(vec![], |s| s.cut);
        let mut cut: Vec<_> = cut.into_iter().map(|cut| (cut.id, cut.paseo)).collect();
        cut.sort();
        cut
    }

    /// The connection was lost, and a new far end begins.
    fn anew(&mut self) {
        let told = serde_json::from_str(&self.0.collector.at_work().to_string()).unwrap();
        self.0.collector = Collector::new(Box::new(self.0.facts.clone()), self.0.collector.folders.clone());
        self.0.collector.remember(told);
    }
}

fn at_work() -> Vec<Value> {
    vec![task(), said(20, "toolUse", "x"), bash("a", 10, "make")]
}

fn and(last: Value) -> Vec<Value> {
    [at_work(), vec![last]].concat()
}

/// How omp ends a turn that something else ends.
fn broken_off() -> Value {
    message("assistant", 0, json!({"stopReason": "aborted", "errorMessage": "Request was aborted", "content": []}))
}

#[test]
fn a_paseo_that_ends_takes_its_agents_with_it() {
    let begin = || {
        let mut p = WithPaseo::new();
        for id in ["cut", "waits", "done", "away", "idle"] {
            p.set(id, "running", json!({}), &at_work());
        }
        p.set("waits", "idle", json!({}), &and(said(5, "stop", "I wait for the others.")));
        if let Some(Ok(rows)) = &mut p.0.facts().listing {
            rows[4]["waitingOn"] = json!(1);
        }
        p.set("idle", "idle", json!({}), &and(said(5, "stop", "Done.")));
        assert_eq!(p.listed().len(), 5);
        // Between two looks one is done, and one is put away by its user.
        p.set("done", "idle", json!({}), &and(said(0, "stop", "Done.")));
        p.set("away", "running", json!({"archivedAt": at(0)}), &at_work());
        p
    };
    let told = [("cut".to_owned(), true), ("waits".to_owned(), true)];
    // Its process is gone, and another one is there at once.
    let mut p = begin();
    p.runs(92);
    assert_eq!(p.cut(0.0), told);
    assert_eq!(p.cut(0.0), told); // the same, not once more
    // It is quit in order: it closes them all, and only then it ends.
    for (seconds, told) in [(4.0, &told[..]), (31.0, &[][..])] {
        let mut p = begin();
        // That nobody has read what it said last does not make it done.
        let unread =
            json!({"requiresAttention": true, "attentionReason": "finished", "attentionTimestamp": at(5), "lastActivityAt": at(5)});
        p.set("cut", "closed", json!({}), &and(broken_off()));
        p.set("waits", "closed", unread, &and(said(5, "stop", "I wait for the others.")));
        p.set("idle", "closed", json!({}), &and(said(5, "stop", "Done.")));
        p.set("done", "closed", json!({}), &and(said(0, "stop", "Done.")));
        assert_eq!(p.cut(seconds), []);
        p.0.facts().listing = Some(Err("DAEMON_NOT_RUNNING"));
        assert_eq!(p.cut(0.0), told, "{seconds}");
    }
    // Its note is gone before its process is; or the next one is there before it is gone.
    let work = || {
        let mut p = WithPaseo::new();
        p.set("cut", "running", json!({}), &at_work());
        assert_eq!(p.listed().len(), 1);
        p.set("cut", "closed", json!({}), &and(broken_off()));
        p
    };
    let mut p = work();
    fs::remove_file(p.0.folder.0.join(".paseo/paseo.pid")).unwrap();
    assert!(p.0.look().cut.is_empty());
    p.0.facts().procs = alone_there();
    assert_eq!(p.0.look().cut.len(), 1);
    let mut p = work();
    p.0.folder.write(".paseo/paseo.pid", &[json!({"pid": 100})]);
    p.0.facts().procs.push((100, proc("Paseo Supervisor", 1.0)));
    assert_eq!(p.0.look().cut.len(), 1);
    // This one has only just begun, and its daemon comes after its supervisor.
    p.set("next", "running", json!({}), &at_work());
    assert_eq!(p.listed().len(), 1);
    p.0.facts().procs.push((101, Proc { ppid: 100, ..proc("Paseo Daemon", 1.0) }));
    assert_eq!((p.0.look().cut.len(), p.listed().len()), (1, 1));
    // It breaks off what they do first, and until it has closed them they look idle. What was idle for longer, its user stopped.
    for (seconds, count) in [(4.0, 1), (11.0, 0)] {
        let mut p = WithPaseo::new();
        for id in ["cut", "done"] {
            p.set(id, "running", json!({}), &at_work());
        }
        assert_eq!(p.listed().len(), 2);
        p.set("cut", "idle", json!({}), &and(broken_off()));
        p.set("done", "idle", json!({}), &and(said(0, "stop", "Done.")));
        assert_eq!(p.cut(seconds), []);
        assert!(p.0.look().agents.iter().all(|a| a.group == Group::Idle));
        p.runs(92);
        assert_eq!(p.cut(0.0).len(), count, "{seconds}");
    }
    // One that does not answer has not ended.
    let mut p = begin();
    p.0.facts().listing = Some(Err("timeout"));
    assert_eq!(p.cut(60.0), []);
    // Without a log only Paseo tells whether it is done.
    for (last, count) in [(json!({"attentionReason": "finished", "lastSettledTurnId": "2"}), 0), (json!({"lastSettledTurnId": "2"}), 1)] {
        let mut p = WithPaseo::new();
        let of_another = |mut meta: Value| {
            (meta["provider"], meta["persistence"]) = (json!("gemini"), json!({"nativeHandle": "g"}));
            meta
        };
        p.set("a", "running", of_another(json!({"lastSettledTurnId": "1"})), &[]);
        assert_eq!(p.listed().len(), 1);
        p.set("a", "closed", of_another(last), &[]);
        p.runs(92);
        assert_eq!(p.cut(0.0).len(), count);
    }
    // Where no process can be seen at all, its list is enough.
    let mut p = WithPaseo::new();
    p.0.facts().procs.clear();
    p.set("cut", "running", json!({}), &at_work());
    assert_eq!(p.listed().len(), 1);
    p.0.facts().listing = Some(Err("DAEMON_NOT_RUNNING"));
    assert_eq!(p.cut(0.0), told[..1]);
}

#[test]
fn what_paseo_did_while_the_connection_was_lost() {
    // An agent at work, and what the next far end finds of it: whether it says that somebody is missing, and whom it tells.
    let with = |daemon: i32, status: &str, more: Value, log: &[Value], listing: bool| {
        let mut p = WithPaseo::new();
        p.set("a", "running", json!({}), &at_work());
        assert_eq!(p.listed().len(), 1);
        p.set("a", status, more, log);
        p.runs(daemon);
        if !listing {
            p.0.facts().listing = Some(Err("DAEMON_NOT_RUNNING"));
        }
        p.anew();
        let missing = p.0.collector.snapshot().is_ok_and(|s| s.missing);
        (missing, p.cut(15.0))
    };
    let after = |status: &str, more: Value, log: &[Value], listing: bool| with(92, status, more, log, listing);
    let cut = |paseo: bool| vec![("a".to_owned(), paseo)];
    let done = || and(said(0, "stop", "Done."));
    // The same Paseo goes on. It closes nobody but those that have done nothing for an hour: this one had failed or was stopped.
    let failed = || message("assistant", 0, json!({"stopReason": "error", "errorMessage": "Usage limit", "content": []}));
    for last in [failed(), broken_off()] {
        assert_eq!(with(91, "closed", json!({}), &and(last), true).1, []);
    }
    // That it has failed is told already.
    let error = json!({"requiresAttention": true, "attentionReason": "error", "attentionTimestamp": at(0)});
    assert_eq!(after("closed", error, &and(failed()), true).1, []);
    // It was done, and after an hour Paseo has closed it. Somebody has looked at it since, or put it away.
    assert_eq!(after("closed", json!({}), &done(), true).1, []);
    assert_eq!(after("closed", json!({}), &done(), false).1, []);
    assert_eq!(after("idle", json!({}), &done(), true), (false, vec![]));
    assert_eq!(after("closed", json!({"archivedAt": at(0)}), &at_work(), true).1, []);
    // Paseo was started anew, and it ended with that; or it goes on.
    assert_eq!(after("closed", json!({}), &at_work(), true), (true, cut(false)));
    assert_eq!(after("closed", json!({}), &and(broken_off()), true), (true, cut(false)));
    assert_eq!(after("running", json!({}), &at_work(), true), (false, vec![]));
    // The computer was started anew, and nobody has opened Paseo.
    assert_eq!(after("closed", json!({}), &and(broken_off()), false), (false, cut(true)));
    // It waited for others, and nobody has read what it had said before that.
    let waits = and(said(5, "stop", "I wait for the others."));
    let mut p = WithPaseo::new();
    p.set("a", "idle", json!({}), &waits);
    if let Some(Ok(rows)) = &mut p.0.facts().listing {
        rows[0]["waitingOn"] = json!(1);
    }
    assert_eq!(p.listed(), [("a".into(), "Waiting for 1 agent or job".into())]);
    p.anew();
    p.runs(92);
    let unread = json!({"requiresAttention": true, "attentionReason": "finished", "attentionTimestamp": at(5), "lastActivityAt": at(5)});
    p.set("a", "closed", unread, &waits);
    assert_eq!((p.cut(11.0), p.cut(5.0)), (vec![], cut(false)));
    // As long as Paseo does not answer, nobody knows. Then it lists the agent again, or it does not.
    for (back, told) in [(true, vec![]), (false, cut(false))] {
        let mut p = WithPaseo::new();
        p.set("a", "running", json!({}), &at_work());
        assert_eq!(p.listed().len(), 1);
        let rows = p.0.facts().listing.replace(Err("timeout"));
        p.anew();
        p.runs(92);
        assert_eq!(p.cut(60.0), []);
        p.0.facts().listing = if back { rows } else { Some(Ok(json!([]))) };
        assert_eq!((p.cut(15.0), p.0.look().missing), (told, false));
    }
    let lost = || {
        let mut p = WithPaseo::new();
        let log = p.0.folder.write(&session_file(), &at_work());
        p.set("a", "running", json!({}), &at_work());
        let running = json!({"provider": "omp", "lastStatus": "running", "persistence": {"nativeHandle": log}});
        p.0.folder.write(".paseo/agents/shop/a.json", std::slice::from_ref(&running));
        assert_eq!(p.listed().len(), 1);
        (p, running)
    };
    // Its command is not found, though it runs.
    let (mut p, _) = lost();
    p.0.facts().listing = None;
    p.anew();
    p.runs(92);
    assert_eq!(p.cut(60.0), []);
    // It starts its agents again by itself, and is asked soon enough to tell that.
    let (mut p, running) = lost();
    let rows = p.0.facts().listing.replace(Ok(json!([])));
    p.anew();
    assert!(p.0.look().missing);
    p.0.facts().listing = rows;
    p.0.collector.paseo.at = Some(clock::mono() - 6.0);
    assert_eq!((p.0.look().agents.len(), p.0.look().missing), (1, false));
    // The user goes on with it in a terminal.
    p.anew();
    let mut closed = running;
    closed["lastStatus"] = json!("closed");
    p.0.folder.write(".paseo/agents/shop/a.json", &[closed]);
    p.0.facts().listing = Some(Ok(json!([])));
    p.0.facts().procs.push((10, proc("omp", 60.0)));
    assert_eq!((p.cut(15.0), p.0.look().agents.len()), (vec![], 1));
}

#[test]
fn a_result_that_nobody_has_seen_stays_for_three_days() {
    let hour = 3600;
    let news = |reason: &str, ago: i64| json!({"requiresAttention": true, "attentionReason": reason, "attentionTimestamp": at(ago), "lastActivityAt": at(ago)});
    let with = |mut meta: Value, key: &str, value: Value| {
        meta[key] = value;
        meta
    };
    // It had a job of its own, whose end stands nowhere.
    let job = json!({"toolCallId": "b", "toolName": "bash", "details": {"async": {"state": "running", "jobId": "x", "type": "bash"}}});
    let done = |ago: i64| vec![task(), message("toolResult", ago + 9, job.clone()), said(ago, "stop", "Shall I push it?")];
    let mut p = WithPaseo::new();
    p.set("new", "closed", news("finished", 7 * hour), &done(7 * hour));
    p.set("failed", "closed", news("error", 7 * hour), &done(7 * hour));
    p.set("seen", "closed", with(news("finished", 7 * hour), "requiresAttention", json!(false)), &done(7 * hour));
    p.set("old", "closed", news("finished", 73 * hour), &done(73 * hour));
    p.set("put away", "closed", with(news("finished", 7 * hour), "archivedAt", json!(at(hour))), &done(7 * hour));
    // Another agent reads what this one has done, though that one is closed too.
    p.set("child", "closed", with(news("finished", 7 * hour), "labels", json!({"paseo.parent-agent-id": "seen"})), &done(7 * hour));
    // This one had gone on by itself, and was at work when Paseo was closed.
    p.set("cut", "closed", with(news("finished", 7 * hour), "lastActivityAt", json!(at(7 * hour - 30))), &at_work());
    // Whatever was read is in nobody's way.
    for i in 0..50 {
        p.set(&format!("read {i}"), "closed", json!({"requiresAttention": false}), &[]);
    }
    if let Some(Ok(rows)) = &mut p.0.facts().listing {
        rows[0]["waitingOn"] = json!(1); // whoever that was, it is closed too
        rows[0].as_object_mut().unwrap().remove("updatedAt");
    }
    // What it has left running is not the agent.
    p.0.facts().procs.push((50, proc("claude -p x", 60.0)));
    p.0.facts().variables = vec![(50, "PASEO_AGENT_ID", "new".into())];
    let listed = p.listed();
    assert_eq!(listed, [("failed".into(), "Failed and stopped".into()), ("new".into(), "Done, not viewed (7 h ago)".into())]);
    let new = p.0.look().agents.into_iter().find(|a| a.id == "new").unwrap();
    assert!(new.new && new.asks == "Shall I push it?" && new.quiet >= 7 * hour && new.pid.is_none() && new.found && new.closed);
    assert!(!p.0.facts().asked.iter().any(|asked| asked.contains("permit"))); // nobody can ask any more
    // Somebody looks at it, or goes on with it in a terminal: then it is listed as that.
    p.set("new", "closed", json!({"requiresAttention": false}), &done(7 * hour));
    assert_eq!(p.0.look().agents.len(), 1);
    p.set("new", "closed", news("finished", 7 * hour), &done(7 * hour));
    assert_eq!(p.0.look().agents.len(), 2);
    p.0.facts().procs.push((10, proc("omp", 60.0)));
    let log = p.0.folder.write(&session_file(), &at_work());
    let meta = with(with(news("finished", 7 * hour), "persistence", json!({"nativeHandle": log})), "lastStatus", json!("closed"));
    let meta = with(meta, "runtimeInfo", json!({"sessionId": ID}));
    p.0.folder.write(".paseo/agents/shop/new.json", &[meta]);
    let agents = p.0.look().agents;
    assert!(agents.iter().any(|a| a.alone && a.group == Group::Working) && !agents.iter().any(|a| a.id == "new"), "{agents:?}");
    // A child that is closed between two lists is no news either.
    p.set("child", "running", json!({"labels": {"paseo.parent-agent-id": "seen"}}), &at_work());
    assert!(p.listed().iter().any(|(id, _)| id == "child"));
    let of_child = with(with(news("finished", 0), "labels", json!({"paseo.parent-agent-id": "seen"})), "lastStatus", json!("closed"));
    p.0.folder.write(".paseo/agents/shop/child.json", &[of_child]);
    assert!(!p.0.look().agents.iter().any(|a| a.id == "child"));
    // Those of a program whose logs whodo does not know, whatever they did since; and more than forty nobody reads.
    let mut p = WithPaseo::new();
    for i in 0..45 {
        let of_another = with(with(news("finished", hour), "provider", json!("gemini")), "lastActivityAt", json!(at(600)));
        p.set(&format!("{i:02}"), "closed", with(of_another, "persistence", json!({"nativeHandle": "g"})), &[]);
    }
    assert!(p.listed().len() == 40 && p.0.look().agents.iter().all(|a| a.quiet >= hour && a.ended.is_some()));
}

#[test]
fn claude_code_in_paseo_waits_for_its_subagents() {
    let mut p = WithPaseo::new();
    // Its turn is over, and Paseo calls that finished; but its subagent works in the background, and then it goes on.
    let of_a =
        json!({"provider": "claude", "requiresAttention": true, "attentionReason": "finished", "persistence": {"nativeHandle": OTHER}});
    p.set("a", "idle", of_a.clone(), &[]);
    p.0.facts().procs.push((20, Proc { ppid: 91, ..proc("claude", 0.0) })); // it has begun in the same second
    p.0.facts().variables = vec![(20, "PASEO_AGENT_ID", "a".into())];
    let over = claude("assistant", 60, json!([{"type": "text", "text": "A subagent reads the code."}]), json!({"stop_reason": "end_turn"}));
    p.0.folder.write(&format!("claude/projects/w/{OTHER}.jsonl"), &[claude("user", 90, json!("Review it"), json!({})), over]);
    let reads = json!([{"type": "tool_use", "id": "x", "name": "Read", "input": {"file_path": "a.rs"}}]);
    let child = format!("claude/projects/w/{OTHER}/subagents/agent-1.jsonl");
    p.0.folder.write(&child, &[claude("assistant", 5, reads, json!({"stop_reason": "tool_use"}))]);
    assert_eq!(p.listed(), [("a".into(), "Its subagent is working".into())]);
    // In the moment between its subagent's end and its next turn it is not stuck, for however long that has worked.
    let says = |ago: i64, text: &str| claude("assistant", ago, json!([{"type": "text", "text": text}]), json!({"stop_reason": "end_turn"}));
    let log = [claude("user", 990, json!("Review it"), json!({})), says(900, "A subagent reads the code.")];
    p.0.folder.write(&format!("claude/projects/w/{OTHER}.jsonl"), &log);
    p.0.folder.write(&child, &[says(0, "All good.")]);
    p.set("a", "running", of_a.clone(), &[]);
    p.listed();
    let a = p.0.agent();
    assert!(a.doing.starts_with("Stopped, no jobs running") && a.quiet < 60 && !a.stuck, "{}", a.doing);
    p.0.folder.write(
        &child,
        &[claude(
            "assistant",
            5,
            json!([{"type": "tool_use", "id": "x", "name": "Read", "input": {}}]),
            json!({"stop_reason": "tool_use"}),
        )],
    );
    p.set("a", "idle", of_a.clone(), &[]);
    assert_eq!(p.listed(), [("a".into(), "Its subagent is working".into())]);
    // Paseo is quit, and that ends both.
    p.set("a", "closed", of_a, &[]);
    p.runs(92);
    assert_eq!(p.cut(0.0), [("a".to_owned(), true)]);
}

#[test]
fn a_subagent_that_is_done_is_not_waited_for() {
    // In auto mode, the usual one in Paseo, a subagent of Claude Code ends with a call, and only a note beside its log says that it is
    // done. A workflow keeps a journal beside the logs of its agents.
    let report = json!([{"type": "tool_use", "id": "h", "name": "SubagentHandback", "input": {"message": "All good."}}]);
    let taken = json!([{"type": "tool_result", "tool_use_id": "h", "content": "Report delivered to your caller."}]);
    let handed = vec![claude("assistant", 25, report, json!({"stop_reason": "tool_use"})), claude("user", 24, taken, json!({}))];
    let note = vec![json!({"agentType": "Explore", "finished": true})];
    let says = |ago: i64, text: &str| claude("assistant", ago, json!([{"type": "text", "text": text}]), json!({"stop_reason": "end_turn"}));
    let journal = vec![json!({"type": "started", "agentId": "1"}), json!({"type": "result", "agentId": "1", "result": "All good."})];
    for files in [
        [("agent-1.jsonl", handed), ("agent-1.meta.json", note)],
        [("workflows/wf_1/agent-1.jsonl", vec![says(24, "All good.")]), ("workflows/wf_1/journal.jsonl", journal)],
    ] {
        let mut p = WithPaseo::new();
        let of_a =
            json!({"provider": "claude", "requiresAttention": true, "attentionReason": "finished", "persistence": {"nativeHandle": OTHER}});
        p.set("a", "idle", of_a.clone(), &[]);
        p.0.facts().procs.push((20, Proc { ppid: 91, ..proc("claude", 900.0) }));
        p.0.facts().variables = vec![(20, "PASEO_AGENT_ID", "a".into())];
        let log = [claude("user", 90, json!("Review it"), json!({})), says(5, "Nothing is wrong. Shall I merge it?")];
        p.0.folder.write(&format!("claude/projects/w/{OTHER}.jsonl"), &log);
        for (name, records) in &files {
            p.0.folder.write(&format!("claude/projects/w/{OTHER}/subagents/{name}"), records);
        }
        assert_eq!(p.listed(), [("a".into(), "Done, not viewed (just now)".into())], "{}", files[1].0);
        assert!(!p.0.facts().asked.iter().any(|asked| asked.starts_with("permit"))); // nobody is there who could ask
        // Paseo is quit.
        p.set("a", "closed", of_a, &[]);
        p.runs(92);
        assert_eq!(p.cut(0.0), []);
    }
}

#[test]
fn an_agent_that_only_watches_its_pull_request_is_done() {
    let mut p = WithPaseo::new();
    let unread = json!({"requiresAttention": true, "attentionReason": "finished", "attentionTimestamp": at(5), "lastActivityAt": at(5)});
    // Both had started a server, which has ended since.
    let server = json!({"toolCallId": "b", "toolName": "bash", "details": {"backgroundJobs": [{"id": "x", "observeOnly": true}]}});
    for id in ["done", "waits"] {
        let log = [at_work(), vec![message("toolResult", 9, server.clone()), said(5, "stop", "The pull request is open.")]].concat();
        p.set(id, "idle", unread.clone(), &log);
    }
    // Paseo counts the pull request like whatever else an agent has started, also among its jobs.
    if let Some(Ok(rows)) = &mut p.0.facts().listing {
        (rows[0]["waitingOn"], rows[1]["waitingOn"]) = (json!(1), json!(2));
        rows.as_array_mut().unwrap().iter_mut().for_each(|row| row["backgroundWork"] = json!({"count": 1}));
    }
    let watched = |id: &str| json!({"url": format!("https://x.dev/{id}"), "watchers": [{"agentId": id}]});
    p.0.folder.write(".paseo/change-request-watches.json", &[json!([watched("done"), watched("waits")])]);
    let listed = [("done", "Done, not viewed (just now)"), ("waits", "Waiting for 1 agent or job")];
    assert_eq!(p.listed(), listed.map(|(id, doing)| (id.to_owned(), doing.to_owned())));
    // It is quit, and goes on watching once it is back.
    p.runs(92);
    assert_eq!(p.cut(0.0), [("waits".to_owned(), true)]);
}

#[test]
fn what_nobody_has_seen_on_friday_is_there_on_monday() {
    let mut p = WithPaseo::new();
    let friday = 64 * 3600; // at five; now it is nine
    for (id, reason) in [("asks", "finished"), ("failed", "error")] {
        let unread =
            json!({"requiresAttention": true, "attentionReason": reason, "attentionTimestamp": at(friday), "lastActivityAt": at(friday)});
        p.set(id, "closed", unread, &[task(), said(friday, "stop", "Shall I push it?")]);
    }
    p.of_one_second();
    let agents = p.0.look().agents;
    assert_eq!(
        agents.iter().map(|a| (a.group, a.asks.as_str())).collect::<Vec<_>>(),
        [(Group::Idle, "Shall I push it?"), (Group::Needs, "")]
    );
}

#[test]
fn many_that_were_closed_in_the_same_second_are_listed() {
    // As Paseo writes it down when a whole workspace is marked as read. An order that is not the same each time ends the program.
    let mut p = WithPaseo::new();
    let unread = json!({"requiresAttention": true, "attentionReason": "finished", "attentionTimestamp": at(60), "lastActivityAt": at(60)});
    for i in 0..60 {
        p.set(&format!("a{i:02}"), "closed", unread.clone(), &[task(), said(60, "stop", "Done.")]);
    }
    p.of_one_second();
    let first: Vec<String> = (0..40).map(|i| format!("a{i:02}")).collect(); // none is later than another, so they stay as Paseo has them
    assert_eq!(p.listed().into_iter().map(|(id, _)| id).collect::<Vec<_>>(), first);
}

#[test]
fn a_result_after_a_job_in_the_background_is_news_as_well() {
    // It was done, a job that it had left in the background ended days later, and it went on by itself until it was done again. As
    // long as nobody looks Paseo keeps the first time, and an hour after the second one it has closed the agent.
    let hour = 3600;
    let unread = json!({"requiresAttention": true, "attentionReason": "finished", "attentionTimestamp": at(100 * hour), "lastActivityAt": at(7 * hour - 300)});
    let goes_on = json!({"type": "custom_message", "customType": "async-notify", "timestamp": at(7 * hour)});
    let log = |last: Value| vec![task(), said(100 * hour, "stop", "The tests run now."), goes_on.clone(), last];
    let mut p = WithPaseo::new();
    p.set("done", "closed", unread.clone(), &log(said(7 * hour - 300, "stop", "They pass. Shall I merge it?")));
    // This one was at work when Paseo was closed.
    p.set("cut", "closed", unread, &log(said(7 * hour - 300, "toolUse", "x")));
    assert_eq!(p.listed(), [("done".into(), "Done, not viewed (6 h ago)".into())]);
    assert_eq!(p.0.look().agents[0].asks, "Shall I merge it?");
}

#[test]
fn a_chat_ends_with_its_app() {
    const APP: &str = "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex app-server";
    let mut home = codex(APP, true, &[exec(9)]);
    assert_eq!((home.agent().app.as_str(), home.agent().pid), ("ChatGPT", None));
    home.facts().procs = alone_there();
    home.facts().files.clear();
    assert_eq!(gone(&mut home), [("Fix the cart".to_owned(), "Shop".to_owned())]);
}

#[test]
fn a_paseo_that_was_closed_for_a_moment_is_noticed() {
    let mut home = home(&[]);
    home.paseo("p1", "omp", json!({}));
    home.folder.write(".paseo/paseo.pid", &[json!({"pid": 90})]);
    let runs = |daemon: i32| {
        let below = Proc { ppid: 90, ..proc("Paseo Daemon", 900.0) };
        vec![(90, proc("Paseo Supervisor", 900.0)), (daemon, below)]
    };
    let mut look = |daemon: i32| {
        home.facts().procs = runs(daemon);
        home.collector.snapshot().map(|s| s.agents.len())
    };
    assert_eq!([look(91), look(91), look(92), look(92)], [Ok(1), Ok(1), Ok(0), Ok(1)]);
}

#[test]
fn a_program_that_watches_the_code_hides_nothing() {
    let below = |args: &str, age: f64| (11, Proc { ppid: 10, ..proc(args, age) });
    let result = message("toolResult", 650, json!({"toolCallId": "a", "isError": false}));
    let mut home = home(&[task(), said(700, "toolUse", "x"), bash("a", 690, "make"), result]);
    home.facts().procs.push(below("node /w/shop/node_modules/typescript/bin/tsc --watch", 500.0));
    let a = home.agent();
    assert_eq!((a.doing.as_str(), a.stuck), ("No response from the model (10 min)", true));
    let mut home = self::home(&[task(), said(700, "toolUse", "x"), started("a", "bash", 690, json!({"command": "make"}))]);
    home.facts().procs.push(below("node /w/shop/node_modules/typescript/bin/tsc --watch", 695.0));
    assert_eq!(home.agent().doing, "Running a command (11 min)"); // that began before the command
    home.facts().procs[1].1.age = 600.0;
    assert_eq!(home.agent().doing, "Checking code for errors (11 min)");
}

#[test]
fn the_servers_of_its_tools_are_no_jobs() {
    let log = [task(), said(700, "toolUse", "x"), started("a", "wait", 690, json!({}))];
    let doing = |age: f64| {
        let mut home = home(&log);
        home.facts().procs.push((11, Proc { ppid: 10, ..proc("node /x/mcp-server.js", age) }));
        home.agent().doing
    };
    assert_eq!(doing(598.0), "Waiting for an update (11 min)"); // the program itself began two seconds before it
    assert_eq!(doing(300.0), "Waiting for its background job");
}

#[test]
fn a_question_at_the_end_is_for_whoever_reads_the_reply() {
    // A server tells only what has changed: that there is no question any more has to be told too.
    let answered = serde_json::to_value(home(&[task(), said(5, "toolUse", "I push it.")]).agent()).unwrap();
    assert_eq!((&answered["asks"], &answered["app"]), (&json!(""), &json!("")));
    let mut home = home(&[task(), said(5, "stop", "Done. Shall I push it?")]);
    let a = home.agent();
    assert!(a.alone && a.group == Group::Idle && a.asks == "Shall I push it?" && a.question.is_empty());
    // It has gone on by itself, and nobody has answered.
    let went_on = [said(95, "stop", "Done. Shall I push it?"), message("developer", 20, json!({"content": "<system-reminder>"}))];
    let a = self::home(&[&[task()][..], &went_on, &[said(5, "stop", "Nothing has changed.")]].concat()).agent();
    assert!(a.asks == "Shall I push it?" && (89..=91).contains(&a.went_on) && (94..=97).contains(&a.asked_ago()) && a.asks_at.is_some());
    let list = to_do(json!([{"content": "Push it", "status": "pending"}]));
    let log = home.folder.write("log.jsonl", &[task(), list, said(5, "stop", "Done. Which one?")]);
    let meta =
        json!({"lastStatus": "idle", "requiresAttention": true, "attentionReason": "finished", "persistence": {"nativeHandle": log}});
    home.facts().procs.clear();
    home.paseo("one", "omp", meta.clone());
    home.paseo("two", "omp", meta);
    for (parent, read) in [("one", true), ("gone", false)] {
        if let Some(Ok(rows)) = &mut home.facts().listing {
            rows[1]["labels"] = json!({"paseo.parent-agent-id": parent});
            rows.as_array_mut().unwrap().iter_mut().for_each(|row| row["status"] = json!("idle"));
        }
        home.collector.paseo.at = None; // ask it again
        let mut found: Vec<_> = home.look().agents.into_iter().map(|a| (a.left(), a.id, a.asks)).collect();
        found.sort_by(|a, b| a.1.cmp(&b.1));
        let asks = "Which one?".to_owned();
        // What is left on its list is for that one to see, too.
        let of_two = if read { (0, "two".into(), String::new()) } else { (1, "two".into(), asks.clone()) };
        assert_eq!(found, [(1, "one".into(), asks), of_two]);
    }
}

#[test]
fn the_latest_codex_limits_count() {
    let limits = |ago: i64, used: i64, resets: f64| {
        json!({"timestamp": at(ago), "type": "event_msg", "payload": {"type": "token_count",
            "rate_limits": {"primary": {"used_percent": used, "window_minutes": 300, "resets_at": clock::now() + resets}}}})
    };
    let later = json!({"timestamp": at(1), "type": "event_msg", "payload": {"type": "task_started"}}); // says nothing about limits
    for (one, two, expected) in [
        (vec![limits(9, 80, 3600.0)], vec![limits(600, 30, 3600.0), later.clone()], 80.0),
        (vec![limits(600, 30, 3600.0)], vec![limits(9, 80, 3600.0)], 80.0),
        (vec![limits(9, 80, -5.0)], vec![limits(600, 30, 3600.0)], 0.0),
    ] {
        let mut home = home(&[]);
        for (id, log) in [(ID, one), (OTHER, two)] {
            home.folder.write(&format!("codex/sessions/2026/01/01/rollout-x-{id}.jsonl"), &log);
            home.paseo(id, "codex", json!({"persistence": {"nativeHandle": id}}));
        }
        assert_eq!(home.look().limits[0].accounts[0].windows[0].used, expected);
    }
}

#[test]
fn two_agents_on_one_file() {
    let edit = |ago| {
        let call = json!([{"type": "toolCall", "id": "a", "name": "write", "arguments": {"path": "cart.ts", "content": ""}}]);
        [
            message("assistant", ago, json!({"stopReason": "toolUse", "content": call})),
            message("toolResult", ago, json!({"toolCallId": "a", "isError": false})),
        ]
    };
    for (ago, expected) in [(60, 1), (4000, 0)] {
        let mut home = home(&[&[task()], &edit(60)[..]].concat());
        let other = [&[json!({"type": "session", "cwd": "/w/shop"}), task()], &edit(ago)[..]].concat();
        let path = home.folder.write(&format!("other_{OTHER}.jsonl"), &other);
        home.paseo("p1", "omp", json!({"provider": "omp", "persistence": {"nativeHandle": path}}));
        let s = home.look();
        assert_eq!(s.shared.len(), expected);
        if expected == 1 {
            assert_eq!(s.shared[0], ("/w/shop/cart.ts".into(), vec!["Fix the cart".into(), "Pay".into()]));
            assert_eq!(s.agents[0].shared, [("cart.ts".to_owned(), vec!["Fix the cart".to_owned()])]);
        }
    }
}

/// CPU percent per process after each round of a second; a process is (id, parent, own seconds, seconds of ended children).
fn rounds(rounds: &[&[(i32, i32, f64, f64)]]) -> Vec<Vec<(i32, i64)>> {
    let folder = Folder::new();
    let folders = Folders {
        home: folder.0.clone(),
        paseo: folder.0.clone(),
        claude: folder.0.clone(),
        codex: folder.0.clone(),
        opencode: folder.0.clone(),
        opencode_config: folder.0.clone(),
        app: folder.0.join("app.json"),
    };
    let mut collector = Collector::new(Box::new(Fake::default()), folders);
    let round = |processes: &&[(i32, i32, f64, f64)]| {
        let one = |(pid, ppid, spent, reaped): &(i32, i32, f64, f64)| {
            (*pid, Proc { ppid: *ppid, spent: *spent, reaped: *reaped, ..Proc::default() })
        };
        let mut procs: Procs = processes.iter().map(one).collect();
        if let Some(before) = &mut collector.before {
            before.0 = clock::mono() - 1.0;
        }
        collector.measure(&mut procs);
        procs.iter().map(|(pid, p)| (*pid, p.cpu.round() as i64)).collect()
    };
    rounds.iter().map(round).collect()
}

#[test]
fn short_jobs_belong_to_who_started_them() {
    assert_eq!(rounds(&[&[(1, 0, 0.0, 0.0)], &[(1, 0, 0.0, 0.8)]])[1], [(1, 80)]);
}

#[test]
fn a_long_job_is_not_counted_again_when_it_ends() {
    let running = |spent| [(1, 0, 0.0, 0.0), (2, 1, 0.0, 0.0), (3, 2, spent, 0.0)];
    let seen = rounds(&[&running(60.0), &running(61.0), &[(1, 0, 0.0, 61.5)]]);
    assert_eq!(seen[1..], [vec![(1, 0), (2, 0), (3, 100)], vec![(1, 50)]]);
}

#[test]
fn a_look_right_behind_another_measures_nothing_new() {
    let mut home = home(&[task()]);
    home.facts().procs[0].1.cpu = 50.0;
    let first = home.look();
    home.facts().procs[0].1.spent = 9.0;
    let second = home.look();
    assert!(first.cpu > 0.0 && (first.cpu, first.agents[0].cpu) == (second.cpu, second.agents[0].cpu));
}

#[test]
fn time_collected_a_round_late() {
    let seen = rounds(&[&[(1, 0, 0.0, 0.0), (2, 1, 60.0, 0.0)], &[(1, 0, 0.0, 0.0)], &[(1, 0, 0.0, 60.0)]]);
    assert_eq!(seen[1..], [vec![(1, 0)], vec![(1, 0)]]);
}

#[test]
fn a_real_snapshot_of_this_computer_is_whole() {
    let folder = Folder::new();
    fs::create_dir_all(folder.0.join(".omp/agent")).unwrap();
    let folders = Folders {
        home: folder.0.clone(),
        paseo: folder.0.clone(),
        claude: folder.0.clone(),
        codex: folder.0.clone(),
        opencode: folder.0.clone(),
        opencode_config: folder.0.clone(),
        app: folder.0.join("app.json"),
    };
    struct Mostly;
    impl World for Mostly {
        fn processes(&self, known: &[i32]) -> Procs {
            Here.processes(known)
        }
        fn cpu_ticks(&self) -> [u64; 4] {
            Here.cpu_ticks()
        }
        fn open_files(&self, _: &[i32]) -> Vec<(i32, String)> {
            vec![]
        }
        fn variable(&self, _: i32, _: &str) -> Option<String> {
            None
        }
        fn folder(&self, _: i32) -> Option<String> {
            None
        }
        fn claude(&self, _: Option<PathBuf>) -> direct::Question {
            Box::new(|| None)
        }
        fn codex(&self, _: PathBuf) -> direct::Question {
            Box::new(|| None)
        }
        fn opencode(&self, _: opencode::Service, _: [PathBuf; 2], _: Wish, _: Arc<Vec<Value>>) -> direct::Question {
            Box::new(|| None)
        }
        fn terminal(&self, _: i32) -> Option<String> {
            None
        }
        fn memory_free(&self) -> Option<i64> {
            Here.memory_free()
        }
        fn rest(&self) -> Box<dyn FnOnce() -> (Rest, Vec<sys::rest::Waker>) + Send> {
            Here.rest()
        }
        fn paseo(&self, _: &[&str]) -> Answer {
            Answer::Missing
        }
        fn usage(&self) -> Box<dyn FnOnce() -> String + Send> {
            Box::new(String::new)
        }
        fn arguments(&self, _: i32) -> Vec<String> {
            vec![]
        }
        fn containers(&self) -> Engine {
            Engine::default()
        }
    }
    let mut collector = Collector::new(Box::new(Mostly), folders);
    collector.costed = 2;
    collector.snapshot().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let s = collector.snapshot().unwrap();
    assert!((0.0..=100.0).contains(&s.cpu) && s.disk_total > 0.0 && s.hourly.len() == 24 && s.today == Some(0.0));
    let copy: Snapshot = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(copy.others.len(), s.others.len());
}

const CLAUDE: &str = "01a2b3a6-fe7e-427d-8b76-732b8c883840";
const CODEX: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883850";

/// A computer without Paseo and omp, where Claude Code runs in a terminal and its log ends with these.
fn only_claude(status: Value, log: &[Value]) -> Home {
    let home = home(&[]);
    fs::remove_dir_all(home.folder.0.join(".omp")).unwrap();
    let mut entry = json!({"pid": 20, "sessionId": CLAUDE, "cwd": "/w/shop", "name": "shop-5f", "kind": "interactive"});
    entry.as_object_mut().unwrap().extend(status.as_object().unwrap().clone());
    fs::create_dir_all(home.folder.0.join("claude")).unwrap();
    home.folder.write(
        &format!(".claude/projects/-w-shop/{CLAUDE}.jsonl"),
        &[&[claude("user", 60, json!("Fix the cart"), json!({}))], log].concat(),
    );
    let mut facts = home.facts();
    facts.procs = vec![(20, proc("claude --resume", 600.0))];
    facts.claude = Some(vec![entry]);
    drop(facts);
    home
}

fn call(id: &str, tool: &str, input: Value) -> Value {
    claude("assistant", 9, json!([{"type": "tool_use", "id": id, "name": tool, "input": input}]), json!({}))
}

#[test]
fn claude_in_a_terminal() {
    let push = call("a", "Bash", json!({"command": "git push"}));
    let waits = |what: &str| json!({"status": "waiting", "waitingFor": what});
    let a = only_claude(waits("permission prompt"), std::slice::from_ref(&push)).agent();
    assert_eq!((a.tool.as_str(), a.alone, a.name.as_str(), a.project.as_str()), ("claude", true, "Fix the cart", "Shop"));
    assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Needs, "Needs your permission", "git push"));
    assert_eq!((a.requests.len(), a.pid, a.found), (0, Some(20), true)); // only its terminal can answer
    // Two calls at once: which one it asks about is not known, so none is shown.
    let a = only_claude(waits("permission prompt"), &[push.clone(), call("b", "Bash", json!({"command": "rm -r x"}))]).agent();
    assert_eq!((a.group, a.question.as_str()), (Group::Needs, ""));
    let a = only_claude(waits("permission prompt"), &[call("a", "Task", json!({"description": "look around"}))]).agent();
    assert_eq!(a.question, ""); // a subagent asks, and its request is not in this log
    let ask = call("a", "AskUserQuestion", json!({"questions": [{"question": "Which color?"}]}));
    let a = only_claude(waits("input needed"), std::slice::from_ref(&ask)).agent();
    assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Needs, "Asking you a question", "Which color?"));
    // What it says counts more than what its log looks like.
    let a = only_claude(json!({"status": "busy"}), &[ask]).agent();
    assert_eq!(a.group, Group::Working);
    let done = claude("assistant", 900, json!([{"type": "text", "text": "Done."}]), json!({"stop_reason": "end_turn"}));
    let a = only_claude(json!({"status": "busy"}), std::slice::from_ref(&done)).agent();
    assert!(a.group != Group::Idle && a.doing != "Stopped, no jobs running (15 min)", "{}", a.doing);
    let a = only_claude(json!({"status": "idle"}), &[push]).agent();
    assert_eq!((a.group, a.doing.starts_with("Done, your turn")), (Group::Idle, true));
    // Its turn is over, and something goes on in the background: what it asked at the end is still for the user.
    let asks = claude("assistant", 5, json!([{"type": "text", "text": "Done. Shall I push it?"}]), json!({"stop_reason": "end_turn"}));
    let a = only_claude(json!({"status": "idle", "state": "working"}), std::slice::from_ref(&asks)).agent();
    assert_eq!((a.group, a.doing.as_str(), a.asks.as_str()), (Group::Waiting, "Between two steps", "Shall I push it?"));
    let mut busy = only_claude(json!({"status": "busy"}), &[asks]);
    let a = busy.agent();
    assert_eq!((a.group, a.asks.as_str()), (Group::Working, "")); // it is at work again
    // Or a subagent still is that it has left in the background: then it is busy for itself, too.
    busy.folder.write(&format!(".claude/projects/-w-shop/{CLAUDE}/subagents/agent-1.jsonl"), &[call("x", "Read", json!({}))]);
    let a = busy.agent();
    assert_eq!((a.group, a.doing.as_str(), a.asks.as_str()), (Group::Working, "Its subagent is working", "Shall I push it?"));
    let a = only_claude(json!({"status": "dreaming"}), &[done]).agent();
    assert_eq!((a.group, a.doing.as_str(), a.stuck), (Group::Waiting, "State unknown", false));
}

#[test]
fn claude_code_is_not_done_while_its_subagents_work() {
    let done = |ago: i64| claude("assistant", ago, json!([{"type": "text", "text": "I wait."}]), json!({"stop_reason": "end_turn"}));
    let ends = |subagent: bool, goes_on: bool| {
        let mut p = WithPaseo(only_claude(json!({"status": "idle", "state": "working"}), &[done(50)]));
        let reads = call("x", "Read", json!({"file_path": "a.rs"}));
        if subagent {
            p.0.folder.write(&format!(".claude/projects/-w-shop/{CLAUDE}/subagents/agent-1.jsonl"), &[reads]);
        }
        assert_eq!(p.0.agent().doing, if subagent { "Its subagent is working" } else { "Between two steps" });
        if goes_on {
            p.0.folder.append(&format!(".claude/projects/-w-shop/{CLAUDE}.jsonl"), &crate::logs::tests::line(&done(2)));
        }
        // Its window is closed.
        (p.0.facts().procs, p.0.facts().claude) = (alone_there(), Some(vec![]));
        p.cut(6.0).len()
    };
    // A server that it has left running is not its work.
    assert_eq!([ends(true, false), ends(true, true), ends(false, false)], [1, 0, 0]);
}

#[test]
fn who_goes_on_with_an_agent_in_a_terminal_has_read_what_it_said() {
    let hour = 3600;
    let unread =
        |why: &str| json!({"requiresAttention": true, "attentionReason": why, "attentionTimestamp": at(hour), "lastActivityAt": at(hour)});
    let mut p = WithPaseo::new();
    for life in ["idle", "closed"] {
        let there = [message("user", 60, json!({"content": "Go on"})), said(30, "stop", "Done again.")];
        p.set(life, life, unread("finished"), &[&[task(), said(hour, "stop", "Done.")][..], &there].concat());
    }
    // What is written after one has failed is no work.
    let failed = message("assistant", hour, json!({"stopReason": "error", "errorMessage": "429", "content": []}));
    let closed = json!({"type": "custom", "customType": "session_exit", "timestamp": at(0), "data": {"kind": "normal"}});
    p.set("failed", "closed", unread("error"), &[task(), failed, closed]);
    let listed = [("failed", "Failed and stopped"), ("idle", "Idle (just now)")];
    assert_eq!(p.listed(), listed.map(|(id, doing)| (id.to_owned(), doing.to_owned())));
    assert!(!p.0.look().agents.iter().any(|a| a.new));
}

#[test]
fn an_agent_that_is_done_in_paseo_may_go_on_in_a_terminal() {
    let with = |status: &str, ago: i64, terminal: Value, last: &Value| {
        let mut home = only_claude(terminal, std::slice::from_ref(last));
        home.collector.folders.claude = home.folder.0.join(".claude");
        home.paseo("p1", "claude", json!({"provider": "claude", "persistence": {"nativeHandle": CLAUDE}, "lastActivityAt": at(ago)}));
        if let Some(Ok(rows)) = &mut home.facts().listing {
            rows[0]["status"] = json!(status);
        }
        let a = home.agent();
        (a.alone, a.group, a.question)
    };
    // The user goes on with it there within the hour that Paseo keeps it open, and it asks for something.
    let asks = json!({"status": "waiting", "waitingFor": "permission prompt"});
    let push = call("a", "Bash", json!({"command": "git push"}));
    for status in ["idle", "error"] {
        assert_eq!(with(status, 600, asks.clone(), &push), (true, Group::Needs, "git push".into()), "{status}");
    }
    // It goes on in Paseo, and the terminal is only still open.
    let done = claude("assistant", 5, json!([{"type": "text", "text": "Done."}]), json!({"stop_reason": "end_turn"}));
    assert_eq!(with("idle", 5, json!({"status": "idle"}), &done), (false, Group::Idle, String::new()));
}

#[test]
fn claude_in_an_app() {
    const OWN: &str =
        "/Users/me/Library/Application Support/Claude/claude-code/2.1.353/aa46/claude.app/Contents/MacOS/claude --args-from-env";
    let ask = call("a", "AskUserQuestion", json!({"questions": [{"question": "Tea or coffee?"}]}));
    let within = |args: &str, entry: &'static str, noted: bool| {
        let mut home = only_claude(json!({"status": "waiting", "waitingFor": "input needed"}), std::slice::from_ref(&ask));
        let above = (19, proc("/Applications/Claude.app/Contents/Helpers/disclaimer /Users/me/x/claude", 700.0));
        home.facts().procs = vec![above, (20, Proc { ppid: 19, ..proc(args, 600.0) })];
        home.facts().variables = vec![(20, "CLAUDE_CODE_ENTRYPOINT", entry.into())];
        if noted {
            home.folder.write(".claude/sessions/20.json", &[json!({"pid": 20})]);
        }
        home.look().agents.into_iter().map(|a| (a.group, a.question.clone(), a.app.clone(), a.process())).collect::<Vec<_>>()
    };
    let asks = |app: &str| vec![(Group::Needs, "Tea or coffee?".to_owned(), app.to_owned(), Some(20))];
    assert_eq!(within(OWN, "claude-desktop", false), asks("Claude"));
    // Whatever the program is called, Claude Code itself keeps a note about it.
    assert_eq!(within("/Users/me/.local/share/claude/versions/2.1.353 --resume", "claude-vscode", true), asks("Claude"));
    assert_eq!(within("/Users/me/.local/share/claude/versions/2.1.353 --resume", "cli", true), asks(""));
}

#[test]
fn claude_is_listed_once() {
    let mut both = only_claude(json!({"status": "busy"}), &[]);
    both.paseo("p1", "claude", json!({"provider": "claude", "persistence": {"nativeHandle": CLAUDE}}));
    assert_eq!(both.agent().full, "p1");
    // One that another agent started is a job of that one.
    let mut inside = only_claude(json!({"status": "busy"}), &[]);
    let path = inside.folder.write(&session_file(), &[json!({"type": "session", "cwd": "/w/shop"}), task()]);
    inside.folder.write(".omp/agent/terminal-sessions/ttys001", &[json!("/w/shop"), json!(path.to_str().unwrap())]);
    inside.facts().procs = vec![(10, proc("omp", 900.0)), (20, Proc { ppid: 10, ..proc("claude -p x", 600.0) })];
    assert_eq!(inside.agent().tool, "omp");
    // Paseo started it, but does not list it any more.
    let mut gone = only_claude(json!({"status": "busy"}), &[]);
    gone.facts().variables = vec![(20, "PASEO_AGENT_ID", "p9".into())];
    assert!(gone.look().agents.is_empty());
}

#[test]
fn omp_before_its_first_answer() {
    // Its log comes with the answer; until then its history has what the user wrote.
    let mut home = home(&[]);
    fs::remove_file(home.folder.0.join(session_file())).unwrap();
    home.facts().folders = vec![(10, "/w/shop")];
    let history = rusqlite::Connection::open(home.folder.0.join(".omp/agent/history.db")).unwrap();
    history.execute("create table history (id integer primary key, prompt text, created_at integer, session_id text)", []).unwrap();
    let mut write = |prompt: &str, ago: i64| {
        let row = (prompt, clock::now() as i64 - ago, ID);
        history.execute("insert into history (prompt, created_at, session_id) values (?1, ?2, ?3)", row).unwrap();
        home.look().agents.iter().map(|a| (a.task.clone(), a.project.clone(), a.doing.clone(), a.group)).collect::<Vec<_>>()
    };
    assert_eq!(write("/model", 20), []); // for omp itself
    let thinks = [("Fix the cart".to_owned(), "Shop".to_owned(), "Thinking".to_owned(), Group::Working)];
    assert_eq!(write("Fix the cart", 9), thinks);
    assert_eq!(write("!ls", 5), thinks);
}

#[test]
fn what_omp_asks_and_the_plan_it_shows() {
    let call = |name: &str, input: Value| {
        let calls = json!([{"type": "toolCall", "id": "a", "name": name, "arguments": input}]);
        message("assistant", 9, json!({"stopReason": "toolUse", "content": calls}))
    };
    let begins = |name: &str| json!({"type": "custom", "customType": "tool_execution_start", "timestamp": at(9), "data": {"toolCallId": "a", "toolName": name}});
    let html = "<form><p>Which <b>color</b> &amp; size?</p><fieldset><legend>Color</legend><label><input type=\"radio\"> Red</label></fieldset></form>";
    for (args, question) in [
        (json!({"i": "Asking", "html": html}), "Which color & size? Color"),
        (json!({"i": "Asking", "html": "<form><label>Name <input type=\"text\"></label></form>"}), "Name"),
        (json!({"questions": [{"question": "Which color?"}]}), "Which color?"),
    ] {
        let a = home(&[task(), call("ask", args), begins("ask")]).agent();
        assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Needs, "Asking you a question", question));
    }
    let shown = message(
        "toolResult",
        9,
        json!({"toolCallId": "a", "toolName": "bash", "content": [{"type": "text", "text": "Plan ready for review.\n"}]}),
    );
    let plan = [task(), call("bash", json!({"command": "propose \"shop\""})), begins("bash"), shown, said(9, "aborted", "")];
    let mode = |mode: &str| json!({"type": "mode_change", "timestamp": at(8), "mode": mode});
    let see = |more: &[Value]| home(&[&plan[..], more].concat()).agent().doing;
    assert_eq!(see(&[mode("plan")]), "May be waiting for your answer");
    assert!(see(&[mode("none")]).starts_with("Done"));
    assert_eq!(see(&[mode("plan"), message("user", 5, json!({"content": "Shorter"}))]), "Thinking");
}

fn to_do(tasks: Value) -> Value {
    message("toolResult", 20, json!({"toolCallId": "d", "toolName": "todo", "details": {"phases": [{"tasks": tasks}]}}))
}

#[test]
fn what_is_left_on_its_list() {
    let step = |name: &str, status: &str| json!({"content": name, "status": status});
    let open = json!([step("Find it", "completed"), step("Mend\nit", "in_progress"), step("TOKEN=hunter2hunter2 ./push", "pending")]);
    let begun = [task(), to_do(open)];
    let ends = |more: &[Value]| home(&[&begun[..], more].concat()).agent();
    let over = said(9, "stop", "Done so far.");
    let a = ends(std::slice::from_ref(&over));
    assert_eq!((a.group, a.doing.as_str(), a.left()), (Group::Idle, "2 left to do (just now)", 2));
    assert!(a.wrote.is_some());
    assert!(a.unfinished[0] == "Mend it" && !a.unfinished[1].contains("hunter2"), "{:?}", a.unfinished);
    // While it is at work, that is no news, and neither is what the user has broken off himself, or what was left before he asked
    // for something else. How far it is can be seen all the same.
    let ask = |words: &str| message("user", 5, json!({"content": words}));
    let other = [over.clone(), ask("What time is it?"), said(4, "stop", "Noon.")];
    for (more, doing) in
        [(&[over.clone(), ask("Go on")][..], "Thinking"), (&[said(9, "aborted", "")], "Done, your turn"), (&other, "Done, your turn")]
    {
        let a = ends(more);
        assert_eq!((a.doing.split(" (").next(), a.left(), a.plan.map(|plan| plan.1)), (Some(doing), 0, Some(3)));
    }
    let a = home(&[task(), to_do(json!([step("Find it", "completed")])), over.clone()]).agent();
    assert_eq!((a.doing.as_str(), a.left()), ("Done, your turn (just now)", 0));
    // After three days that is no news any more.
    for (ago, left) in [(3 * 86_400 - 60, 2), (3 * 86_400 + 60, 0)] {
        assert_eq!(ends(&[said(ago, "stop", "Done so far.")]).left(), left, "{ago}");
    }
    // A job that it has left behind is told too, however quiet it is, and still counts as one.
    for cpu in [0.0, 90.0] {
        let mut home = home(&[&begun[..], std::slice::from_ref(&over)].concat());
        home.facts().procs.push((11, Proc { ppid: 10, cpu, ..proc("node build.js", 400.0) }));
        (0..3).for_each(|_| drop(home.look()));
        let a = home.agent();
        assert_eq!((a.doing.as_str(), a.left()), ("2 left, a job is still running", 2), "{cpu}");
        assert!(words::job_goes_on(&a));
    }
    // A text that is no name of a step takes up no more room than one.
    let long = to_do(json!(vec![step(&"x ".repeat(10_000), "pending"); 20]));
    let a = home(&[task(), long, over]).agent();
    assert_eq!((a.left(), a.unfinished.len()), (20, 12));
    assert!(a.unfinished.iter().all(|step| step.len() <= 400));
}

#[test]
fn omp_waits_for_its_own_job() {
    let result = |details: Value| message("toolResult", 15, json!({"toolCallId": "b", "toolName": "bash", "details": details}));
    let moved = |kind: &str, state: &str| json!({"async": {"state": state, "jobId": "build", "type": kind}});
    let beside = |is_only_watched: bool| json!({"backgroundJobs": [{"id": "build", "observeOnly": is_only_watched}]});
    let begun = [task(), to_do(json!([{"content": "Look at the build", "status": "pending"}]))];
    let see = |more: &[Value]| {
        let a = home(&[&begun[..], more].concat()).agent();
        (a.group, a.doing.clone(), a.left())
    };
    let waits = (Group::Waiting, "Waiting for its background job".to_owned(), 0);
    let over = said(9, "stop", "I go on once it is built.");
    for details in [moved("bash", "running"), moved("eval", "running"), beside(false)] {
        assert_eq!(see(&[result(details.clone()), over.clone()]), waits, "{details}");
        // omp does not go on by itself with what the user has broken off.
        assert_eq!(see(&[result(details), said(9, "aborted", "")]), (Group::Idle, "Done, your turn (just now)".into(), 0));
    }
    // A server that it has only started, and a job whose end it knows.
    let left = (Group::Idle, "1 left to do (just now)".to_owned(), 1);
    assert_eq!(see(&[result(beside(true)), over.clone()]), left);
    let ended = json!({"type": "custom", "customType": "job_result", "timestamp": at(12),
        "data": {"toolCallId": "b", "result": {"details": moved("bash", "completed")}}});
    let read = |status: &str| result(json!({"jobs": [{"id": "build", "type": "bash", "status": status}]}));
    for (end, is) in [(ended, &left), (read("failed"), &left), (read("running"), &waits)] {
        assert_eq!(see(&[result(moved("bash", "running")), end.clone(), over.clone()]), *is, "{end}");
    }
    let told = json!({"type": "custom_message", "customType": "async-result", "timestamp": at(8),
        "details": {"jobs": [{"jobId": "build", "type": "bash", "status": "completed"}]}});
    let job = result(moved("bash", "running"));
    assert_eq!(see(&[job.clone(), over.clone(), told.clone()]).1, "Thinking");
    assert_eq!(see(&[job.clone(), over.clone(), told, said(3, "stop", "It is red. I need the key.")]), left);
    // In Paseo, which calls it idle or running, and counts what it waits for. It also counts a server, for as long as that runs, and
    // in a later turn.
    let later = [result(beside(true)), over.clone(), message("user", 8, json!({"content": "Go on"})), to_do(json!([])), over.clone()];
    let server = [result(beside(true)), over.clone()];
    let agents = (Group::Waiting, "Waiting for 1 agent or job".to_owned(), 0);
    let done = (Group::Idle, "Idle (just now)".to_owned(), 0);
    let job = [job, over.clone()];
    let (none, one) = (json!({"count": 0}), json!({"count": 1}));
    // Its reminders count as well, but it does not wait for them. They start it again, so what is left is no news.
    let reminded = json!({"count": 3, "runningCount": 1, "heartbeatCount": 2});
    for (status, log, awaits, work, is) in [
        ("idle", &job[..], 0, &none, &waits),
        ("running", &job, 0, &none, &waits),
        ("idle", &server, 1, &one, &left),
        ("idle", &later, 1, &one, &done),
        ("idle", &server, 2, &one, &agents),
        ("idle", &server, 1, &none, &agents), // the server has ended, and it waits for an agent
        ("idle", &server, 1, &reminded, &done),
        ("idle", &server, 2, &reminded, &agents),
        ("idle", &server, 1, &json!({"count": 2, "runningCount": 0, "heartbeatCount": 2}), &agents),
    ] {
        let mut home = home(&[]);
        let log = home.folder.write("log.jsonl", &[&begun[..], log].concat());
        home.facts().procs.clear();
        home.paseo("one", "omp", json!({"lastStatus": status, "persistence": {"nativeHandle": log}}));
        if let Some(Ok(rows)) = &mut home.facts().listing {
            (rows[0]["status"], rows[0]["waitingOn"], rows[0]["backgroundWork"]) = (json!(status), json!(awaits), work.clone());
        }
        home.collector.paseo.at = None;
        let a = home.agent();
        assert_eq!((a.group, a.doing, a.unfinished.len()), *is, "{status} {awaits} {work}");
    }
}

#[test]
fn claude_code_has_its_list_beside_its_logs() {
    let over = claude("assistant", 5, json!([{"type": "text", "text": "That is all I can do."}]), json!({"stop_reason": "end_turn"}));
    let mut home = only_claude(json!({"status": "idle"}), &[over]);
    let task = |status: &str| [json!({"id": "1", "subject": "Ask for the key", "status": status})];
    home.folder.write(&format!(".claude/tasks/{CLAUDE}/1.json"), &task("pending"));
    let a = home.agent();
    assert_eq!((a.doing.as_str(), &a.unfinished[..]), ("1 left to do (just now)", &["Ask for the key".to_owned()][..]));
    home.folder.write(&format!(".claude/tasks/{CLAUDE}/1.json"), &task("completed"));
    assert_eq!(home.agent().left(), 0);
}

#[test]
fn several_chats_of_omp_in_one_editor() {
    let mut home = home(&[task(), said(9, "stop", "Done")]);
    let first = home.folder.0.join(session_file()).to_str().unwrap().to_owned();
    let second = home.folder.write(
        &format!(".local/share/omp/sessions/-atlas/2026_{OTHER}.jsonl"),
        &[json!({"type": "session", "cwd": "/w/atlas"}), message("user", 5, json!({"content": "Draw"}))],
    );
    fs::remove_dir_all(home.folder.0.join(".omp/agent/terminal-sessions")).unwrap();
    let before = std::time::SystemTime::now() - Duration::from_secs(5);
    fs::File::options().write(true).open(&first).unwrap().set_modified(before).unwrap();
    let mut see = |args: &str| {
        let mut facts = home.facts();
        facts.procs = vec![(10, Proc { ppid: 9, ..proc(args, 600.0) }), (9, proc("/Applications/Zed.app/Contents/MacOS/zed", 700.0))];
        facts.files = vec![(10, first.clone()), (10, second.to_str().unwrap().into())];
        drop(facts);
        home.collector.owners_at = None;
        let mut all: Vec<_> = home.look().agents.into_iter().map(|a| (a.project, a.group, a.app, a.pid)).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    };
    let zed = || "Zed".to_owned();
    assert_eq!(see("omp acp"), [("Atlas".to_owned(), Group::Working, zed(), None), ("Shop".to_owned(), Group::Idle, zed(), None)]);
    assert_eq!(see("omp"), [("Atlas".to_owned(), Group::Working, String::new(), Some(10))]); // the one it went to last
}

#[test]
fn a_program_that_tells_nothing_is_named() {
    let mut home = only_claude(json!({}), &[]);
    home.facts().claude = None;
    let s = home.look();
    assert_eq!((s.mute, s.agents.len()), (vec!["Claude Code".to_owned()], 0));
}

/// Codex in a terminal, its log, and what holds it open.
fn codex(args: &str, held: bool, log: &[Value]) -> Home {
    let home = home(&[]);
    let path = format!("codex/sessions/2026/12/27/rollout-2026-12-27T11-33-05-{CODEX}.jsonl");
    let first = json!({"timestamp": at(60), "type": "session_meta", "payload": {"id": CODEX, "cwd": "/w/shop", "source": "cli"}});
    let asked = json!({"timestamp": at(60), "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Fix the cart"}]}});
    let path = home.folder.write(&path, &[&[first, asked], log].concat());
    let mut facts = home.facts();
    facts.procs = vec![(30, proc(args, 600.0))];
    if held {
        facts.files = vec![(30, path.to_str().unwrap().to_owned())];
    } else {
        facts.codex = vec![json!({"id": CODEX, "preview": "Fix the cart", "cwd": "/w/shop", "path": path.to_str().unwrap(),
            "status": {"type": "active", "activeFlags": ["waitingOnApproval"]}})];
    }
    drop(facts);
    home
}

/// OpenCode in terminals, with the server that they share, and what that says.
fn opencode(windows: &[(i32, &'static str)], said: Vec<Value>) -> Home {
    let home = home(&[]);
    home.folder.write("opencode/service.json", &[json!({"url": "http://127.0.0.1:1", "pid": 50, "password": "x"})]);
    let mut facts = home.facts();
    // The first window has started it.
    let server = Proc { ppid: windows.first().map_or(1, |(pid, _)| *pid), ..proc("/opt/bin/opencode serve --service", 500.0) };
    facts.procs = windows.iter().map(|(pid, _)| (*pid, proc("opencode", 600.0))).chain([(50, server)]).collect();
    facts.folders = windows.to_vec();
    facts.opencode = Some(said);
    drop(facts);
    home
}

fn ids(agents: &[Agent]) -> Vec<&str> {
    agents.iter().map(|a| a.full.as_str()).collect()
}

/// One of several sessions, which this window shows.
fn another(id: &str, window: i32, more: Value, messages: &[Value]) -> Value {
    let mut d = opencode_says(more, messages);
    (d["info"]["id"], d["windows"]) = (id.into(), json!([window]));
    d
}

#[test]
fn opencode_in_a_terminal() {
    let source = json!({"type": "tool", "messageID": "msg_1", "id": "call_1"});
    let ask = json!({"id": "per_1", "sessionID": "ses_a", "action": "shell", "resources": ["git push"], "source": source});
    let push = called("shell", 9, json!({"command": "git push && rm x"}), json!({}));
    let mut home = opencode(&[(40, "/w/shop")], vec![opencode_says(json!({"active": true, "permissions": [ask]}), &[push])]);
    let a = home.agent();
    assert_eq!((a.tool.as_str(), a.full.as_str(), a.name.as_str(), a.project.as_str()), ("opencode", "ses_a", "Fix the cart", "Shop"));
    assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Needs, "Needs your permission", "git push && rm x"));
    assert_eq!((a.requests[0].id.as_str(), a.requests[0].complete, a.takes_orders()), ("ses_a/per_1", true, true)); // here too
    assert_eq!((a.pid, a.found, a.ends_with.as_deref()), (Some(40), true, Some(""))); // it goes on without its window
    let facts = home.facts();
    let window = &facts.wish.as_ref().unwrap().windows[0];
    assert!((window.folder.as_str(), window.several) == ("/w/shop", true) && window.since <= (clock::now() - 600.0) * 1000.0);
    drop(facts);

    let mut look = |more: Value| {
        home.facts().opencode = Some(vec![opencode_says(more, &[])]);
        home.collector.look_again.store(true, Ordering::Release); // not only once a second
        home.agent()
    };
    assert_eq!(look(json!({"active": true})).group, Group::Working);
    let form = json!({"id": "frm_1", "sessionID": "ses_a", "fields": [{"description": "Which color?"}]});
    let a = look(json!({"active": true, "forms": [form]}));
    assert_eq!((a.group, a.question.as_str(), a.requests.len()), (Group::Needs, "Which color?", 0)); // its window has the choices
    let child = json!({"info": {"id": "ses_b", "title": "helper"}, "active": true, "messages": []});
    let a = look(json!({"children": [child.clone()]}));
    assert_eq!(
        (a.group, a.doing.as_str(), a.subagents, a.subs_total),
        (Group::Working, "Its subagent is working", vec!["helper".to_owned()], 1)
    );
    let a = look(json!({"job": true}));
    assert_eq!((a.group, a.doing.as_str()), (Group::Working, "Its background job is running"));
    // Its last turn failed, but what the subagent reports starts it again.
    let failed = json!({"type": "idle", "time": {"created": ms(60)}, "outcome": "failed", "error": {"message": "No credit"}});
    let a = look(json!({"children": [child], "messages": [failed]}));
    assert_eq!((a.group, a.doing.as_str(), a.note.as_str()), (Group::Working, "Its subagent is working", "No credit"));
    assert_eq!(look(json!({"messages": [failed]})).doing, "Failed and stopped");
    let a = look(json!({"info": {"time": {"idle": ms(4), "viewed": ms(50)}}}));
    assert_eq!((a.group, a.new, a.doing.starts_with("Done, not viewed")), (Group::Idle, true, true));
    let a = look(json!({}));
    assert_eq!((a.group, a.new, a.doing.starts_with("Done, your turn")), (Group::Idle, false, true));

    // Once it does not answer any more nobody knows.
    home.facts().opencode = None;
    let (_, source) = home.collector.opencode.as_mut().unwrap();
    source.hurry();
    source.heard_ago(60.0);
    let s = home.look();
    assert_eq!((s.agents[0].doing.as_str(), s.mute), ("State unknown", vec!["OpenCode".to_owned()]));
}

#[test]
fn what_opencode_no_longer_says() {
    let ask = json!({"id": "per_1", "sessionID": "ses_a", "action": "read", "resources": [".env"]});
    let mut home = opencode(&[(40, "/w/shop")], vec![opencode_says(json!({"active": true, "permissions": [ask]}), &[])]);
    assert_eq!(home.agent().requests.len(), 1);
    // It has been silent for so long that nobody knows whether this is still asked.
    home.facts().opencode = None;
    let (_, source) = home.collector.opencode.as_mut().unwrap();
    source.hurry();
    source.heard_ago(60.0);
    let a = home.agent();
    assert_eq!((a.doing.as_str(), a.requests.len()), ("State unknown", 0));
    // Another server has begun, and what the one before has told is not true of it.
    home.folder.write("opencode/service.json", &[json!({"url": "http://127.0.0.1:2", "pid": 50, "password": "x"})]);
    assert_eq!(home.look().agents.len(), 0);
}

#[test]
fn sessions_of_opencode_that_end_alike() {
    let (one, two) = (another("ses_a_project", 40, json!({}), &[]), another("ses_b_project", 40, json!({}), &[]));
    let mut home = opencode(&[(40, "/w/shop")], vec![one, two, another("ses_c", 40, json!({}), &[])]);
    let s = home.look();
    let mut ids: Vec<&str> = s.agents.iter().map(|a| a.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["ses_a_project", "ses_b_project", "ses_c"]); // whoever is meant is found by that
}

#[test]
fn whose_load_the_server_of_opencode_is() {
    let mut home = opencode(&[(40, "/w/shop")], vec![]);
    home.facts().procs.push((61, Proc { ppid: 50, cpu: 50.0, ..proc("node /x/tool-server.js", 400.0) }));
    // A single one is alone with the server and its tools, until a command runs there for one that is not listed: then nobody can
    // tell what the server does for whom.
    for others in [false, true] {
        home.facts().opencode = Some(vec![opencode_says(json!({"active": true, "others": others}), &[])]);
        home.collector.look_again.store(true, Ordering::Release);
        let a = home.agent();
        assert_eq!((a.found, a.cpu > 0.0), (!others, !others));
    }
}

#[test]
fn a_question_in_a_window_that_does_not_tell_who_read_it() {
    let ends = json!({"info": {"time": {"idle": ms(4)}}});
    let says =
        json!({"id": "msg_9", "type": "assistant", "time": {"created": ms(5)}, "content": [{"type": "text", "text": "Shall I push it?"}]});
    let says = opencode_says(ends, &[says, json!({"type": "idle", "outcome": "succeeded"})]);
    let mut home = opencode(&[(40, "/w/shop")], vec![says.clone()]);
    // Seen at once: the terminal may not tell whether it is in front, like most of tmux. Or it lay there before it was seen.
    let mut at_once = says.clone();
    at_once["info"]["time"]["viewed"] = says["info"]["time"]["idle"].clone();
    let mut later = at_once.clone();
    later["lay"] = says["info"]["time"]["idle"].clone();
    for (args, said, is_new, is_watched) in [
        ("opencode", &says, true, true),
        ("opencode", &at_once, false, false),
        ("opencode", &later, false, true),
        ("opencode mini", &says, false, false), // it tells nothing at all
        ("opencode mini", &later, false, true),
    ] {
        home.facts().procs[0].1.args = args.into();
        home.facts().opencode = Some(vec![said.clone()]);
        home.collector.look_again.store(true, Ordering::Release);
        let a = home.agent();
        assert_eq!((a.asks.as_str(), a.new, a.is_watched()), ("Shall I push it?", is_new, is_watched), "{args}");
    }
}

#[test]
fn several_sessions_of_opencode() {
    let runs = |command: &str| called("shell", 9, json!({"command": command}), json!({}));
    let one = another("ses_a", 40, json!({"active": true}), &[runs("npm test -- --all")]);
    let two = another("ses_b", 40, json!({}), &[]);
    let three = another("ses_c", 41, json!({"active": true}), &[runs("sleep 9000")]);
    let mut home = opencode(&[(40, "/w/shop"), (41, "/w/blog")], vec![one, two, three]);
    let job = |parent: i32, args: &str, cpu: f64| Proc { ppid: parent, cpu, ..proc(args, 5.0) };
    home.facts().procs.extend([
        (60, proc("/x/opencode-pty daemon --name x", 400.0)),
        (61, job(60, "/bin/zsh +o nomatch -c npm test -- --all", 0.0)),
        (62, job(61, "node cart.test.js", 80.0)),
        (63, job(50, "sleep 9000", 0.0)),
        (64, job(50, "node /x/tool-server.js", 100.0)), // whoever uses it, it is there for all
    ]);
    let s = home.look();
    let of = |id: &str| s.agents.iter().find(|a| a.full == id).unwrap();
    let (a, b, c) = (of("ses_a"), of("ses_b"), of("ses_c"));
    // Two are in the tabs of one window, and it is known which one; the third has its own.
    assert_eq!((a.pid, a.process(), b.pid, b.process(), c.pid), (None, Some(40), None, Some(40), Some(41)));
    assert_eq!((a.jobs.len(), a.jobs[0].0.as_str(), b.jobs.len(), c.jobs.len()), (1, "node cart.test.js", 0, 0));
    assert!(a.cpu > 5.0 && b.cpu + c.cpu < 1.0 && [a, b, c].iter().all(|a| !a.found));
    assert!(s.others.iter().any(|o| o.name == "Other Node processes"));

    // On Linux a command carries the name of its session, also of a subagent's.
    home.collector.commands.clear();
    home.facts().variables = vec![(61, "OPENCODE_SESSION_ID", "ses_c".into())];
    let s = home.look();
    assert_eq!(s.agents.iter().filter(|a| !a.jobs.is_empty()).map(|a| a.full.as_str()).collect::<Vec<_>>(), ["ses_c"]);

    // An agent that one of its commands has started is one of its jobs.
    home.facts().procs.extend([(65, job(61, "claude -p pay", 1.0))]);
    home.facts().claude = Some(vec![json!({"pid": 65, "sessionId": CLAUDE, "cwd": "/w/shop", "status": "busy", "name": "Pay"})]);
    home.collector.sources.clear();
    assert_eq!(home.look().agents.len(), 3);
    // Nor is one that gives OpenCode its answers.
    home.facts().procs.push((65, job(50, "/opt/bin/claude --output-format stream-json", 1.0)));
    home.facts().variables.push((65, "CLAUDE_CODE_ENTRYPOINT", "opencode".into()));
    home.collector.sources.clear();
    home.collector.started.clear();
    assert_eq!(home.look().agents.len(), 3);
}

#[test]
fn which_window_of_opencode_it_is() {
    let near = |args: &str, windows: Value, set: &[(&'static str, &str)]| {
        let mut home = opencode(&[(40, "/w/shop"), (41, "/w/shop")], vec![opencode_says(json!({"windows": windows}), &[])]);
        home.facts().procs[0].1.args = args.into();
        home.facts().variables = set.iter().map(|(name, value)| (40, *name, value.to_string())).collect();
        let a = home.agent();
        let window = home.facts().wish.as_ref().unwrap().windows[0].clone();
        ((a.pid, a.process(), a.new), (window.several, window.herd, window.session))
    };
    assert_eq!(near("opencode", json!([40]), &[]), ((Some(40), Some(40), false), (true, false, None)));
    assert_eq!(near("opencode", json!([40, 41]), &[]).0, (None, None, false)); // one of the two
    assert_eq!([json!([]), json!([99])].map(|windows| near("opencode", windows, &[]).0.1), [None, None]); // none, or it was closed
    // This one shows a single session, and it is known which.
    let single = ((Some(40), Some(40), false), (false, false, Some("ses_a".into())));
    assert_eq!(near("opencode mini -s ses_a", json!([40]), &[]), single);
    let herd = |value: &str| near("opencode", json!([40]), &[("HERDR_ENV", value)]).1.1;
    assert_eq!((herd("1"), herd("0")), (true, false));

    // Its app shows any of them.
    let mut home = opencode(&[], vec![opencode_says(json!({"windows": [], "info": {"time": {"idle": ms(4)}}}), &[])]);
    home.facts().procs.push((44, proc("/Applications/OpenCode.app/Contents/MacOS/OpenCode", 900.0)));
    let a = home.agent();
    assert_eq!((a.app.as_str(), a.process(), a.new, a.ends_with.as_deref()), ("OpenCode", Some(44), true, Some("")));
    assert!(home.facts().wish.as_ref().unwrap().app);
}

#[test]
fn an_opencode_that_nobody_can_ask() {
    let mute = |args: &str, change: &dyn Fn(&mut Facts)| {
        let mut home = opencode(&[(40, "/w/shop")], vec![]);
        home.facts().procs[0].1.args = args.into();
        change(&mut home.facts());
        home.look().mute.len()
    };
    let no_server = |facts: &mut Facts| drop(facts.procs.pop());
    assert_eq!((mute("opencode", &|_| ()), mute("opencode", &no_server)), (0, 1)); // version 1 has none
    assert_eq!(mute("node /x/bin/opencode", &no_server), 0); // that only starts the real one
    assert_eq!(mute("opencode serve --hostname 127.0.0.1 --port 0", &no_server), 0); // Paseo asks its own
    assert_eq!(mute("opencode auth login", &no_server), 0);
    assert_eq!(mute("opencode --server http://10.0.0.7:4096", &|_| ()), 1);
    assert_eq!(mute("opencode", &|facts| facts.procs.push((43, Proc { ppid: 40, ..proc("/x/opencode serve --stdio --port 0", 5.0) }))), 1);
    // It has just been opened, and may start the server yet.
    let young = |facts: &mut Facts| {
        facts.procs.pop();
        facts.procs[0].1.age = 2.0;
    };
    assert_eq!(mute("opencode", &young), 0);
    // Another home, as for a test, has another server.
    let away = |facts: &mut Facts| {
        facts.procs.pop();
        facts.variables = vec![(40, "HOME", "/tmp/elsewhere".into())];
    };
    assert_eq!(mute("opencode", &away), 0);
}

#[test]
fn whether_opencode_asks_first() {
    let asks = |path: &str, text: &str| {
        let folder = Folder::new();
        fs::create_dir_all(folder.0.join(path).parent().unwrap()).unwrap();
        fs::write(folder.0.join(path), text).unwrap();
        opencode_asks(&folder.0.join("settings"), folder.0.join("w/shop/web").to_str().unwrap())
    };
    let rule = |effect: &str| format!(r#"{{"permissions": [{{"action": "shell", "resource": "*", "effect": "{effect}"}}]}} // mine"#);
    for path in ["settings/opencode.json", "w/shop/opencode.jsonc", "w/shop/.opencode/opencode.json", "w/shop/web/opencode.json"] {
        assert_eq!((asks(path, &rule("ask")), asks(path, &rule("allow"))), (true, false), "{path}");
    }
    let careful = "---\npermission:\n  bash: ask\n---\nBe careful";
    assert!(asks("settings/agents/careful.md", careful) && asks("w/shop/.opencode/agent/careful.md", careful));
    assert!(!asks("w/shop/agents/careful.md", careful)); // something else that is called so
    assert!(!asks("settings/agents/kind.md", "---\nmode: primary\n---\nNever ask, act") && !asks("w/blog/opencode.json", &rule("ask")));
}

#[test]
fn what_paseo_runs_with_opencode() {
    let push = called("shell", 9, json!({"command": "git push"}), json!({}));
    let mut home = opencode(&[], vec![opencode_says(json!({}), &[push])]);
    home.paseo("p1", "opencode", json!({"lastStatus": "running", "provider": "opencode", "persistence": {"nativeHandle": "ses_a"}}));
    let s = home.look();
    assert_eq!((ids(&s.agents), s.agents[0].alone), (vec!["p1"], false)); // it is there once
    assert_eq!((s.agents[0].task.as_str(), s.agents[0].steps.len()), ("Fix the cart", 1)); // with what the shared server knows
    assert_eq!(home.facts().wish.as_ref().unwrap().named, ["ses_a"]);
}

fn exec(ago: i64) -> Value {
    json!({"timestamp": at(ago), "type": "response_item", "payload": {"type": "function_call", "name": "exec_command", "call_id": "c", "arguments": "{\"cmd\":\"git push\"}"}})
}

#[test]
fn codex_in_a_terminal() {
    // Its server knows.
    let mut served = codex("codex", false, &[exec(9)]);
    let a = served.agent();
    assert_eq!((a.tool.as_str(), a.group, a.question.as_str(), a.pid), ("codex", Group::Needs, "git push", Some(30)));
    assert!(!a.found); // what the server does for it is not known
    served.facts().procs.push((31, proc("/x/codex app-server --listen unix://", 700.0)));
    served.facts().files = vec![(31, format!("/x/thread-writer-locks/{CODEX}.lock"))];
    served.collector.sources.clear();
    let a = served.agent();
    assert_eq!((a.pid, a.found), (Some(30), true));
    served.facts().procs.push((32, proc("codex", 500.0))); // two windows in one folder: which one is it?
    served.collector.sources.clear();
    assert_eq!(served.agent().pid, None);

    // A chat in Tern has a server to itself, which nobody else can ask. The server for all may be started from Tern too.
    let in_tern = |args: &str| {
        let mut chat = codex(args, true, &[exec(9)]);
        chat.facts().variables = vec![(30, "TERN_PANE", "7".into())];
        chat.look().agents.len()
    };
    assert_eq!((in_tern("/x/bin/codex app-server"), in_tern("/x/bin/codex app-server --listen unix://")), (1, 0));
    assert_eq!(codex("/x/bin/codex mcp-server", true, &[exec(9)]).look().agents.len(), 0); // another agent's tool

    // Without a server only the log tells, and a call that started nothing may wait for the user.
    let mut own = codex("codex --no-daemon", true, &[exec(9)]);
    let a = own.agent();
    assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Waiting, "May be waiting for your answer", "git push"));
    own.facts().procs.push((33, Proc { ppid: 30, ..proc("/bin/zsh -c git push", 8.0) }));
    assert_eq!(own.agent().group, Group::Working);
    assert_eq!(codex("codex --no-daemon", true, &[exec(1)]).agent().group, Group::Working); // it may just begin

    // One that was opened again goes on with nothing, whatever its log was in the middle of.
    let mut again = codex("codex resume --last --no-daemon", true, &[exec(9)]);
    again.facts().procs[0].1.age = 4.0;
    let a = again.agent();
    assert_eq!((a.group, a.doing.as_str()), (Group::Needs, "Failed and stopped"));
    assert_eq!(a.note, "Its program ended in the middle of the work");

    // Codex starts the host of its tools with the first call, so that says nothing. A call that has to ask is certain.
    let host = Proc { ppid: 30, ..proc("/x/bin/codex-code-mode-host --listen grpc+stdio://", 8.0) };
    let mut hosted = codex("codex --no-daemon", true, &[exec(9)]);
    hosted.facts().procs.push((33, host.clone()));
    assert_eq!(hosted.agent().doing, "May be waiting for your answer");
    let asks = |reviewer: &str| {
        let input = r#"text(await tools.exec_command({cmd:"git push",sandbox_permissions:"require_escalated"}))"#;
        let turn = json!({"timestamp": at(20), "type": "turn_context", "payload": {"approvals_reviewer": reviewer}});
        let call = json!({"timestamp": at(9), "type": "response_item", "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c", "input": input}});
        let home = codex("codex --no-daemon", true, &[turn, call]);
        home.facts().procs.push((33, host.clone()));
        home
    };
    let mut sure = asks("user");
    let a = sure.agent();
    assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Needs, "Needs your permission", "git push"));
    sure.facts().procs.push((34, Proc { ppid: 30, ..proc("/bin/zsh -c git push", 8.0) }));
    assert_eq!(sure.agent().group, Group::Working); // it was allowed
    sure.facts().procs.pop();
    assert_eq!(sure.agent().doing, "May be waiting for your answer"); // it ended, and the script goes on
    // A model decides, or nobody knows who does.
    assert_eq!(asks("auto_review").agent().group, Group::Waiting);
    assert_eq!(asks("").agent().group, Group::Waiting);
    // What an earlier call still runs says nothing about this one.
    let mut both = asks("user");
    both.facts().procs.push((34, Proc { ppid: 30, ..proc("/bin/zsh -c pnpm dev", 300.0) }));
    assert_eq!(both.agent().group, Group::Needs);
}

#[test]
fn codex_in_an_app() {
    const APP: &str = "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex -c a=b app-server --analytics-default-enabled";
    let turn = json!({"timestamp": at(20), "type": "turn_context", "payload": {"approvals_reviewer": "user"}});
    let call = |cmd: &str| {
        let input = format!(r#"text(await tools.exec_command({{cmd:"{cmd}",sandbox_permissions:"require_escalated"}}))"#);
        json!({"timestamp": at(9), "type": "response_item", "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c", "input": input}})
    };
    const CHILD: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883832";
    const THIRD: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883833";
    let mut home = codex(APP, true, &[turn.clone(), call("git push origin")]);
    let a = home.agent();
    assert_eq!((a.group, a.question.as_str(), a.app.as_str(), a.process()), (Group::Needs, "git push origin", "ChatGPT", Some(30)));
    assert!(a.untitled && a.found && a.pid.is_none());
    // Where nothing needs a permission, a call without a process is just work.
    let free = json!({"timestamp": at(20), "type": "turn_context", "payload": {"approvals_reviewer": "user", "approval_policy": "never"}});
    assert_eq!(codex(APP, true, &[free, call("git push origin")]).agent().group, Group::Working);
    // The name it has in the app, the latest of them.
    let named = |id: &str, name: &str| json!({"id": id, "thread_name": name});
    home.folder.write("codex/session_index.jsonl", &[named(CODEX, "Old"), named(THIRD, "Other"), named(CODEX, "Cart, faster")]);
    let a = home.agent();
    assert_eq!((a.name.as_str(), a.untitled), ("Cart, faster", false));

    // Another chat of the same app, at work in another folder, and a subagent, which is no chat.
    let log = |id: &str, cwd: &str, source: Value, command: &str| {
        let path = format!("codex/sessions/2026/12/27/rollout-2026-12-27T11-33-09-{id}.jsonl");
        let first = json!({"timestamp": at(60), "type": "session_meta", "payload": {"id": id, "cwd": cwd, "source": source}});
        let asked = json!({"timestamp": at(60), "type": "response_item", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Draw the map"}]}});
        (30, home.folder.write(&path, &[first, asked, turn.clone(), call(command)]).to_str().unwrap().to_owned())
    };
    let more =
        [log(OTHER, "/w/atlas", json!("vscode"), "pnpm run tiles"), log(CHILD, "/w/atlas", json!({"subagent": "review"}), "pnpm run lint")];
    let same = log(THIRD, "/w/shop", json!("vscode"), "pnpm run tiles");
    home.facts().files.extend(more);
    let mut groups = |procs: &[(i32, &str, &'static str)]| {
        let mut facts = home.facts();
        facts.procs.truncate(1);
        facts.procs.extend(procs.iter().map(|(pid, args, _)| (*pid, Proc { ppid: 30, ..proc(args, 8.0) })));
        facts.folders = procs.iter().map(|(pid, _, folder)| (*pid, *folder)).collect();
        drop(facts);
        home.collector.allowed.clear();
        let mut agents = home.look().agents;
        agents.sort_by(|a, b| a.project.cmp(&b.project));
        assert!(agents.iter().all(|a| !a.found && a.app == "ChatGPT"));
        agents.iter().map(|a| (a.project.clone(), a.group)).collect::<Vec<_>>()
    };
    let both = |atlas, shop| vec![("Atlas".to_owned(), atlas), ("Shop".to_owned(), shop)];
    assert_eq!(groups(&[]), both(Group::Needs, Group::Needs));
    // Whose command runs: its folder tells.
    assert_eq!(groups(&[(31, "/bin/zsh -lc 'pnpm run tiles'", "/w/atlas/web")]), both(Group::Needs, Group::Needs)); // and its subagent still asks
    // Something runs there, for the chat or for its subagent.
    assert_eq!(groups(&[(31, "node tiles.js", "/w/atlas/web")]), both(Group::Waiting, Group::Needs));

    // Two in one folder: only the words of the command tell, and without them nobody is sure.
    home.facts().files.truncate(1);
    home.facts().files.push(same);
    let mut doing = |args: &str| {
        let mut facts = home.facts();
        facts.procs.truncate(1);
        facts.procs.push((31, Proc { ppid: 30, ..proc(args, 8.0) }));
        facts.folders.clear();
        drop(facts);
        home.collector.allowed.clear();
        let agents = home.look().agents;
        ["Cart, faster", "Other"].map(|name| agents.iter().find(|a| a.name == name).unwrap().group)
    };
    assert_eq!(doing("/bin/zsh -lc 'pnpm run tiles'"), [Group::Needs, Group::Working]);
    assert_eq!(doing("node tiles.js"), [Group::Waiting, Group::Waiting]);
}

#[test]
fn the_same_command_in_two_chats_of_an_app() {
    let turn = json!({"timestamp": at(20), "type": "turn_context", "payload": {"approvals_reviewer": "user"}});
    let input = r#"text(await tools.exec_command({cmd:"pnpm run build",sandbox_permissions:"require_escalated"}))"#;
    let call = json!({"timestamp": at(9), "type": "response_item", "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c", "input": input}});
    let mut home = codex("/x/bin/codex app-server", true, &[turn.clone(), call.clone()]);
    // The server itself is no sign that a command runs, however young it is.
    home.facts().procs[0].1.age = 9.0;
    assert_eq!(home.agent().group, Group::Needs);
    let mut groups = |second: &'static str, runs_in: &'static str| {
        let first = json!({"timestamp": at(60), "type": "session_meta", "payload": {"id": OTHER, "cwd": second, "source": "vscode"}});
        let words = json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "<task>Draw</task>"}]});
        let asked = json!({"timestamp": at(60), "type": "response_item", "payload": words});
        let log =
            home.folder.write(&format!("codex/sessions/2026/12/27/rollout-x-{OTHER}.jsonl"), &[first, asked, turn.clone(), call.clone()]);
        let mut facts = home.facts();
        facts.procs.truncate(1);
        facts.files.truncate(1);
        facts.files.push((30, log.to_str().unwrap().into()));
        facts.procs.push((31, Proc { ppid: 30, ..proc("/bin/zsh -lc 'pnpm run build'", 8.0) }));
        facts.procs.push((32, Proc { ppid: 31, ..proc("node build.js", 7.0) }));
        facts.folders = vec![(31, runs_in), (32, runs_in)];
        drop(facts);
        home.collector.allowed.clear();
        let agents = home.look().agents;
        ["Fix the cart", "<task>Draw</task>"].map(|name| agents.iter().find(|a| a.task == name).unwrap().group)
    };
    assert_eq!(groups("/w/atlas", "/w/atlas"), [Group::Needs, Group::Working]);
    assert_eq!(groups("/w/atlas", "/w/shop"), [Group::Working, Group::Needs]);
    assert_eq!(groups("/w/shop", "/w/shop"), [Group::Waiting, Group::Waiting]); // one of them runs, and nobody knows which
}

#[test]
fn what_a_subagent_of_codex_asks() {
    const CHILD: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883832";
    let turn = json!({"timestamp": at(20), "type": "turn_context", "payload": {"approvals_reviewer": "user"}});
    let input = r#"text(await tools.exec_command({cmd:"pnpm run tiles",sandbox_permissions:"require_escalated"}))"#;
    let call = json!({"timestamp": at(9), "type": "response_item", "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c", "input": input}});
    let over = json!({"timestamp": at(8), "type": "event_msg", "payload": {"type": "task_complete"}});
    for args in ["codex --no-daemon", "/x/bin/codex app-server"] {
        // The first one has told that it is done, while the one it started still works.
        let mut home = codex(args, true, std::slice::from_ref(&over));
        assert_eq!(home.agent().group, Group::Idle, "{args}");
        let about = json!({"id": CHILD, "cwd": "/w/shop", "parent_thread_id": CODEX, "source": {"subagent": {}}});
        let first = json!({"timestamp": at(60), "type": "session_meta", "payload": about});
        let path = format!("codex/sessions/2026/12/27/rollout-2026-12-27T11-40-09-{CHILD}.jsonl");
        let child = home.folder.write(&path, &[first.clone(), turn.clone(), call.clone()]);
        home.facts().files.push((30, child.to_str().unwrap().into()));
        let a = home.agent();
        assert_eq!((a.group, a.doing.as_str(), a.question.as_str()), (Group::Needs, "Needs your permission", ""), "{args}");
        home.facts().procs.push((31, Proc { ppid: 30, ..proc("/bin/zsh -lc 'pnpm run tiles'", 8.0) }));
        let a = home.agent();
        assert_eq!((a.group, a.doing.as_str()), (Group::Working, "Its subagent is working"), "{args}");
        let ask = json!({"timestamp": at(4), "type": "response_item", "payload": {"type": "function_call", "name": "request_user_input", "call_id": "q", "arguments": "{}"}});
        home.folder.write(&path, &[first.clone(), turn.clone(), ask]);
        assert_eq!(home.agent().doing, "Asking you a question", "{args}");
        home.folder.write(&path, &[first, turn.clone(), call.clone(), over.clone()]);
        assert_eq!(home.agent().group, Group::Idle, "{args}");
    }
    // Where a server tells, it tells about the subagent too.
    let mut home = codex("codex", false, &[over]);
    let mut child = home.facts().codex[0].clone();
    home.facts().codex[0]["status"] = json!({"type": "idle"});
    (child["id"], child["parentThreadId"], child["path"]) = (json!(CHILD), json!(CODEX), json!(null));
    for (status, group) in [
        (json!({"type": "active", "activeFlags": ["waitingOnApproval"]}), Group::Needs),
        (json!({"type": "active", "activeFlags": []}), Group::Waiting),
        (json!({"type": "idle"}), Group::Idle),
    ] {
        child["status"] = status;
        home.facts().codex.truncate(1);
        home.facts().codex.push(child.clone());
        home.collector.sources.clear();
        let agents = home.look().agents;
        assert_eq!(agents.iter().map(|a| (a.group, a.question.as_str())).collect::<Vec<_>>(), [(group, "")]);
    }
}

#[test]
fn what_codex_asks_besides_commands() {
    let turn = |policy: &str| json!({"timestamp": at(40), "type": "turn_context", "payload": {"approvals_reviewer": "user", "approval_policy": policy}});
    let called = |ago, id: &str, more: Value| {
        let mut call = json!({"type": "function_call", "call_id": id, "arguments": "{}"});
        call.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"timestamp": at(ago), "type": "response_item", "payload": call})
    };
    let tool = |ago| called(ago, "m", json!({"name": "make_thing", "namespace": "mcp__shop"}));
    let see = |log: &[Value]| {
        let a = codex("codex --no-daemon", true, log).agent();
        (a.group, a.doing)
    };
    let maybe = (Group::Waiting, "May be waiting for your answer".to_owned());
    assert_eq!(see(&[turn("on-request"), tool(20)]), maybe);
    assert_eq!(see(&[turn("on-request"), tool(6)]).0, Group::Working); // most take a moment
    assert_eq!(see(&[turn("never"), tool(20)]).0, Group::Working);
    let sure = (Group::Needs, "Needs your permission".to_owned());
    assert_eq!(see(&[turn("on-request"), called(9, "p", json!({"name": "request_permissions"}))]), sure);

    // One command runs, and another one waits.
    let run = |id: &str, command: &str, asks: bool| {
        let more = if asks { json!({"cmd": command, "sandbox_permissions": "require_escalated"}) } else { json!({"cmd": command}) };
        called(9, id, json!({"name": "exec_command", "arguments": more.to_string()}))
    };
    let mut home = codex("codex --no-daemon", true, &[turn("on-request"), run("a", "git push", true), run("b", "pnpm run tiles", false)]);
    home.facts().procs.push((33, Proc { ppid: 30, ..proc("/bin/zsh -lc 'pnpm run tiles'", 8.0) }));
    assert_eq!(home.agent().group, Group::Needs);
    home.facts().procs.push((34, Proc { ppid: 30, ..proc("/bin/zsh -lc 'git push'", 3.0) }));
    assert_eq!(home.agent().group, Group::Working);
}

#[test]
fn a_turn_that_ended_without_an_answer() {
    let failed = json!({"timestamp": at(9), "type": "event_msg", "payload": {"type": "task_complete", "error": {"message": "You have hit your usage limit."}}});
    let a = codex("codex --no-daemon", true, &[failed]).agent();
    assert_eq!((a.group, a.doing.as_str(), a.note.as_str()), (Group::Needs, "Failed and stopped", "You have hit your usage limit."));
    let words = json!([{"type": "text", "text": "Credit balance is too low"}]);
    let failed = claude("assistant", 9, words, json!({"stop_reason": "stop_sequence"}));
    let mut wrong = failed.clone();
    wrong["isApiErrorMessage"] = json!(true);
    for (log, group) in [
        (vec![failed], Group::Idle),
        (vec![wrong.clone()], Group::Needs),
        (vec![wrong, claude("user", 8, json!("Again"), json!({}))], Group::Idle),
    ] {
        let log = [&[claude("user", 60, json!("Pay"), json!({}))][..], &log].concat();
        assert_eq!(only_claude(json!({"status": "idle"}), &log).agent().group, group);
    }
    // A menu that the user opened is no question, unless a turn is going on.
    let done = claude("assistant", 9, json!([{"type": "text", "text": "Done"}]), json!({"stop_reason": "end_turn"}));
    let call = claude("assistant", 9, json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "ls"}}]), json!({}));
    for (last, group) in [(done, Group::Idle), (call, Group::Needs)] {
        let log = [claude("user", 60, json!("Pay"), json!({})), last];
        assert_eq!(only_claude(json!({"status": "waiting", "waitingFor": "dialog open"}), &log).agent().group, group);
    }
}

#[test]
fn the_app_around_a_server() {
    for (args, found) in [
        ("/Applications/Some Chat.app/Contents/Resources/codex app-server", Some(Kind::Codex)),
        ("/Applications/ChatGPT.app/Contents/MacOS/codex app-server", Some(Kind::Codex)),
        ("/Users/me/Library/Application Support/Claude/claude-code/2.1/claude.app/Contents/MacOS/claude", Some(Kind::Claude)),
        ("/Applications/Claude.app/Contents/Helpers/disclaimer /Users/me/Library/Application Support/claude.app/x/claude", None),
        ("/bin/zsh -c /Applications/ChatGPT.app/Contents/MacOS/codex", None),
        ("/Users/me/Library/Application Support/Zed/external_agents/registry/codex-acp/vendor/codex/codex app-server", Some(Kind::Codex)),
        (
            "/Users/me/Library/Application Support/Zed/node/bin/node /Users/me/Library/Application Support/Zed/x/bin/codex.js app-server",
            Some(Kind::Codex),
        ),
        ("/Applications/Some Chat.app/Contents/MacOS/Some Chat /w/codex", None),
    ] {
        assert_eq!(program(args), found, "{args}");
    }
    let name = |all: &[(i32, i32, &str)]| {
        let procs: Procs = all.iter().map(|(pid, ppid, args)| (*pid, Proc { ppid: *ppid, ..proc(args, 1.0) })).collect();
        app_around(all[0].0, &procs)
    };
    let code = "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin) --type=utility";
    assert_eq!(name(&[(5, 4, "/Users/me/.vscode/extensions/openai/bin/codex app-server"), (4, 1, code)]), "Visual Studio Code");
    assert_eq!(name(&[(5, 4, "/x/codex app-server"), (4, 3, "/usr/share/zed/zed --foo /a/b.app/c"), (3, 1, "/sbin/init")]), "zed");
    crate::lang::set(crate::lang::Lang::En);
    assert_eq!(name(&[(5, 1, "/x/codex app-server")]), "another program");
    assert_eq!(name(&[(5, 4, "/x/codex app-server"), (4, 1, "/x/$(odd)")]), "another program");
}

#[test]
fn two_sessions_of_codex_in_one_folder_are_both_listed() {
    let mut home = codex("codex", false, &[exec(9)]);
    let mut other = home.facts().codex[0].clone();
    (other["id"], other["status"]) = (json!(OTHER), json!({"type": "active", "activeFlags": []}));
    home.facts().codex.push(other);
    let agents = home.look().agents;
    assert_eq!(agents.iter().map(|a| (a.group, a.pid)).collect::<Vec<_>>().len(), 2);
    assert!(agents.iter().any(|a| a.group == Group::Needs) && agents.iter().all(|a| a.pid.is_none() && !a.found));
}

#[test]
fn claude_waits_without_a_process() {
    let mut home = only_claude(json!({"pid": null, "state": "blocked", "kind": "background"}), &[]);
    home.facts().procs.clear();
    home.collector.snapshot().unwrap();
    assert!(home.look().agents.is_empty()); // it keeps no notes about background sessions, so it is not asked
    home.folder.write(".claude/jobs/one.json", &[json!({})]);
    let a = home.agent();
    assert_eq!((a.group, a.doing.as_str(), a.pid, a.found), (Group::Needs, "Waiting for you", None, false));
}

#[test]
fn servers_are_told_from_sessions() {
    for (args, server) in [
        ("/x/bin/codex app-server --listen unix://", true),
        ("codex -c a=b --enable x mcp-server", true),
        ("node /usr/lib/node_modules/bin/codex.js app-server", true),
        ("codex exec review the app-server changes", false),
        ("codex", false),
        ("codex --config 'developer_instructions=\"Be concise, please\"' app-server --listen stdio://", true),
        ("codex remote-control --json", true),
    ] {
        assert_eq!(is_server(args), server, "{args}");
    }
    for (args, asked_for_itself) in [
        ("codex app-server", true),
        ("codex app-server --listen=stdio://", true),
        ("codex app-server --listen unix:///tmp/work.sock", true),
        ("codex app-server --listen ws://127.0.0.1:4500 --strict-config", true),
        ("codex app-server --listen unix:// --log-dir /x", false),
        ("codex app-server --listen=unix://", false),
        ("codex mcp-server", false),
    ] {
        assert_eq!(serves_an_app(args), asked_for_itself, "{args}");
    }
}

#[test]
fn what_is_missing_or_borrowed_is_told() {
    // Paseo runs, but nobody can ask it.
    let mut home = codex("codex --no-daemon", true, &[]);
    home.folder.write(".paseo/paseo.pid", &[json!({"pid": 99})]);
    assert_eq!(home.look().mute, Vec::<String>::new()); // it has ended
    home.facts().procs.push((99, proc("/x/Paseo", 900.0)));
    let look = home.look();
    assert_eq!((look.mute, look.off), (vec!["Paseo".to_owned()], Off::No));
    // Codex gives no title, so the name is the user's.
    assert!(look.agents[0].untitled && look.agents[0].name == "Fix the cart");
}

#[test]
fn a_settings_file_that_never_ends_is_none() {
    let mut said = claude("user", 5, json!("Go on"), json!({}));
    let mut home = only_claude(json!({"status": "busy"}), &[]);
    let shop = home.folder.0.join("shop");
    home.facts().claude.as_mut().unwrap()[0]["cwd"] = json!(shop.to_str().unwrap());
    fs::create_dir_all(shop.join(".claude")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", shop.join(".claude/settings.json")).unwrap();
    let pipe = std::ffi::CString::new(shop.join(".claude/settings.local.json").to_str().unwrap()).unwrap();
    // SAFETY: a path that ends in a zero, as it is asked for.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    (said["permissionMode"], said["cwd"]) = (json!("auto"), json!(shop.to_str().unwrap()));
    home.folder.append(&format!(".claude/projects/-w-shop/{CLAUDE}.jsonl"), &crate::logs::tests::line(&said));
    assert_eq!(home.agent().may_ask, Some(false));
}

#[test]
fn whether_it_may_stop_for_a_permission() {
    let claude_in = |mode: &str| {
        let mut said = claude("user", 5, json!("Go on"), json!({}));
        said["permissionMode"] = json!(mode);
        only_claude(json!({"status": "busy"}), &[said]).agent().may_ask
    };
    let modes =
        [("default", true), ("acceptEdits", true), ("plan", true), ("auto", false), ("bypassPermissions", false), ("dontAsk", false)];
    for (mode, asks) in modes {
        assert_eq!(claude_in(mode), Some(asks), "{mode}");
    }
    assert_eq!((claude_in("dreaming"), only_claude(json!({"status": "busy"}), &[]).agent().may_ask), (None, None));
    // A rule for some tools asks in every mode.
    let with_rule = |rule: Value| {
        let mut said = claude("user", 5, json!("Go on"), json!({}));
        said["permissionMode"] = json!("auto");
        let mut home = only_claude(json!({"status": "busy"}), &[said]);
        home.folder.write("claude/settings.json", &[json!({"permissions": {"ask": rule}})]);
        home.agent().may_ask
    };
    assert_eq!((with_rule(json!(["Bash(git push *)"])), with_rule(json!([]))), (Some(true), Some(false)));

    let codex_with = |policy: &str, reviewer: &str| {
        let turn =
            json!({"timestamp": at(20), "type": "turn_context", "payload": {"approval_policy": policy, "approvals_reviewer": reviewer}});
        codex("codex", false, &[turn]).agent().may_ask
    };
    assert_eq!(codex_with("on-request", "user"), Some(true));
    assert_eq!((codex_with("on-request", "auto_review"), codex_with("never", "user")), (Some(false), Some(false)));
    assert_eq!((codex_with("on-request", ""), codex_with("on-request", "somebody")), (Some(true), None));
    assert_eq!(codex("codex", false, &[]).agent().may_ask, None);

    // omp asks for nothing by itself, unless it is told to.
    let omp = |args: &str, own: Option<&str>, project: Option<&str>, log: &[Value]| {
        let mut home = home(&[&[task()], log].concat());
        let shop = home.folder.0.join("shop");
        fs::create_dir_all(shop.join(".omp")).unwrap();
        let moved = json!({"type": "session", "cwd": shop.to_str().unwrap()});
        home.folder.write(&session_file(), &[&[moved, task()], log].concat());
        for (folder, text) in [(home.folder.0.join(".omp/agent"), own), (shop.join(".omp"), project)] {
            text.into_iter().for_each(|text| fs::write(folder.join("config.yml"), text).unwrap());
        }
        home.facts().procs = vec![(10, proc(args, 600.0))];
        home.agent().may_ask
    };
    let mode = |mode: &str| format!("theme:\n  dark: x\ntools:\n  approvalMode: {mode}\n");
    let (write, yolo) = (mode("write"), mode("yolo"));
    let said = [event("tool_approval_requested", 9, json!({"toolCallId": "a", "toolName": "bash"}))];
    for (args, own, project, log, asks) in [
        ("omp", None, None, &[][..], None),
        ("omp", Some("theme: x"), None, &[], Some(false)),
        ("omp", Some(&*write), None, &[], Some(true)),
        ("omp", Some(&*yolo), Some(&*write), &[], Some(true)),
        ("omp", Some(&*write), Some(&*yolo), &[], Some(false)),
        ("omp --approval-mode yolo", Some(&*write), None, &[], Some(false)),
        ("omp --approval-mode write --auto-approve", None, None, &[], Some(false)),
        ("omp --yolo", Some(&*write), None, &[], Some(false)),
        ("omp --approval-mode=always-ask", Some(&*yolo), None, &[], Some(true)),
        ("omp --config other.yml", Some(&*yolo), None, &[], None),
        ("omp", Some("theme: x"), None, &said, Some(true)),
        // Rules that hold in every mode.
        ("omp --yolo", Some("tools:\n  approval:\n    bash: prompt\n"), None, &[], Some(true)),
        ("omp --yolo", Some("tools:\n  restrictedFolders:\n    - ~/secrets\n"), None, &[], Some(true)),
        ("omp --yolo", Some("tools:\n  # bash: prompt\n  restrictedFolders: []\n"), None, &[], Some(false)),
        ("omp", Some("tools: {approvalMode: write}"), None, &[], Some(true)),
        ("omp", Some("tools: {approvalMode: yolo, approval: {bash: prompt}}"), None, &[], Some(true)),
        ("omp acp", Some("theme: x"), None, &[], Some(true)),
        ("omp --yolo", Some("toolInterceptor:\n  rules:\n    - whenPolicy: prompt\n"), None, &[], Some(false)),
    ] {
        assert_eq!(omp(args, own, project, log), asks, "{args} {own:?} {project:?}");
    }

    let paseo = |provider: &str, mode: Value| {
        let mut home = home(&[]);
        home.facts().procs.clear();
        home.paseo("p1", provider, json!({"provider": provider, "lastModeId": mode}));
        fs::write(home.folder.0.join(".omp/agent/config.yml"), "theme: x").unwrap();
        home.agent().may_ask
    };
    let modes = [
        ("claude", "plan", true),
        ("claude", "auto", false),
        ("codex", "auto", true),
        ("codex", "full-access", false),
        ("omp", "ask", true),
        ("omp", "full", false),
    ];
    for (provider, mode, asks) in modes {
        assert_eq!(paseo(provider, json!(mode)), Some(asks), "{provider} {mode}");
    }
    assert_eq!((paseo("claude", Value::Null), paseo("opencode", json!("build"))), (None, None)); // nobody knows
    // The project may have rules of its own. Paseo writes `~` for the home folder.
    let with_rules = |provider: &str, meta: Value, file: &str, text: &str| {
        let mut home = home(&[]);
        home.facts().procs.clear();
        home.paseo("p1", provider, meta);
        home.facts().listing =
            Some(Ok(json!([{"id": "p1", "status": "running", "name": "Pay", "cwd": "~/work/shop", "provider": provider}])));
        fs::write(home.folder.0.join(".omp/agent/config.yml"), "theme: x").unwrap();
        let file = home.folder.0.join("work/shop").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
        let a = home.agent();
        (a.may_ask, a.project)
    };
    let rule = json!({"permissions": {"ask": ["Bash(git push *)"]}}).to_string();
    let shop = |asks: bool| (Some(asks), "Shop".to_owned());
    assert_eq!(with_rules("claude", json!({"lastModeId": "auto"}), ".claude/settings.json", &rule), shop(true));
    assert_eq!(with_rules("claude", json!({"lastModeId": "auto"}), ".claude/settings.json", "{}"), shop(false));
}

#[test]
fn who_keeps_the_computer_awake() {
    let mut home = home(&[task(), said(9, "toolUse", "")]);
    let nap = Rest { nap: crate::model::Nap::After(10), ..Rest::default() };
    let mut see = |procs: &[(i32, i32, &str)], wakers: &[(i32, &str)]| {
        let mut facts = home.facts();
        facts.procs = procs.iter().map(|(pid, ppid, args)| (*pid, Proc { ppid: *ppid, ..proc(args, 600.0) })).collect();
        facts.rest = (nap.clone(), wakers.iter().map(|(pid, name)| (*pid, name.to_string())).collect());
        drop(facts);
        home.collector.rest_at = None;
        let look = home.look();
        assert_eq!((look.agents.len(), look.rest.nap), (1, nap.nap));
        (look.agents[0].awake, look.agents[0].over_ssh, look.rest.held)
    };
    let none = || Vec::<String>::new();
    let omp = (10, 1, "omp");
    assert_eq!(see(&[omp], &[]), (Awake::No, false, none()));
    assert_eq!(see(&[omp], &[(10, "19.8.16")]), (Awake::Yes, false, none()));
    // One that ends by itself leaves a gap before the next one.
    for (args, awake) in [
        ("caffeinate -i", Awake::Yes),
        ("caffeinate -i -t 300", Awake::Barely),
        ("caffeinate -iw10", Awake::Yes),
        ("caffeinate -i omp", Awake::Yes),
        ("systemd-inhibit --what=idle --mode=block sleep 2147483647", Awake::Yes),
    ] {
        assert_eq!(see(&[omp, (11, 10, args)], &[(11, "caffeinate")]), (awake, false, none()), "{args}");
    }
    assert_eq!(see(&[omp, (11, 1, "caffeinate -i -w 10")], &[(11, "caffeinate")]).0, Awake::Yes);
    // What a command of the agent does ends with that command.
    let build = [omp, (11, 10, "/bin/zsh -c build"), (12, 11, "caffeinate -i ./build.sh")];
    assert_eq!(see(&build, &[(12, "caffeinate")]), (Awake::No, false, vec!["caffeinate".to_owned()]));
    // `caffeinate omp` holds it for as long as omp runs; a terminal that does so for itself may stop any time.
    let above = |args| [(9, 1, args), (10, 9, "omp")];
    // Another program that it has started keeps it awake for reasons of its own.
    assert_eq!(see(&[omp, (11, 10, "/x/chrome")], &[(11, "Chrome")]), (Awake::No, false, vec!["Chrome".to_owned()]));
    assert_eq!(see(&above("/usr/bin/caffeinate -i omp"), &[(9, "caffeinate")]).0, Awake::Yes);
    let held = if sys::MAC { vec!["TV", "Terminal", "sound"] } else { vec!["TV", "Terminal", "powerd", "sound"] };
    let of_others = (Awake::No, false, held.into_iter().map(str::to_owned).collect());
    let wakers = [(9, "Terminal"), (12, "TV"), (12, "TV"), (13, "powerd"), (14, "coreaudiod"), (99, "gone")];
    let procs = [
        (9, 1, "/Applications/Terminal.app/Contents/MacOS/Terminal"),
        (10, 9, "omp"),
        (12, 1, "/System/Applications/TV.app/Contents/MacOS/TV"),
        (13, 1, "/System/Library/CoreServices/powerd.bundle/powerd"),
        (14, 1, "/usr/sbin/coreaudiod"),
    ];
    assert_eq!(see(&procs, &wakers), of_others);
    // What was started over SSH ends with the connection, unless something like tmux is between them.
    let ssh = |parent| [(7, 1, "sshd-session: me@ttys001"), (8, 7, "-zsh"), (9, parent, "tmux new"), (10, 9, "omp")];
    assert_eq!((see(&ssh(8), &[]).1, see(&ssh(1), &[]).1), (true, false));
    for server in ["/usr/libexec/sshd-session: me@ttys001", "/usr/sbin/dropbear -F", "/usr/sbin/tailscaled be-child ssh --login"] {
        assert!(see(&[(8, 1, server), (10, 8, "omp")], &[]).1, "{server}");
    }
    // One that the user started for that very reason goes on until the user ends it.
    let mut caffeinate = |args| {
        home.collector.rest_at = None;
        home.facts().procs = vec![(10, proc("omp", 600.0)), (12, proc(args, 9.0))];
        home.facts().rest = (nap.clone(), vec![(12, "caffeinate".to_owned())]);
        home.look().rest.nap
    };
    for (args, kept) in [
        ("caffeinate", true),
        ("/usr/bin/caffeinate -i", true),
        ("caffeinate -dims", true),
        ("caffeinate -i -t 3600", false),
        ("caffeinate -i -w 10", false),
        ("caffeinate -i make", false),
    ] {
        assert_eq!(caffeinate(args), if kept { Nap::Kept } else { Nap::After(10) }, "{args}");
    }
    // Over SSH it ends with the connection.
    home.collector.rest_at = None;
    let ssh = Proc { ppid: 7, ..proc("caffeinate -i", 9.0) };
    home.facts().procs = vec![(10, proc("omp", 600.0)), (7, proc("sshd-session: me@ttys001", 60.0)), (12, ssh)];
    let look = home.look();
    assert_eq!((look.rest.nap, look.rest.held), (Nap::After(10), vec!["caffeinate".to_owned()]));
}

#[test]
fn whose_command_a_process_is() {
    let build = "docker build --secret '•••' -t shop .";
    for (args, command, is) in [
        ("/bin/zsh -lc docker build --secret 'id=npmrc,src=.npmrc' -t shop .", build, true),
        ("docker build --secret id=npmrc,src=.npmrc -t shop .", build, true),
        ("docker build --secret id=npmrc,src=/tmp/project-shop/.npmrc -t cart .", build, false),
        ("docker build -t shop .", build, false),
        ("/bin/zsh -lc git push", "git push", true),
        ("/bin/zsh -lc git push --force", "git push", false),
        ("/bin/zsh -lc git push origin main", "git push origin", true),
        ("curl", "•••", false),
    ] {
        assert_eq!(is_said(args, command), is, "{args}");
    }
}

#[test]
fn what_an_agent_ends_with() {
    let mut home = home(&[task(), said(9, "toolUse", "")]);
    // What stands above it, the nearest first.
    let mut see = |above: &[&str]| {
        let chain = ["omp"].iter().chain(above).enumerate().map(|(i, args)| {
            let ppid = if i == above.len() { 1 } else { 11 + i as i32 };
            (10 + i as i32, Proc { ppid, ..proc(args, 600.0) })
        });
        home.facts().procs = chain.collect();
        home.agent().ends_with
    };
    const TERMINAL: &str = "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal";
    const PYTHON: &str = "/opt/homebrew/Cellar/python@3.13/3.13.1/Frameworks/Python.framework/Versions/3.13/Resources/Python.app/Contents/MacOS/Python run.py";
    const REX: &str =
        "/Users/me/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex server";
    const CODE: &str = "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper.app/Contents/MacOS/Code Helper --type=utility";
    const INSIDERS: &str = "/Applications/Visual Studio Code - Insiders.app/Contents/Frameworks/Code - Insiders Helper.app/Contents/MacOS/Code - Insiders Helper --type=utility";
    let app = |name: &str| Some(name.to_owned());
    for (above, ends) in [
        (&["-zsh", "login -pf me", TERMINAL][..], app("Terminal")),
        (&["-zsh", PYTHON, "-zsh", "login -pf me", TERMINAL], app("Terminal")), // an app too, but no terminal
        (&["/Applications/Xcode.app/Contents/Developer/usr/bin/make agent", "-zsh", TERMINAL], app("Terminal")),
        (&["/Applications/Xcode.app/Contents/Developer/usr/bin/make agent", "-zsh"], None),
        (
            &["/Applications/Xcode.app/Contents/Developer/usr/bin/make APP=/Applications/Safari.app/Contents/MacOS/Safari", "tmux: server"],
            app(""),
        ),
        (&["/bin/bash -c APP=/Applications/Safari.app/Contents/MacOS/Safari; omp; wait", "-zsh", TERMINAL], app("Terminal")),
        (&["/bin/sh -c /Applications/Safari.app/Contents/MacOS/Safari; omp", "tmux: server"], app("")),
        (&["-zsh", PYTHON], None),
        (&["-zsh", "/Users/me/Downloads/Ghostty.app/Contents/MacOS/ghostty"], app("Ghostty")),
        (&["-zsh", "/Users/me/Library/Application Support/iTerm2/iTermServer-3.6.11 /Users/me/x.socket"], app("iTerm2")),
        (&["-zsh", CODE], app("Visual Studio Code")),
        (&["-zsh", INSIDERS], app("Visual Studio Code …")),
        (&["-zsh", CODE, "-zsh", "tmux: server"], app("Visual Studio Code")), // started from tmux
        (&["-zsh", "/Applications/Ghostty.app/Contents/MacOS/ghostty"], app("Ghostty")),
        (&["bash", "/usr/libexec/gnome-terminal-server"], app("GNOME Terminal")),
        (&["bash", "/usr/bin/ptyxis-agent --socket-fd=3"], app("Ptyxis")),
        (&["bash", "/usr/share/code/code --type=zygote"], app("VS Code")),
        // A server keeps the terminal, whatever started that.
        (&["-zsh", "tmux: server"], app("")),
        (&["-zsh", "tmux new", TERMINAL], app("")),
        (&["-zsh", "/usr/bin/zellij --server /run/zellij/x"], app("")),
        (&["-zsh", "tern daemon"], app("")),
        (&["-zsh", REX], app("")),
        (&["-zsh", &format!("{REX} run --listen unix:///x")], app("")),
        (&["-zsh", "sshd-session: me@ttys001"], app("")), // no app of this computer
        // Nobody knows, or nobody should see it.
        (&["-zsh", "/Applications/Paseo.app/Contents/MacOS/Paseo worker.mjs --paseo-terminal-worker 1"], None),
        (&["-zsh", "/Applications/token=example123.app/Contents/MacOS/runner"], None),
        (&["bash", "/opt/something"], None),
        (&[], None),
    ] {
        assert_eq!(see(above), ends, "{above:?}");
    }
    // Without a terminal nobody knows what it hangs on.
    let log = home.folder.0.join(session_file());
    home.facts().files = vec![(11, log.to_string_lossy().into_owned())];
    home.facts().procs = vec![(11, Proc { ppid: 12, ..proc("omp", 600.0) }), (12, proc(TERMINAL, 900.0))];
    home.collector.owners_at = None;
    assert_eq!(home.agent().ends_with, None);
}

#[test]
fn whether_paseo_goes_on_without_its_app() {
    let mut home = home(&[]);
    home.paseo("p1", "omp", json!({"provider": "omp"}));
    let mut see = |note: Value, parent: i32, settings: Value| {
        let app = proc("/Applications/Paseo.app/Contents/MacOS/Paseo", 900.0);
        home.facts().procs = vec![(20, app), (21, Proc { ppid: parent, ..proc("Paseo Supervisor", 800.0) })];
        home.folder.write(".paseo/paseo.pid", &[note]);
        home.folder.write("app.json", &[settings]);
        home.agent().ends_with
    };
    let (by_app, alone) = (json!({"pid": 21, "desktopManaged": true}), json!({"pid": 21}));
    let keeps = |yes: bool| json!({"settings": {"daemon": {"keepRunningAfterQuit": yes}}});
    let app = |name: &str| Some(name.to_owned());
    assert_eq!((see(by_app.clone(), 20, keeps(false)), see(by_app.clone(), 20, json!({}))), (app("Paseo"), app("Paseo")));
    assert_eq!((see(by_app.clone(), 20, keeps(true)), see(alone, 20, keeps(false))), (app(""), app("")));
    assert_eq!(see(by_app, 1, keeps(false)), app("")); // the app that started it was quit
    assert_eq!((see(json!({"pid": 99}), 20, keeps(true)), see(json!("half a no"), 20, keeps(true))), (None, None));
    // What started it cannot be seen: only its setting tells.
    let by_app = json!({"pid": 21, "desktopManaged": true});
    assert_eq!((see(by_app.clone(), 77, keeps(false)), see(by_app, 77, keeps(true))), (None, app("")));
    assert!(!home.look().resumes);
    home.folder.write(".paseo/config.json", &[json!({"agents": {"resumeOnStartup": true}})]);
    assert!(home.look().resumes);
}

#[test]
fn whose_work_a_restart_loses() {
    let in_tmp = |folder: &str, command: &str| {
        let mut home = home(&[]);
        let step = started("a", "bash", 9, json!({"i": "Looking around", "command": command}));
        home.folder.write(&session_file(), &[json!({"type": "session", "cwd": folder}), task(), step]);
        home.agent().in_tmp
    };
    let empties = sys::empties_tmp();
    for (folder, lost) in [("/tmp", true), ("/tmp/tree", true), ("/private/tmp/tree/src", sys::MAC), ("/tmpfs", false), ("/w/tmp/x", false)]
    {
        assert_eq!(in_tmp(folder, "ls"), lost && empties, "{folder}");
    }
    // It may work in another folder than the one it was started in: a repository counts, a file does not.
    let trees = format!("/tmp/whodo-trees-{}", std::process::id());
    fs::create_dir_all(format!("{trees}/shop/.git/HEAD")).unwrap();
    fs::create_dir_all(format!("{trees}/shop/src")).unwrap();
    let found = ["shop", "shop/src/cart.rs", "notes.md"].map(|path| in_tmp("/w/shop", &format!("git -C {trees}/{path} status")));
    assert_eq!(found, [empties, empties, false]);
    // One that was cloned a moment ago counts once the user wants to know.
    let mut home = home(&[]);
    let step = started("a", "bash", 9, json!({"command": format!("git clone x {trees}/new")}));
    home.folder.write(&session_file(), &[json!({"type": "session", "cwd": "/w/shop"}), task(), step]);
    assert!(!home.agent().in_tmp);
    fs::create_dir_all(format!("{trees}/new/.git/HEAD")).unwrap();
    home.collector.look_again.store(true, Ordering::Release);
    assert_eq!(home.agent().in_tmp, empties);
    fs::remove_dir_all(trees).unwrap();
}

#[test]
fn what_was_before_a_gap_says_nothing_about_now() {
    let mut home = home(&[]);
    let mut see = |looks: u64, load: f64| {
        home.collector.looks += looks;
        home.collector.past("other TV", load)
    };
    see(1, 60.0);
    assert_eq!(see(1, 60.0), [60.0, 60.0]);
    // In three looks it did too little to be listed.
    assert_eq!(see(4, 3.0), [60.0, 60.0, 0.0, 0.0, 0.0, 3.0]);
    home.collector.history.get_mut("other TV").unwrap().1 -= 30.0;
    home.collector.looks += 1;
    assert_eq!(home.collector.past("other TV", 4.0), [4.0]);
}

#[test]
fn a_program_that_others_push_off_the_list_is_measured_on() {
    let mut home = home(&[]);
    let mut see = |loads: [f64; 7]| {
        let proc = |(i, cpu): (usize, f64)| (100 + i as i32, Proc { cpu, ..proc(&format!("/opt/tools/busy{i} --fast"), 900.0) });
        home.collector.looks += 1;
        let procs: Procs = loads.into_iter().enumerate().map(proc).collect();
        let all = sum(loads) / cores();
        home.collector.others(&procs, &HashSet::new(), all, "", vec![]).into_iter().map(|o| (o.name, o.history)).collect::<HashMap<_, _>>()
    };
    let share = |load: f64| load * cores();
    let (few, many) = ([10.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0].map(share), [10.0, 12.0, 12.0, 12.0, 12.0, 12.0, 12.0].map(share));
    let first = see(few);
    assert!(first.contains_key("busy0"), "{first:?}");
    assert!(!see(many).contains_key("busy0") && !see(many).contains_key("busy0"));
    let again = see(few).remove("busy0").unwrap();
    assert!(again.len() == 4 && again.iter().all(|load| (load - 10.0).abs() < 0.01), "{again:?}");
}

#[test]
fn an_answer_about_sleep_that_takes_long_holds_nobody_up() {
    let mut home = home(&[task(), said(9, "toolUse", "")]);
    home.facts().rest.0.nap = Nap::Never;
    home.look();
    let (to, from) = mpsc::channel();
    home.collector.resting = Some(from);
    home.collector.look_again.store(true, Ordering::Release);
    let since = Instant::now();
    assert_eq!(home.look().rest.nap, Nap::Never); // what it said before
    assert!(since.elapsed().as_secs_f64() < 1.0);
    to.send((Rest { nap: Nap::Dark, ..Rest::default() }, vec![])).unwrap();
    assert_eq!(home.look().rest.nap, Nap::Dark);
}

#[test]
fn whose_limits_an_agent_uses_up() {
    let by = |provider: &str| {
        let mut answer = said(9, "toolUse", "");
        answer["message"]["provider"] = json!(provider);
        home(&[task(), answer]).agent().limited_by
    };
    assert_eq!([by("anthropic"), by("openai-codex"), by("kimi-code"), by("")], ["Claude", "Codex", "Kimi Code", ""]);
    assert_eq!(only_claude(json!({"status": "busy"}), &[]).agent().limited_by, "Claude");
    assert_eq!(codex("codex", false, &[]).agent().limited_by, "Codex");
}

#[test]
fn containers_stand_with_their_agents() {
    let result = message("toolResult", 898, json!({"toolCallId": "a", "isError": false}));
    let mut home = home(&[task(), bash("a", 900, "docker run -d --name cache x/redis:8"), result]);
    let found = |name: &str, age: f64| docker::Found {
        id: name.into(),
        name: name.into(),
        image: "x/redis:8".into(),
        created: clock::now() - age,
        cpu: Some(0.5),
        folders: vec!["/w/API_KEY=abcdef123".into()],
        ..Default::default()
    };
    let shown = |running| Engine { host: "Docker".into(), running };
    home.facts().engine = shown(vec![found("cache", 899.0), found("old", 5000.0)]);
    let s = home.look();
    let names = |all: &[Container]| all.iter().map(|c| (c.name.clone(), c.used_by.clone())).collect::<Vec<_>>();
    assert_eq!(names(&s.agents[0].containers), [("cache".into(), vec![])]);
    // They are listed however little they do, once, and no other row has any. Folders may have secrets in their names.
    let row = s.others.iter().find(|o| o.name == "Docker").unwrap();
    assert_eq!(names(&row.containers), [("cache".into(), vec!["Fix the cart".into()]), ("old".into(), vec![])]);
    assert!(s.others.iter().all(|o| o.name == "Docker" || o.containers.is_empty()));
    assert!(!serde_json::to_string(&s).unwrap().contains("abcdef123"));
    // One without a name of its own stays with who started it, even when that command has ended.
    home.facts().engine = shown(vec![found("bold_curie", 9.0)]);
    home.facts().procs.push((11, Proc { ppid: 10, ..proc("docker run --rm x/redis:8 redis-server", 10.0) }));
    assert_eq!(home.look().agents[0].containers.len(), 1);
    home.facts().procs.pop();
    assert_eq!(home.look().agents[0].containers.len(), 1);
    // A command for another engine than whodo's says nothing about these.
    home.facts().engine = shown(vec![found("sad_bell", 9.0)]);
    home.facts().procs.push((12, Proc { ppid: 10, ..proc("docker logs -f sad_bell", 5.0) }));
    home.facts().variables.push((12, "DOCKER_CONTEXT", "staging".into()));
    assert_eq!(home.look().agents[0].containers.len(), 0);
    home.facts().variables.clear();
    assert_eq!(home.look().agents[0].containers.len(), 1);
    home.facts().engine = Engine::default();
    let s = home.look();
    assert!(s.agents[0].containers.is_empty() && s.others.iter().all(|o| o.name != "Docker"));
}

#[test]
fn a_container_with_a_name_is_looked_up_in_the_whole_log() {
    let named = |call: &str, ago, name: &str| {
        let result = message("toolResult", ago - 1, json!({"toolCallId": call, "isError": false}));
        [bash(call, ago, &format!("cd /x && docker run -d --name {name} redis:8 >/dev/null")), result]
    };
    // Of a session only the last part is read otherwise.
    let long = said(500, "toolUse", &"y".repeat(3_000_000));
    let mut home = home(&[&[task()][..], &named("a", 900, "shop_db"), &[long]].concat());
    home.folder.write(&session_file().replace(".jsonl", "/Child.jsonl"), &named("b", 300, "of-child"));
    let found = |name: &str, age: f64| docker::Found {
        id: name.into(),
        name: name.into(),
        image: "redis:8".into(),
        created: clock::now() - age,
        ..Default::default()
    };
    let shown = |running| Engine { host: "Docker".into(), running };
    let names = |a: Agent| a.containers.into_iter().map(|c| c.name).collect::<Vec<_>>();
    home.facts().engine = shown(vec![found("shop_db", 899.0), found("of-child", 299.0), found("other", 299.0)]);
    assert_eq!(names(home.agent()), ["of-child", "shop_db"]);
    // An agent that was told to talk to another engine gave its names there.
    home.collector.begun.clear();
    home.facts().variables.push((10, "DOCKER_HOST", "ssh://staging".into()));
    assert_eq!(names(home.agent()), [""; 0]);
    home.facts().variables.clear();
    // What a subagent starts later is found as well.
    let more = named("c", 0, "other").map(|record| crate::logs::tests::line(&record));
    home.folder.append(&session_file().replace(".jsonl", "/Child.jsonl"), &more.concat());
    home.facts().engine = shown(vec![found("other", 0.0)]);
    assert_eq!(names(home.agent()), ["other"]);
}

#[test]
fn what_is_wrong_with_a_container_comes_first() {
    let mut home = home(&[task()]);
    let one = |name: &str, folder: &str, cpu: f64, health| docker::Found {
        id: name.into(),
        name: name.into(),
        folders: vec![folder.into()],
        cpu: Some(cpu),
        health,
        ..Default::default()
    };
    let running = vec![
        one("web-10", "/w/shop", 0.1, Health::Fine),
        one("web-2", "/w/shop", 0.1, Health::Fine),
        one("api", "/w/shop", 0.1, Health::Starting),
        one("busy", "/w/zoo", 30.0, Health::Fine),
        one("cron", "/w/atlas", 0.0, Health::Restarting),
    ];
    home.facts().engine = Engine { host: "Docker".into(), running };
    let s = home.look();
    let names = |all: &[Container]| all.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&s.others.iter().find(|o| o.name == "Docker").unwrap().containers), ["cron", "busy", "api", "web-2", "web-10"]);
    assert_eq!(names(&s.agents[0].containers), ["api", "web-2", "web-10"]);
}

#[test]
fn what_containers_need_is_counted_once() {
    let mut home = home(&[task()]);
    let running = vec![docker::Found { id: "a".into(), name: "a".into(), cpu: Some(20.0), ..Default::default() }];
    home.facts().engine = Engine { host: "Docker".into(), running };
    // The program that runs them stands under another name.
    home.facts().procs.push((30, Proc { cpu: 20.0 * cores(), ..proc("limactl hostagent", 60.0) }));
    let rows = |s: Snapshot| s.others.into_iter().map(|o| (o.name, o.cpu.round())).collect::<Vec<_>>();
    assert_eq!(rows(home.look()), [("limactl".into(), 20.0), ("Docker".into(), 0.0)]);
    home.facts().procs.push((31, Proc { cpu: 0.1, ..proc("dockerd", 60.0) }));
    assert_eq!(rows(home.look()), [("limactl".into(), 20.0), ("Docker".into(), 0.0)]);
}

#[test]
#[cfg(target_os = "macos")]
fn a_virtual_machine_belongs_to_its_app() {
    const MACHINE: &str = "/System/Library/Frameworks/Virtualization.framework/Versions/A/XPCServices/com.apple.Virtualization.VirtualMachine.xpc/Contents/MacOS/com.apple.Virtualization.VirtualMachine";
    let mut home = home(&[task()]);
    let busy = |args: &str| Proc { cpu: 5.0 * cores(), ..proc(args, 60.0) };
    home.facts().procs.extend([
        (30, busy(MACHINE)),
        (31, busy(MACHINE)),
        (32, busy("/Applications/Docker.app/Contents/MacOS/com.docker.backend")),
    ]);
    let rows = |home: &mut Home| {
        let mut rows: Vec<(String, f64)> = home.look().others.into_iter().map(|o| (o.name, o.cpu.round())).collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    };
    // It may have opened nothing yet.
    assert_eq!(rows(&mut home)[..2], [("Docker (app)".into(), 5.0), ("Virtual machine".into(), 10.0)]);
    home.facts().files = vec![
        (30, "/Users/x/disk.raw".into()),
        (30, "/Applications/Docker.app/Contents/Resources/linuxkit/kernel".into()),
        (31, "/Users/x/.colima/_lima/colima/basedisk".into()),
    ];
    assert_eq!(rows(&mut home)[..2], [("Colima".into(), 5.0), ("Docker (app)".into(), 10.0)]);
}
