//! Other computers, each watched over one SSH connection that comes back by itself.
//!
//! whodo brings itself: the first time it puts a small program into a folder over there, which later connections find again.
//! Then `far` runs on that side.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{ChildStdin, Command};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::act::{Outcome, Place};
use crate::config::{MachineRule, Rules, rules};
use crate::lang::{lang, tx};
use crate::model::{Agent, Cut, Group, MachineLook, Other, Problem, Snapshot, View, sum};
use crate::run::quoted;
use crate::screen::EVERY;
use crate::words::plainly;
use crate::{clock, json as records, tf};

mod gate;
mod helper;
pub mod setup;
mod ssh;

pub use helper::PROGRAM;
use ssh::For;
pub use ssh::{ASKED, refuse};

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
    problem: Option<Problem>,
    /// Not over a connection that the user shares: that one may hang on a line that is dead.
    alone: bool,
    /// It was given up before it said a word.
    unanswered: bool,
    rows: IndexMap<String, Map<String, Value>>,
    limits: Value,
    /// Who is at work there, in words that only the far end reads: it gets them back when it begins anew.
    going: Value,
    /// `Snapshot::ahead` of what arrives, and the same to the second when the last look came.
    ahead: i64,
    lead: i64,
    /// What the thread that writes to ssh takes; it may wait for a slow line, nobody else does.
    pipe: Option<mpsc::SyncSender<Letter>>,
    /// Orders without an answer yet.
    orders: HashMap<u64, mpsc::Sender<Value>>,
    count: u64,
    /// ssh, while it runs.
    process: Option<u32>,
    /// What it prints into. A connection that the user shares has these ends, too, and keeps them when this ssh is long gone.
    ends: Vec<UnixStream>,
    /// Try again now: by itself, or because the user wants it.
    retry: bool,
    by_hand: bool,
}

/// The connection to a machine. Clones share it.
#[derive(Clone)]
pub struct Link {
    ssh: String,
    /// The user wants nothing done there.
    only_watches: bool,
    state: Arc<(Mutex<State>, Condvar)>,
}

/// Why a line from the far end cannot be used.
#[derive(Debug)]
struct Unknown;

/// What a line from there was.
#[derive(Debug)]
enum Heard {
    /// It took as good as no work.
    Little,
    Look,
    /// A problem that ends the connection.
    End(Problem),
}

