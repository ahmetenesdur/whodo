//! Other computers, each watched over one SSH connection that comes back by itself.
//!
//! whodo brings itself: the first time it puts a small program into the cache folder over there, which later connections
//! find again. Then `far` runs on that side.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock, mpsc};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::act::Outcome;
use crate::config::{MachineRule, Rules, rules};
use crate::lang::{lang, tx};
use crate::model::{Agent, Cut, MachineLook, Other, Snapshot, View, sum};
use crate::run::quoted;
use crate::screen::EVERY;
use crate::{clock, json as records, tf};

mod gate;

/// whodo for other systems, as `uname -sm` calls them, with the SHA-256 of each, unpacked.
static PARTS: &[(&str, &str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/far.rs"));

/// The SHA-256 of the input, with whatever a system has for that.
macro_rules! sum {
    () => {
        "{ sha256sum || shasum -a 256 || openssl dgst -sha256 -r; } 2>/dev/null"
    };
}

/// Runs over there: use the program that is there or take it from the input, then start it. Before that it asks for what it
/// needs with a line of JSON; whatever a server prints at a login is no such line. What is there may come from somebody who can
/// write into the cache but start nothing outside of a sandbox, like an agent, so it has to be the very program.
const START: &str = concat!(
    r#"d="${XDG_CACHE_HOME:-$HOME/.cache}/whodo"; k=$(uname -sm | tr " " -); f="$d/far-$1-$k"; s=$([ -x "$f" ] && "#,
    sum!(),
    r#" < "$f"); case " $4 " in *" $k=${s%% *} "*) ;; *) echo "{\"far\":\"$(uname -sm)\"}"; read n || exit 1; umask 077; "#,
    r#"mkdir -p "$d" && head -c "$n" | gzip -dc > "$f.$$" && chmod 700 "$f.$$" && mv -f "$f.$$" "$f" || { rm -f "$f.$$"; exit 73; }; "#,
    r#"find "$d" -name "far-*" -mtime +30 -exec rm -f {} + ;; esac; "#,
    r#"echo "{\"far\":\"ready\"}"; WHODO_LANG="$2" TZ="$3" exec "$f" --far"#
);

/// Where this program is, if the running one is another, as in tests.
pub static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

fn program() -> Option<PathBuf> {
    PROGRAM.get().cloned().or_else(|| std::env::current_exe().ok())
}

/// Which program this is: another version or build gets its own place over there.
static BUILD: LazyLock<String> = LazyLock::new(|| {
    let mut all = DefaultHasher::new();
    PARTS.hash(&mut all);
    if PARTS.is_empty() {
        program().and_then(|path| std::fs::read(path).ok()).hash(&mut all);
    }
    format!("{}-{:016x}", env!("CARGO_PKG_VERSION"), all.finish())
});

/// What `uname -sm` says here.
const OWN: &str = match (std::env::consts::OS.as_bytes(), std::env::consts::ARCH.as_bytes()) {
    (b"macos", b"aarch64") => "Darwin arm64",
    (b"macos", _) => "Darwin x86_64",
    (_, b"aarch64") => "Linux aarch64",
    _ => "Linux x86_64",
};

/// The programs that may run over there, each as `SYSTEM=SHA-256`.
static SUMS: LazyLock<String> = LazyLock::new(|| {
    let mut all: Vec<(&str, String)> = PARTS.iter().map(|(kind, sum, _)| (*kind, (*sum).to_owned())).collect();
    if !all.iter().any(|(kind, _)| *kind == OWN)
        && let Some(own) = program().and_then(|path| std::fs::File::open(path).ok())
        && let Ok(done) = Command::new("sh").args(["-c", sum!()]).stdin(own).output()
    {
        all.extend(String::from_utf8_lossy(&done.stdout).split_whitespace().next().map(|sum| (OWN, sum.to_owned())));
    }
    all.iter().map(|(kind, sum)| format!("{}={sum}", kind.replace(' ', "-"))).collect::<Vec<_>>().join(" ")
});

/// The program for a system, packed with gzip.
fn part_for(kind: &str) -> Option<Vec<u8>> {
    if let Some((.., part)) = PARTS.iter().find(|(name, ..)| *name == kind) {
        return Some(part.to_vec());
    }
    // A build from source has no parts, but itself.
    let program = program().filter(|_| kind == OWN)?;
    let packed = Command::new("gzip").arg("-c").arg(program).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    packed.status.success().then_some(packed.stdout)
}

/// What ssh's own words mean for the user, and what to do about it.
fn refusal(said: &str, ssh: &str) -> String {
    if said.contains("IDENTIFICATION HAS CHANGED") {
        tf!("its identity has changed! Find out why before you continue: ssh %s", ssh)
    } else if said.contains("verification failed") {
        tf!("its identity is not confirmed yet. Connect once: ssh %s", ssh)
    } else if said.contains("Permission denied") {
        tf!("refused the login. Add your SSH key to the ssh-agent: ssh-add. If it was never there: ssh-copy-id %s", ssh)
    } else {
        tx("not reachable, trying again").into()
    }
}

/// How far the far side has come in saying who it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
enum Greeting {
    #[default]
    None,
    /// It has asked for the program.
    Asked,
    Ready,
}

#[derive(Default)]
struct State {
    data: Option<Arc<Snapshot>>,
    /// When it arrived.
    at: Option<f64>,
    /// When the far end said anything last, and whether it has begun to look: only then it takes orders.
    heard: f64,
    ready: bool,
    greeting: Greeting,
    problem: String,
    rows: IndexMap<String, Map<String, Value>>,
    limits: Value,
    /// Who is at work there, in words that only the far end reads: it gets them back when it begins anew.
    going: Value,
    /// `Snapshot::ahead` of what arrives.
    ahead: i64,
    /// What the thread that writes to ssh takes; it may wait for a slow line, nobody else does.
    pipe: Option<mpsc::SyncSender<Letter>>,
    /// Orders without an answer yet.
    orders: HashMap<u64, mpsc::Sender<Outcome>>,
    count: u64,
    /// ssh, while it runs.
    process: Option<u32>,
    /// Try again now.
    retry: bool,
}

/// The connection to a machine. Clones share it.
#[derive(Clone)]
pub struct Link {
    ssh: String,
    state: Arc<(Mutex<State>, Condvar)>,
}

/// Why a line from the far end cannot be used.
#[derive(Debug)]
struct Unknown;

impl Link {
    fn new(ssh: &str) -> Link {
        let state = State { problem: tx("connecting…").into(), limits: json!([]), ..State::default() };
        Link { ssh: ssh.into(), state: Arc::new((Mutex::new(state), Condvar::new())) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn start(self) {
        std::thread::spawn(move || {
            let mut pause = EVERY;
            loop {
                let began = clock::mono();
                self.state().retry = false;
                let problem = self.connect().unwrap_or_else(|_| tx("not reachable, trying again").into()); // no ssh on this computer
                self.state().problem = problem;
                if clock::mono() - began > 60.0 {
                    pause = EVERY;
                }
                let state = self.state();
                let _ = self.state.1.wait_timeout_while(state, Duration::from_secs_f64(pause), |state| !state.retry);
                pause = (2.0 * pause).min(60.0);
            }
        });
    }

    pub fn retry(&self) {
        self.state().retry = true;
        self.state.1.notify_all();
    }

    fn command(&self) -> Command {
        let offset = -clock::offset(clock::now() as i64) / 60;
        // "Today" is this user's day.
        let zone = format!("<LOC>{}{}:{:02}", if offset < 0 { "-" } else { "+" }, offset.abs() / 60, offset.abs() % 60);
        let far: Vec<String> = ["sh", "-c", START, "whodo", &BUILD, lang().code(), &zone, &SUMS].iter().map(|word| quoted(word)).collect();
        let mut ssh = Command::new("ssh");
        // Neither the user's keys nor the screen are for the other side.
        ssh.args([
            "-T",
            "-a",
            "-x",
            // Nor is it for the tunnels that they set up for this host: they would take the ports.
            "-o",
            "ClearAllForwardings=yes",
            // It may use a connection that the user shares, but the user's own must not hang on this one.
            "-o",
            "ControlMaster=no",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=10",
            "-o",
            "ServerAliveCountMax=3",
        ]);
        ssh.args(["-o", "Compression=yes", "--", &self.ssh, &format!("exec {}", far.join(" "))]);
        ssh.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ssh
    }

    /// Hold one connection until it ends; returns why it did.
    fn connect(&self) -> io::Result<String> {
        let offset = clock::offset(clock::now() as i64);
        let mut ssh = self.command().spawn()?;
        let (out, err) = (ssh.stdout.take(), ssh.stderr.take());
        let errors = std::thread::spawn(move || last_words(err));
        {
            let mut state = self.state();
            state.rows.clear();
            state.pipe = ssh.stdin.take().map(writer);
            state.process = Some(ssh.id());
            (state.heard, state.ready, state.greeting) = (clock::mono(), false, Greeting::None);
        }
        let mut next = 0.0;
        let mut why = String::new();
        let mut lines = BufReader::new(out.expect("piped"));
        let mut line = vec![];
        loop {
            line.clear();
            match lines.by_ref().take(MOST).read_until(b'\n', &mut line) {
                Ok(n) if n as u64 == MOST => {
                    why = tx("sent data whodo cannot read").into();
                    break;
                }
                Ok(n) if n > 0 => {}
                _ => break,
            }
            match self.hear(&line) {
                Ok(None) => {}
                Ok(Some(problem)) => {
                    why = problem;
                    break;
                }
                Err(Unknown) => {
                    self.state().data = None;
                    why = tx("sent data whodo cannot read").into();
                    break;
                }
            }
            if clock::offset(clock::now() as i64) != offset {
                break; // summer time began or ended; its "today" has to follow
            }
            if line.len() > 1000 {
                std::thread::sleep(Duration::from_secs_f64((next - clock::mono()).max(0.0)));
                next = clock::mono() + LEAST;
            }
        }
        {
            let mut state = self.state();
            (state.pipe, state.process, state.ready) = (None, None, false);
            state.orders.clear(); // whoever waits for an answer hears that there is none
        }
        end(ssh.id(), libc::SIGKILL);
        let code = ssh.wait()?.code();
        let said = errors.join().unwrap_or_default();
        Ok(match code {
            _ if !why.is_empty() => why,
            Some(73 | 126) => tx("does not let whodo install or run its helper").into(),
            _ => refusal(&said, &self.ssh),
        })
    }

    /// One line from over there; anything unknown, like a greeting of the shell, is skipped. Returns a problem that ends
    /// the connection.
    fn hear(&self, line: &[u8]) -> Result<Option<String>, Unknown> {
        let Some(mut message) = records::parse(line).filter(Value::is_object) else { return Ok(None) };
        if let Some(kind) = message["far"].as_str() {
            return self.greet(kind);
        }
        let mut state = self.state();
        if let Some(number) = message["done"].as_u64() {
            if let Some(waiting) = state.orders.remove(&number) {
                let _ = waiting.send(match message["well"].as_bool() {
                    Some(true) => Outcome::Done,
                    Some(false) => Outcome::Failed,
                    None => Outcome::Unknown,
                });
            }
            return Ok(None);
        }
        let there = message["now"].as_i64().filter(|there| (0..1 << 40).contains(there));
        if let Some(problem) = message["problem"].as_str() {
            state.data = None;
            state.problem = match problem {
                "closed" => tx("Paseo is not running"),
                "missing" => tx("no Claude Code, Codex, OpenCode, omp or Paseo found"),
                _ => tx("Paseo is not responding."),
            }
            .into();
        } else if let Some(look) = message.get_mut("look").and_then(Value::as_object_mut) {
            let look = std::mem::take(look);
            // A few seconds are the way from there. What was found stays until it is clearly another: times must not tremble.
            let ahead = there.map_or(0, |there| there - clock::now() as i64);
            if (ahead - state.ahead).abs() > 10 {
                state.ahead = if ahead.abs() > 10 { ahead } else { 0 };
            }
            let look = state.whole(look, there.unwrap_or(clock::now() as i64)).ok_or(Unknown)?;
            if let Some(going) = message.get_mut("going").map(Value::take) {
                state.going = if weight(&going) < 1_000_000 { going } else { Value::Null };
            }
            state.data = Some(Arc::new(Snapshot { ahead: state.ahead, ..look }));
            state.at = Some(clock::mono());
            state.problem.clear();
        } else {
            return Ok(None);
        }
        (state.heard, state.ready) = (clock::mono(), true);
        // Tells the far end that someone still listens.
        state.write(b"\n".to_vec(), None);
        Ok(None)
    }

    /// The far side tells what system it is, if it needs the program, and that it is there; each of that once.
    fn greet(&self, kind: &str) -> Result<Option<String>, Unknown> {
        let (greeting, going) = {
            let mut state = self.state();
            let next = if kind == "ready" { Greeting::Ready } else { Greeting::Asked };
            if state.greeting >= next {
                return Err(Unknown);
            }
            state.greeting = next;
            state.heard = clock::mono();
            (next, state.going.clone())
        };
        // Outside the lock: the program is large, and the screen waits for nobody.
        let mut reply = vec![];
        if greeting == Greeting::Ready {
            let mut first = serde_json::to_value(Rules { machine: vec![], ..rules().clone() }).unwrap_or_default();
            first["going"] = going;
            reply.extend((first.to_string() + "\n").bytes());
        } else if let Some(part) = part_for(kind) {
            reply.extend(format!("{}\n", part.len()).bytes());
            reply.extend(part);
        } else {
            let kind = crate::text::visible(crate::text::first(kind, 60));
            return Ok(Some(tf!("runs %s, which this build of whodo does not support", kind)));
        }
        self.state().write(reply, None);
        Ok(None)
    }

    /// Like `act::act`, on that machine.
    pub fn act(&self, command: &[String]) -> Outcome {
        let (to, from) = mpsc::channel();
        {
            let mut state = self.state();
            if !state.ready {
                return Outcome::Failed; // the far end does not take orders yet
            }
            state.count += 1;
            let number = state.count;
            let until = clock::now() as i64 + state.ahead + 15 + PATIENCE as i64; // by its clock, which is known that well
            let mut order = json!({"id": number, "command": command, "until": until}).to_string();
            order.push('\n');
            if !state.write(order.into_bytes(), Some(clock::mono() + 10.0)) {
                return Outcome::Failed;
            }
            state.orders.insert(number, to);
        }
        match from.recv_timeout(Duration::from_secs(PATIENCE)) {
            Ok(outcome) => outcome,
            Err(mpsc::RecvTimeoutError::Disconnected) => Outcome::Unknown, // the connection ended before the answer
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.state().hang_up(); // nothing of it may arrive later
                Outcome::Unknown
            }
        }
    }
}

/// What goes to the far end, and until when it makes sense.
struct Letter {
    bytes: Vec<u8>,
    until: Option<f64>,
}

/// Bytes in a line from the other side, and agents in it; a look at a hundred agents takes a quarter of that.
const MOST: u64 = 4_000_000;
const AGENTS: usize = 1000;

/// Seconds between two looks that are taken from one computer at least. Whoever sends them faster has to wait.
const LEAST: f64 = 0.5;

/// Seconds after which an order counts as failed; whatever paseo does over there ends sooner.
const PATIENCE: u64 = 40;

/// Write to ssh from a thread of its own, until there is nobody left to send anything.
fn writer(mut to: ChildStdin) -> mpsc::SyncSender<Letter> {
    let (send, from) = mpsc::sync_channel::<Letter>(64);
    std::thread::spawn(move || {
        while let Ok(Letter { bytes, until }) = from.recv() {
            if until.is_some_and(|until| clock::mono() > until) {
                continue; // the user was told that it failed, so it must not arrive later
            }
            if to.write_all(&bytes).and_then(|()| to.flush()).is_err() {
                return;
            }
        }
    });
    send
}

/// End ssh, with whatever it has started: the program of a `ProxyCommand` would keep the pipe open that is read to its end.
fn end(ssh: u32, signal: libc::c_int) {
    // SAFETY: only sends a signal. It leads a group of its own, and is waited for only later, so the number is its own.
    unsafe { libc::kill(-(ssh as i32), signal) };
}

/// About how many bytes of memory it takes.
fn weight(value: &Value) -> u64 {
    8 + match value {
        Value::String(text) => text.len() as u64,
        Value::Array(all) => all.iter().map(weight).sum(),
        Value::Object(all) => all.iter().map(|(key, value)| key.len() as u64 + weight(value)).sum(),
        _ => 0,
    }
}

impl State {
    /// Whether it is on its way; not if there is no connection, or one that takes nothing any more.
    fn write(&self, bytes: Vec<u8>, until: Option<f64>) -> bool {
        self.pipe.as_ref().is_some_and(|pipe| pipe.try_send(Letter { bytes, until }).is_ok())
    }

    /// End a connection that hangs; its thread makes a new one.
    fn hang_up(&mut self) {
        self.pipe = None;
        if let Some(pid) = self.process.take() {
            end(pid, libc::SIGTERM);
        }
    }

    /// A snapshot out of a look that carries only what changed, or None if it lacks what the screen counts on: a machine
    /// with another idea of this format must not take the others down with it.
    fn whole(&mut self, mut look: Map<String, Value>, there: i64) -> Option<Snapshot> {
        let (mut rows, mut size) = (IndexMap::new(), 0);
        let Value::Array(agents) = look.remove("agents")? else { return None };
        for agent in agents {
            let Value::Object(mut agent) = agent else { return None };
            gate::agent(&mut agent);
            let id = agent.get("id")?.as_str()?.to_owned();
            let mut row = self.rows.swap_remove(&id).unwrap_or_default();
            row.extend(agent);
            size += row.iter().map(|(key, value)| key.len() as u64 + weight(value)).sum::<u64>();
            if rows.len() >= AGENTS || size > MOST {
                return None; // nobody has that many, and all of it is kept
            }
            rows.insert(id, row);
        }
        self.rows = rows;
        gate::look(&mut look);
        if let Some(limits) = look.remove("limits") {
            self.limits = limits;
        }
        look.insert("limits".into(), self.limits.clone());
        look.insert("agents".into(), self.rows.values().cloned().map(Value::Object).collect());
        let mut s: Snapshot = serde_json::from_value(Value::Object(look)).ok()?;
        s.cut.truncate(100);
        gate::sober(&mut s, there);
        // What would be run there has to be what is shown here.
        for ask in s.agents.iter_mut().flat_map(|a| &mut a.requests).filter(|ask| !ask.input.is_empty()) {
            ask.complete &= crate::json::parse(ask.input.as_bytes()).is_some_and(|input| input["command"] == ask.text.as_str());
        }
        let is_time = |at: &Option<String>| at.as_ref().is_none_or(|at| clock::is_stamp(at));
        let sound = matches!(s.hourly.len(), 0 | 24)
            && s.agents.iter().all(|a| is_time(&a.ended) && a.steps.iter().all(|(at, _, _)| is_time(at)))
            && s.limits.iter().all(|p| !p.accounts.is_empty())
            && s.limits.iter().flat_map(|p| &p.accounts).map(|a| 1 + a.windows.len()).sum::<usize>() < 1000;
        sound.then_some(s)
    }
}

/// The end of what ssh complains about.
fn last_words(from: Option<impl Read>) -> String {
    let (mut all, mut buffer) = (VecDeque::new(), [0; 4096]);
    let Some(mut from) = from else { return String::new() };
    while let Ok(n @ 1..) = from.read(&mut buffer) {
        all.extend(&buffer[..n]);
        all.drain(..all.len().saturating_sub(65536));
    }
    String::from_utf8_lossy(all.make_contiguous()).into_owned()
}

/// A machine as the refreshing thread sees it.
pub struct Machine {
    pub name: String,
    pub link: Link,
    /// The far end does not send its graphs.
    history: HashMap<String, VecDeque<f64>>,
    /// When it was seen last without a problem.
    well: f64,
}

impl Machine {
    pub fn new(rule: &MachineRule) -> Machine {
        Machine { name: rule.name.clone(), link: Link::new(&rule.ssh), history: HashMap::new(), well: 0.0 }
    }

    pub fn start(self) -> Machine {
        self.link.clone().start();
        self
    }

    /// The latest snapshot, and what is wrong. Called once per refresh, which is what the graphs count in.
    pub fn look(&mut self) -> MachineLook {
        let now = clock::mono();
        let (data, at, mut problem) = {
            let mut state = self.link.state();
            // Before it is ready it may still take the program, over a slow line.
            if state.process.is_some() && now - state.heard > if state.ready { 90.0 } else { 600.0 } {
                state.hang_up();
            }
            (state.data.clone(), state.at.unwrap_or(f64::NEG_INFINITY), state.problem.clone())
        };
        if data.is_some() && problem.is_empty() && now - at > 45.0 {
            problem = tx("no response, trying again").into(); // connected, but it stopped looking
        }
        let is_well = problem.is_empty();
        if is_well {
            if now - self.well > 20.0 {
                self.history.clear(); // what was before says nothing about the time when it is back
            }
            self.well = now;
        }
        let look = data.filter(|_| is_well || now - at <= 90.0).map(|s| Arc::new(self.with_history(&s, is_well)));
        MachineLook { name: self.name.clone(), problem, look }
    }

    /// `is_new`: these loads are of now, not the last ones that were known.
    fn with_history(&mut self, s: &Snapshot, is_new: bool) -> Snapshot {
        let mut s = s.clone();
        let mut kept = HashMap::new();
        let mut past = |id: &str, cpu: f64| {
            let mut loads = self.history.remove(id).unwrap_or_default();
            if loads.len() == 240 {
                loads.pop_front();
            }
            loads.extend(is_new.then_some(cpu));
            let all = loads.iter().copied().collect();
            kept.insert(id.to_owned(), loads);
            all
        };
        s.agents.iter_mut().for_each(|a| a.history = past(&a.id, a.cpu));
        s.others.iter_mut().for_each(|o| o.history = past(&o.id, o.cpu));
        s.history = past("total", s.cpu);
        self.history = kept;
        s
    }
}

/// One view of all machines.
pub fn merged(looks: Vec<MachineLook>) -> View {
    let mut now = Snapshot { time: clock::wall(), ..Snapshot::default() };
    let small = tx("Kernel and small jobs");
    for m in &looks {
        let Some(s) = &m.look else { continue };
        let id = |id: &str| format!("{}/{id}", m.name);
        let machine = Some(m.name.clone());
        now.agents.extend(s.agents.iter().map(|a| {
            let mut a = Agent { id: id(&a.id), machine: machine.clone(), lost: !m.problem.is_empty(), ..a.clone() };
            if s.ahead != 0 {
                let times = a.steps.iter_mut().map(|(at, _, _)| at).chain([&mut a.ended]);
                times.flatten().for_each(|at| *at = clock::moved(at, s.ahead));
            }
            a
        }));
        now.cut.extend(s.cut.iter().map(|cut| Cut { id: id(&cut.id), machine: machine.clone(), ..cut.clone() }));
        let big = s.others.iter().filter(|o| (o.cpu >= 5.0 || !o.containers.is_empty()) && o.name != small);
        now.others.extend(big.map(|o| Other { id: id(&o.id), machine: machine.clone(), ..o.clone() }));
        crate::limits::add(&mut now.limits, &s.limits);
    }
    now.others.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    let seen = || looks.iter().filter_map(|m| m.look.as_ref());
    now.omp = seen().any(|s| s.omp);
    now.today = seen().any(|s| s.today.is_some()).then(|| sum(seen().filter_map(|s| s.today)));
    if seen().any(|s| !s.hourly.is_empty()) {
        now.hourly = (0..24).map(|hour| sum(seen().filter_map(|s| s.hourly.get(hour).copied()))).collect();
    }
    View { now, machines: looks }
}

/// `whodo --add-machine`: check a computer step by step and write it to the configuration; says what to do when something is
/// missing. Returns the exit code.
pub fn add(ssh: &str, name: &str) -> i32 {
    use crate::config::{self, FILE, reason};
    let mut name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        // me@web.example.com:22 -> web, but a whole IP address
        let host = ssh.trim_start_matches("ssh://").rsplit('@').next().unwrap_or("");
        let host = host.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(host, |(host, _)| host);
        let address = host.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b':');
        name = if address { host } else { host.split('.').next().unwrap_or(host) }.into();
    }
    if let Some(known) = rules().machine.iter().find(|m| m.ssh == ssh) {
        println!("{}", tf!("This machine has already been added as '%s'", &known.name));
        return 0;
    }
    if rules().machine.iter().any(|m| m.name == name) {
        eprintln!(
            "whodo: {}",
            tf!("Another machine is called '%s' already. Give this one a name: whodo --add-machine %s NAME", &name, ssh)
        );
        return 2;
    }
    let section = format!("[machine.{name}]\nssh = {ssh}\n");
    if name.contains(['[', ']']) || ssh.is_empty() {
        eprintln!("whodo: {}", tf!("[%s]: '%s' is missing", format!("machine.{name}"), "ssh"));
        return 2;
    }
    let before = std::fs::read_to_string(&*FILE).unwrap_or_default();
    let gap = if before.is_empty() {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let addition = format!("{gap}{section}");
    if let Err(why) = config::parse(&(before + &addition), Rules::default()) {
        eprintln!("whodo: {why}");
        return 2;
    }
    let failed = |why: &str| {
        eprintln!("{}", tf!("Not added. %s: %s", &name, why.replace(tx("not reachable, trying again"), tx("not reachable"))));
        1
    };
    println!("{}", tf!("Connecting to %s…", ssh));
    // With the terminal, so that ssh can ask whether to trust a computer it does not know.
    let tried = Command::new("ssh")
        .args([
            "-T",
            "-a",
            "-x",
            "-o",
            "ClearAllForwardings=yes",
            "-o",
            "ControlMaster=no",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "PreferredAuthentications=publickey",
            "--",
            ssh,
            "exit 0",
        ])
        .stdin(Stdio::inherit())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match tried {
        Err(e) => return failed(&reason(&e)),
        Ok(done) if !done.status.success() => {
            let said = String::from_utf8_lossy(&done.stderr);
            // Later the same words more often mean that this computer is offline, so only this check blames the address.
            let lost = said.contains("Could not resolve");
            return failed(&if lost { tf!("cannot find a computer at this address: %s", ssh) } else { refusal(&said, ssh) });
        }
        Ok(_) => println!("✓ {}", tx("SSH lets you in")),
    }
    let machine = Machine::new(&MachineRule { name: name.clone(), ssh: ssh.into() }).start();
    let end = clock::mono() + 300.0; // a slow line takes its time for the program
    let (data, problem) = loop {
        std::thread::sleep(Duration::from_millis(100));
        let state = machine.link.state();
        if state.data.is_some() || state.problem != tx("connecting…") || clock::mono() > end {
            break (state.data.clone(), state.problem.clone());
        }
    };
    match data {
        Some(s) => println!("✓ {}", tf!("Connected. Agents: %d", s.agents.len())),
        None if problem == tx("Paseo is not running") => {
            println!("○ {}", tx("Paseo is not running there; its agents will appear once it is"))
        }
        // It was let in a moment ago, when it could ask the user something.
        None if problem == refusal("Permission denied", ssh) => {
            return failed(tx("SSH asks for something each time, like the passphrase of your key. Add the key to your ssh-agent: ssh-add"));
        }
        None if problem == tx("connecting…") => return failed(tx("it took too long to answer")),
        None => return failed(&problem),
    }
    let place = FILE.display().to_string();
    let write = || -> io::Result<()> {
        std::fs::create_dir_all(FILE.parent().unwrap_or(&FILE))?;
        std::fs::File::options().append(true).create(true).open(&*FILE)?.write_all(addition.as_bytes())
    };
    if let Err(e) = write() {
        eprintln!("{}", tf!("Could not write %s: %s", place, reason(&e)));
        return 1;
    }
    println!("✓ {}", tf!("Added as '%s' to %s", &name, place));
    println!("{}", tx("Open whodo to see it. One that is already open shows it in a moment."));
    0
}

#[cfg(test)]
mod tests;
