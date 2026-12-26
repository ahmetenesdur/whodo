use std::sync::Mutex;

use serde_json::json;

use super::*;
use crate::logs::tests::{Folder, at, claude, event, message, said, started, task};
use crate::sys::Proc;

const ID: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883830";
const OTHER: &str = "01a2b3a6-fe7e-727d-8b76-732b8c883831";

/// What the made-up computer says.
#[derive(Default)]
struct Facts {
    procs: Vec<(i32, Proc)>,
    listing: Option<Result<Value, &'static str>>,
    permits: String,
    asked: Vec<String>,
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
    fn open_files(&self, _: &[i32]) -> Vec<(i32, String)> {
        vec![]
    }
    fn agent_id(&self, _: i32) -> Option<String> {
        None
    }
    fn terminal(&self, pid: i32) -> Option<String> {
        (pid == 10).then(|| "ttys001".into())
    }
    fn memory_free(&self) -> Option<i64> {
        Some(50)
    }
    fn paseo(&self, args: &[&str]) -> Answer {
        let mut facts = self.0.lock().unwrap();
        facts.asked.push(args.join(" "));
        if args[0] == "permit" {
            return Answer::Said(facts.permits.clone());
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
    let folders =
        Folders { home: folder.0.clone(), paseo: folder.0.join(".paseo"), claude: folder.0.join("claude"), codex: folder.0.join("codex") };
    let path = folder.write(&session_file(), &[&[json!({"type": "session", "cwd": "/w/shop"})], log].concat());
    folder.write(".omp/agent/terminal-sessions/ttys001", &[json!("/w/shop"), json!(path.to_str().unwrap())]);
    let facts = Fake::default();
    facts.0.lock().unwrap().procs = vec![(10, proc("omp", 600.0))];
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
    let request = Request { id: "r".into(), tool: "Bash".into(), text: "rm -r x".into(), complete: false };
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
}

/// A log of Claude Code and a request that Paseo names only by its tool.
struct Guess {
    folder: Folder,
    log: Log,
    collector: Collector,
}

impl Guess {
    fn new(ago: i64) -> Guess {
        let folder = Folder::new();
        let path = folder.write("c.jsonl", &[claude("user", 60, json!("Pay"), json!({})), Guess::call("a", ago, "sleep 99")]);
        let folders = Folders { home: folder.0.clone(), paseo: folder.0.clone(), claude: folder.0.clone(), codex: folder.0.clone() };
        let mut guess = Guess {
            log: (Tail::new(path), Session::new(Kind::Claude)),
            collector: Collector::new(Box::new(Fake::default()), folders),
            folder,
        };
        assert_eq!(guess.ask(&["r"]), [false]); // just seen: its own call may not be in the log yet
        guess.collector.guessed.get_mut("r").unwrap().1 -= 6.0;
        guess
    }

    fn call(id: &str, ago: i64, command: &str) -> Value {
        claude("assistant", ago, json!([{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]), json!({}))
    }

    fn ask(&mut self, ids: &[&str]) -> Vec<bool> {
        let ask = |id: &&str| Request { id: id.to_string(), tool: "Bash".into(), text: String::new(), complete: true };
        let mut asks: Vec<Request> = ids.iter().map(ask).collect();
        self.collector.told(&mut asks, Some(&mut self.log));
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
    let known = [command.clone(), "ls".to_owned()];
    assert_eq!(uncut(&cut(0), known.iter()), (command.clone(), true));
    assert_eq!(uncut("ls", known.iter()), ("ls".into(), true));
    for unknown in [cut(1), format!("x{}", cut(0)), "[…5ch elided…]".into(), cut(0) + "[…5ch elided…]"] {
        assert_eq!(uncut(&unknown, known.iter()), (unknown.clone(), false));
    }
    let twin = command[..command.len() - 1].to_owned() + "!";
    assert!(!uncut(&cut(0), known.iter().chain([&twin])).1); // two fit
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
        home.facts().permits = json!([{"id": "r", "agentId": "p1", "name": "bash", "description": text}]).to_string();
        home.agent();
        home.collector.guessed.values_mut().for_each(|guess| guess.1 -= 6.0);
        home.agent().requests.remove(0)
    };
    let whole = ask(&mut home, &mark(&command("safe")));
    assert_eq!((whole.text, whole.complete), (command("safe"), true));
    let two = json!([1, 2].map(|i| json!({"id": format!("r{i}"), "agentId": "p1", "name": "bash", "description": mark(&command("safe"))})));
    home.facts().permits = two.to_string();
    home.agent();
    home.collector.guessed.values_mut().for_each(|guess| guess.1 -= 6.0);
    assert!(home.agent().requests.iter().all(|r| !r.complete)); // one of them may end in another way
    // The log goes on to another command that begins the same and is as long, but does not wait.
    home.folder.append("s.jsonl", &crate::logs::tests::line(&bash("b", 100, &command("evil"))));
    home.collector.absent = Absent { asked: clock::now(), since: HashMap::from([("r".into(), clock::now() - 50.0)]) };
    assert!(!ask(&mut home, &mark(&command("evil"))).complete);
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
    let folders = Folders { home: folder.0.clone(), paseo: folder.0.clone(), claude: folder.0.clone(), codex: folder.0.clone() };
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
    let folders = Folders { home: folder.0.clone(), paseo: folder.0.clone(), claude: folder.0.clone(), codex: folder.0.clone() };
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
        fn agent_id(&self, _: i32) -> Option<String> {
            None
        }
        fn terminal(&self, _: i32) -> Option<String> {
            None
        }
        fn memory_free(&self) -> Option<i64> {
            Here.memory_free()
        }
        fn paseo(&self, _: &[&str]) -> Answer {
            Answer::Missing
        }
        fn usage(&self) -> Box<dyn FnOnce() -> String + Send> {
            Box::new(String::new)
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