impl Link {
    fn new(rule: &MachineRule) -> Link {
        let state = State { problem: Some(Problem::Connecting), limits: json!([]), ..State::default() };
        Link { ssh: rule.ssh.clone(), only_watches: rule.watch_only, state: Arc::new((Mutex::new(state), Condvar::new())) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn start(self) {
        static AT_EXIT: std::sync::Once = std::sync::Once::new();
        // SAFETY: only notes down a function, which needs nothing that is gone by then.
        AT_EXIT.call_once(|| _ = unsafe { libc::atexit(end_all) });
        std::thread::spawn(move || {
            let mut pause = EVERY;
            loop {
                let began = clock::mono();
                {
                    let mut state = self.state();
                    (state.retry, state.by_hand) = (false, false);
                }
                let gone = |e: std::io::Error| {
                    let why = match e.kind() {
                        std::io::ErrorKind::NotFound => tx("ssh was not found. Install OpenSSH").to_owned(),
                        _ => format!("ssh: {}", crate::config::reason(&e)),
                    };
                    Problem::Gone(tx("not reachable").into(), why)
                };
                let problem = self.connect().unwrap_or_else(gone);
                if clock::mono() - began > 60.0 {
                    pause = EVERY;
                }
                let is_barred = matches!(problem, Problem::Barred(..));
                let until = clock::mono() + if is_barred { BARRED } else { pause };
                let mut state = self.state();
                state.problem = Some(problem);
                while !state.goes_on(is_barred) && clock::mono() < until {
                    // In steps: this clock goes on while the computer sleeps, the one that is waited by does not.
                    let step = Duration::from_secs_f64((until - clock::mono()).clamp(0.0, 5.0));
                    state = self.state.1.wait_timeout(state, step).unwrap_or_else(|broken| broken.into_inner()).0;
                }
                pause = if is_barred { EVERY } else { (2.0 * pause).min(60.0) };
            }
        });
    }

    /// Try again now. `by_hand`: also where only the user can have changed something.
    pub fn retry(&self, by_hand: bool) {
        let mut state = self.state();
        state.retry = true;
        state.by_hand |= by_hand;
        drop(state);
        self.state.1.notify_all();
    }

    /// What runs over there.
    fn errand() -> String {
        let offset = -clock::offset(clock::now() as i64) / 60;
        // "Today" is this user's day.
        let zone = format!("<LOC>{}{}:{:02}", if offset < 0 { "-" } else { "+" }, offset.abs() / 60, offset.abs() % 60);
        let words = ["sh", "-c", helper::START, "whodo", &helper::BUILD, lang().code(), &zone, &helper::SUMS];
        format!("exec {}", words.iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" "))
    }

    /// Hold one connection until it ends; returns why it did.
    fn connect(&self) -> io::Result<Problem> {
        let offset = clock::offset(clock::now() as i64);
        let alone = self.state().alone;
        let ((out, its_out), (err, its_err)) = (UnixStream::pair()?, UnixStream::pair()?);
        let ends = vec![out.try_clone()?, err.try_clone()?];
        let mut command = ssh::silently(&self.ssh, alone);
        command.arg(Self::errand()).stdout(OwnedFd::from(its_out)).stderr(OwnedFd::from(its_err));
        let mut ssh = {
            let mut running = running();
            let all = running.as_mut().ok_or(io::ErrorKind::Interrupted)?;
            let ssh = command.spawn()?;
            all.push(ssh.id());
            ssh
        };
        drop(command); // it has the other ends
        let errors = std::thread::spawn(move || last_words(err));
        {
            let mut state = self.state();
            state.rows.clear();
            state.pipe = ssh.stdin.take().map(writer);
            (state.process, state.ends) = (Some(ssh.id()), ends);
            (state.heard, state.ready, state.greeting, state.unanswered) = (clock::mono(), false, Greeting::None, false);
        }
        let unreadable = || Some(Problem::Gone(tx("sent data whodo cannot read").into(), String::new()));
        let (mut why, mut next) = (None, 0.0);
        let mut lines = BufReader::new(out);
        let mut line = vec![];
        loop {
            line.clear();
            match lines.by_ref().take(MOST).read_until(b'\n', &mut line) {
                Ok(n) if n as u64 == MOST => {
                    why = unreadable();
                    break;
                }
                Ok(n) if n > 0 => {}
                _ => break,
            }
            let rest = match self.hear(&line) {
                Ok(Heard::Little) if line.len() < 1000 => BRIEF,
                Ok(Heard::Little) => LEAST,
                Ok(Heard::Look) => LEAST,
                Ok(Heard::End(problem)) => {
                    why = Some(problem);
                    break;
                }
                Err(Unknown) => {
                    self.state().data = None;
                    why = unreadable();
                    break;
                }
            };
            if clock::offset(clock::now() as i64) != offset {
                break; // summer time began or ended; its "today" has to follow
            }
            std::thread::sleep(Duration::from_secs_f64((next - clock::mono()).max(0.0)));
            next = clock::mono() + rest;
        }
        let was_ready = {
            let mut state = self.state();
            (state.pipe, state.process) = (None, None);
            state.orders.clear(); // whoever waits for an answer hears that there is none
            std::mem::take(&mut state.ready)
        };
        end(ssh.id(), libc::SIGKILL);
        running().iter_mut().for_each(|all| all.retain(|known| *known != ssh.id()));
        let code = ssh.wait()?.code();
        // What it said last is there already. Whoever else has that end, like a master, may keep it for hours.
        let end = clock::mono() + 0.2;
        while !errors.is_finished() && clock::mono() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.state().turn_away();
        let said = errors.join().unwrap_or_default();
        let problem = why.unwrap_or_else(|| match code {
            Some(73 | 126) => Problem::Barred(
                tx("does not let whodo install or run its helper").into(),
                tf!("Look at the space and the rights of ~/.local/share there: ssh %s", &self.ssh),
            ),
            // What was printed at the login tells nothing about an end long after it.
            _ if was_ready => Problem::Gone(tx("not reachable").into(), String::new()),
            _ => ssh::problem(&said, &self.ssh),
        });
        let mut state = self.state();
        Ok(match problem {
            // The next one goes its own way.
            Problem::Gone(..) if state.unanswered => {
                state.alone = true;
                Problem::Gone(tx("does not answer").into(), tf!("Try it: ssh %s", &self.ssh))
            }
            // The shared connection is the only way in, for example where a login needs more than a key.
            Problem::Barred(..) if alone => {
                state.alone = false;
                problem
            }
            problem => problem,
        })
    }

    /// One line from over there; anything unknown, like a greeting of the shell, is skipped.
    fn hear(&self, line: &[u8]) -> Result<Heard, Unknown> {
        if line.iter().filter(|byte| b",[{".contains(byte)).count() > PIECES {
            return Err(Unknown); // millions of empty lists take a thousand times the memory of their line
        }
        let Some(mut message) = records::parse(line).filter(Value::is_object) else { return Ok(Heard::Little) };
        if let Some(kind) = message["far"].as_str() {
            return self.greet(kind);
        }
        let mut state = self.state();
        if let Some(number) = message["done"].as_u64() {
            if let Some(waiting) = state.orders.remove(&number) {
                let _ = waiting.send(message);
            }
            return Ok(Heard::Little);
        }
        let there = message["now"].as_i64().filter(|there| (0..1 << 40).contains(there));
        if let Some(problem) = message["problem"].as_str() {
            state.data = None;
            state.problem = Some(match problem {
                "closed" => Problem::Empty(tx("Paseo is not running").into()),
                "missing" => Problem::Empty(tx("no Claude Code, Codex, OpenCode, omp or Paseo found").into()),
                _ => Problem::Gone(tx("Paseo is not responding").into(), String::new()),
            });
        } else if let Some(look) = message.get_mut("look").and_then(Value::as_object_mut) {
            let look = std::mem::take(look);
            // A few seconds are the way from there. What was found stays until it is clearly another: times must not tremble.
            let ahead = there.map_or(0, |there| there - clock::now() as i64);
            state.lead = ahead;
            if (ahead - state.ahead).abs() > 10 {
                state.ahead = if ahead.abs() > 10 { ahead } else { 0 };
            }
            let look = state.whole(look, there.unwrap_or(clock::now() as i64)).ok_or(Unknown)?;
            if let Some(going) = message.get_mut("going").map(Value::take) {
                state.going = if weight(&going) < 1_000_000 { going } else { Value::Null };
            }
            state.data = Some(Arc::new(Snapshot { ahead: state.ahead, ..look }));
            state.at = Some(clock::mono());
            state.problem = None;
        } else {
            return Ok(Heard::Little);
        }
        (state.heard, state.ready) = (clock::mono(), true);
        // Tells the far end that someone still listens.
        state.write(b"\n".to_vec(), None);
        Ok(Heard::Look)
    }

    /// The far side tells what system it is, if it needs the program, and that it is there; each of that once.
    fn greet(&self, kind: &str) -> Result<Heard, Unknown> {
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
        } else if let Some(part) = helper::part_for(kind) {
            reply.extend(format!("{}\n", part.len()).bytes());
            reply.extend(part);
        } else {
            // As `uname` says it, and no sentence that somebody else has made up.
            let word = |word: &str| word.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).take(20).collect::<String>();
            let kind = kind.split_whitespace().take(2).map(word).collect::<Vec<_>>().join(" ");
            return Ok(Heard::End(Problem::Barred(tf!("runs %s", kind), tx("This build of whodo has no helper for that").into())));
        }
        self.state().write(reply, None);
        Ok(Heard::Little)
    }

    /// Like `act::act`, on that machine.
    pub fn act(&self, command: &[String]) -> Outcome {
        if self.only_watches {
            return Outcome::Failed;
        }
        match self.ask(json!({"command": command}), PATIENCE).map(|answer| answer["well"].as_bool()) {
            Ok(Some(true)) => Outcome::Done,
            Ok(Some(false)) => Outcome::Failed,
            Ok(None) => Outcome::Unknown,
            Err(outcome) => outcome,
        }
    }

    /// Like `act::whereabouts`, on that machine.
    pub fn whereabouts(&self, pid: i32) -> Option<Place> {
        let mut answer = self.ask(json!({"where": pid}), BEFORE_HIS_EYES).ok()?;
        let place: Place = serde_json::from_value(answer["place"].take()).ok()?;
        Some(Place { pane: plainly(&place.pane), prefix: plainly(&place.prefix), ..place })
    }

    /// Send an order and wait for its answer, for so many seconds at most, or tell what is known without one.
    fn ask(&self, mut order: Value, patience: u64) -> Result<Value, Outcome> {
        let (to, from) = mpsc::channel();
        let number = {
            let mut state = self.state();
            if !state.ready {
                return Err(Outcome::Failed); // the far end does not take orders yet
            }
            state.count += 1;
            let number = state.count;
            order["id"] = number.into();
            // By its clock. What opens a window there must not come late at all, and can be tried again.
            let (ahead, slack) = if patience < PATIENCE { (state.lead, 1) } else { (state.ahead, 15) };
            order["until"] = (clock::now() as i64 + ahead + slack + patience as i64).into();
            if !state.write(format!("{order}\n").into_bytes(), Some(clock::mono() + 10.0)) {
                return Err(Outcome::Failed);
            }
            state.orders.insert(number, to);
            number
        };
        from.recv_timeout(Duration::from_secs(patience)).map_err(|why| {
            let mut state = self.state();
            state.orders.remove(&number);
            if why == mpsc::RecvTimeoutError::Timeout && patience >= PATIENCE {
                state.hang_up(); // nothing of it may arrive later
            }
            Outcome::Unknown // it may have been carried out before the connection ended, too
        })
    }

    /// Like `act::select`, on that machine.
    pub fn select(&self, pid: i32) -> bool {
        self.ask(json!({"select": pid}), BEFORE_HIS_EYES).is_ok_and(|answer| answer["well"] == true)
    }

    /// The process of its ssh, if that runs.
    pub fn process(&self) -> Option<u32> {
        self.state().process
    }

    /// What shows the pane of a process over there in this terminal. `outer`: see `act::way_back`.
    pub fn visit(&self, pid: i32, outer: &str) -> Command {
        let pid = pid.to_string();
        let words = ["sh", "-c", helper::VISIT, "whodo", &helper::BUILD, lang().code(), &pid, &helper::SUMS, outer];
        let mut ssh = ssh::command(&self.ssh, For::Eyes, self.state().alone);
        ssh.arg(format!("exec {}", words.iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" ")));
        ssh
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
/// Lists, objects and values in it; a hundred agents take a quarter of that, too.
const PIECES: usize = 200_000;

/// Seconds between two looks that are taken from one computer at least, and after any other line. Whoever sends them faster has
/// to wait.
const LEAST: f64 = 0.5;
const BRIEF: f64 = 0.002;

/// Seconds without a word at all after which a connection is given up, and without a new one from a helper that is at work. In
/// between it may take the program, over a slow line.
const SPEECHLESS: f64 = 45.0;
const SILENT: f64 = 90.0;
const SLOW: f64 = 600.0;

/// Seconds until the next try where only the user can have changed something. A server bars whoever it has to refuse several times
/// in a few minutes, and with him everybody at the same address.
const BARRED: f64 = 900.0;

/// Seconds after which an order counts as failed; whatever paseo does over there ends sooner.
const PATIENCE: u64 = 40;
/// The same for what opens a window: later than that the user does something else, and would type into it.
const BEFORE_HIS_EYES: u64 = 6;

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

/// The ssh of every connection that is there now; None once whodo ends. Held while one is started, so that none is overlooked.
fn running() -> MutexGuard<'static, Option<Vec<u32>>> {
    static RUNNING: Mutex<Option<Vec<u32>>> = Mutex::new(Some(vec![]));
    RUNNING.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// End all of them, for whoever is at the other end may ignore that nobody listens any more. Called before whodo begins anew, and by
/// itself when it ends.
pub extern "C" fn end_all() {
    running().take().into_iter().flatten().for_each(|ssh| end(ssh, libc::SIGKILL));
}

/// The same where a signal would end whodo, as Ctrl+C does outside of the screen, which has its own way.
pub fn end_by_signal() {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    // One that was ignored from the start stays so, as with nohup, or behind `&` in a script.
    let is_heard = |signal: &i32| {
        // SAFETY: only asks, and is filled by the call before it is read.
        unsafe {
            let mut now = std::mem::zeroed::<libc::sigaction>();
            libc::sigaction(*signal, std::ptr::null(), &mut now) != 0 || now.sa_sigaction != libc::SIG_IGN
        }
    };
    let signals: Vec<i32> = [SIGINT, SIGTERM, SIGHUP].into_iter().filter(is_heard).collect();
    let Ok(mut signals) = signal_hook::iterator::Signals::new(signals) else { return };
    std::thread::spawn(move || {
        if let Some(signal) = signals.forever().next() {
            end_all();
            crate::term::abandon(128 + signal);
        }
    });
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
    /// Whether it is time for the next try, before the pause is over. Only the user can have changed something about a closed door.
    fn goes_on(&self, is_barred: bool) -> bool {
        self.by_hand || self.retry && !is_barred
    }

    /// Whether it is on its way; not if there is no connection, or one that takes nothing any more.
    fn write(&self, bytes: Vec<u8>, until: Option<f64>) -> bool {
        self.pipe.as_ref().is_some_and(|pipe| pipe.try_send(Letter { bytes, until }).is_ok())
    }

    /// Hear nothing more.
    fn turn_away(&mut self) {
        self.ends.drain(..).for_each(|end| _ = end.shutdown(Shutdown::Both));
    }

    /// End a connection that hangs; its thread makes a new one.
    fn hang_up(&mut self) {
        self.pipe = None;
        self.turn_away();
        if let Some(pid) = self.process.take() {
            self.unanswered = self.greeting == Greeting::None;
            end(pid, libc::SIGKILL); // one that was stopped would not hear anything else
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
fn last_words(mut from: impl Read) -> String {
    let (mut all, mut buffer) = (VecDeque::new(), [0; 4096]);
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
    may_be_off: bool,
    /// The far end does not send its graphs.
    history: HashMap<String, VecDeque<f64>>,
    /// When it was seen last without a problem.
    well: f64,
}

impl Machine {
    pub fn new(rule: &MachineRule) -> Machine {
        Machine { name: rule.name.clone(), link: Link::new(rule), may_be_off: rule.may_be_off, history: HashMap::new(), well: 0.0 }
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
            let patience = match state.greeting {
                _ if state.ready => SILENT,
                Greeting::None => SPEECHLESS,
                _ => SLOW,
            };
            if state.process.is_some() && now - state.heard > patience {
                state.hang_up();
            }
            (state.data.clone(), state.at.unwrap_or(f64::NEG_INFINITY), state.problem.clone())
        };
        if data.is_some() && problem.is_none() && now - at > 45.0 {
            problem = Some(Problem::Gone(tx("no response").into(), String::new())); // connected, but it stopped looking
        }
        let is_well = problem.is_none();
        if is_well {
            if now - self.well > 20.0 {
                self.history.clear(); // what was before says nothing about the time when it is back
            }
            self.well = now;
        }
        let seen = data.is_some().then(|| clock::now() - (now - at));
        let (look, then) = match data {
            Some(s) if is_well || now - at <= 90.0 => (Some(Arc::new(self.with_history(&s, is_well))), None),
            // Whoever needed the user then may still wait for him. Of the others nobody knows anything.
            Some(s) => (waiting(&s).map(Arc::new), Some(s)),
            None => (None, None),
        };
        MachineLook { name: self.name.clone(), problem, look, seen, then, may_be_off: self.may_be_off, watch_only: self.link.only_watches }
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

/// Only those who needed the user, or had asked him something, when their computer was seen last.
fn waiting(s: &Snapshot) -> Option<Snapshot> {
    let needy = s.agents.iter().filter(|a| a.group == Group::Needs && !a.closed || !a.asks.is_empty() && a.is_unseen());
    let agents: Vec<Agent> = needy.cloned().collect();
    (!agents.is_empty()).then(|| Snapshot { agents, ahead: s.ahead, ..Snapshot::default() })
}

/// One view of all machines.
pub fn merged(looks: Vec<MachineLook>) -> View {
    let mut now = Snapshot { time: clock::wall(), ..Snapshot::default() };
    let small = tx("Kernel and small jobs");
    for m in &looks {
        let Some(s) = &m.look else { continue };
        let id = |id: &str| format!("{}/{id}", m.name);
        let machine = Some(m.name.clone());
        // What was so many seconds ago when it was seen last has become older.
        let since = m.seen.filter(|_| m.problem.is_some()).map_or(0, |seen| (clock::now() - seen) as i64);
        now.agents.extend(s.agents.iter().map(|a| {
            let (lost, watch_only, quiet) = (m.problem.is_some(), m.watch_only, a.quiet + since);
            let mut a = Agent { id: id(&a.id), machine: machine.clone(), lost, watch_only, quiet, ..a.clone() };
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

#[cfg(test)]
mod tests;
