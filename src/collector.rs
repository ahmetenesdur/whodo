//! One look at this computer: its agents, what they do and need, and what else keeps it busy.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, mpsc};
use std::time::{Duration, Instant, SystemTime};

use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::costs::Costs;
use crate::direct::{self, Source, Told};
use crate::docker::{self, Engine};
use crate::json::{self, is_some, list, str_of};
use crate::lang::tx;
use crate::logs::{self, BACKGROUND, Kind, Namings, Session, Tail, child_logs, claude_asks, claude_tasks, claude_tool, is_open};
use crate::model::{Agent, Awake, Container, Cut, Group, Health, Nap, Off, Other, Provider, Request, Rest, Snapshot, Trouble, sum};
use crate::opencode::{self, Part, Window, Wish, part_of};
use crate::paths::{Folders, base_name, is_repository, settings};
use crate::sys::{self, Procs, cores, kids, tree};
use crate::text::{clip, first, joined};
use crate::words::{self, State, discreet, doing, helper, jobs, other_name, program_name, queued, tool_name};
use crate::{clock, limits, run};

static UUID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap());

/// What a program answered.
pub enum Answer {
    Said(String),
    Failed(String),
    /// There is no such program.
    Missing,
}

/// Where the facts come from; tests make them up.
pub trait World: Send {
    fn processes(&self, known: &[i32]) -> Procs;
    fn cpu_ticks(&self) -> [u64; 4];
    fn open_files(&self, pids: &[i32]) -> Vec<(i32, String)>;
    /// An environment variable of a process.
    fn variable(&self, pid: i32, name: &str) -> Option<String>;
    fn folder(&self, pid: i32) -> Option<String>;
    fn terminal(&self, pid: i32) -> Option<String>;
    fn memory_free(&self) -> Option<i64>;
    /// When the computer goes to sleep, and the processes that keep it awake. This takes a moment.
    fn rest(&self) -> Box<dyn FnOnce() -> (Rest, Vec<sys::rest::Waker>) + Send>;
    fn paseo(&self, args: &[&str]) -> Answer;
    /// What Paseo says about each of these agents.
    fn paseo_about(&self, ids: &[String]) -> Vec<Answer> {
        ids.iter().map(|id| self.paseo(&["inspect", id, "--json"])).collect()
    }
    /// What Claude Code and Codex say about their sessions.
    fn claude(&self, folder: Option<PathBuf>) -> direct::Question;
    fn codex(&self, folder: PathBuf) -> direct::Question;
    /// What the server of OpenCode says about its sessions. `folders`: its states and its settings; `known`: what it has told
    /// before.
    fn opencode(&self, server: opencode::Service, folders: [PathBuf; 2], wish: Wish, known: Arc<Vec<Value>>) -> direct::Question;
    /// omp's report about the subscriptions. It may take a while, so it is asked from a thread.
    fn usage(&self) -> Box<dyn FnOnce() -> String + Send>;
    /// The words that a process was started with.
    fn arguments(&self, pid: i32) -> Vec<String>;
    /// These processes were there at that time: from them Docker's listener knows whether it may ask anything.
    fn seen(&self, _procs: &Procs, _at: Instant) {}
    /// The containers that run now.
    fn containers(&self) -> Engine;
    /// Wait a moment until they are known.
    fn wait_for_containers(&self) {}
}

/// This computer.
pub struct Here;

impl World for Here {
    fn processes(&self, known: &[i32]) -> Procs {
        sys::processes(known)
    }
    fn cpu_ticks(&self) -> [u64; 4] {
        sys::cpu_ticks()
    }
    fn open_files(&self, pids: &[i32]) -> Vec<(i32, String)> {
        sys::open_files(pids)
    }
    fn variable(&self, pid: i32, name: &str) -> Option<String> {
        sys::variable(pid, name)
    }
    fn folder(&self, pid: i32) -> Option<String> {
        sys::folder(pid)
    }
    fn claude(&self, folder: Option<PathBuf>) -> direct::Question {
        Box::new(|| direct::ask_claude(folder))
    }
    fn codex(&self, folder: PathBuf) -> direct::Question {
        Box::new(move || direct::ask_codex(&folder))
    }
    fn opencode(&self, server: opencode::Service, folders: [PathBuf; 2], wish: Wish, known: Arc<Vec<Value>>) -> direct::Question {
        Box::new(move || sys::is_own(server.pid).then(|| opencode::ask(&server, (&folders[0], &folders[1]), &wish, &known)).flatten())
    }
    fn terminal(&self, pid: i32) -> Option<String> {
        sys::terminal(pid)
    }
    fn memory_free(&self) -> Option<i64> {
        sys::memory_free()
    }
    fn rest(&self) -> Box<dyn FnOnce() -> (Rest, Vec<sys::rest::Waker>) + Send> {
        Box::new(sys::rest)
    }
    fn paseo(&self, args: &[&str]) -> Answer {
        // This computer's Paseo, whatever else the user's shell points the command at.
        match run::run_for(20, Command::new("paseo").args(args).env_remove("PASEO_HOST")) {
            Ok(done) if done.well => Answer::Said(String::from_utf8_lossy(&done.out).into_owned()),
            Ok(done) => Answer::Failed(String::from_utf8_lossy(&[done.err, done.out].concat()).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Answer::Missing,
            Err(e) => Answer::Failed(e.to_string()),
        }
    }
    fn paseo_about(&self, ids: &[String]) -> Vec<Answer> {
        let about = |ids: &[String]| -> Vec<Answer> {
            std::thread::scope(|all| {
                let asked: Vec<_> = ids.iter().map(|id| all.spawn(|| self.paseo(&["inspect", id, "--json"]))).collect();
                asked.into_iter().map(|one| one.join().unwrap_or_else(|_| Answer::Failed(String::new()))).collect()
            })
        };
        // All others wait for this, too.
        let end = Instant::now() + Duration::from_secs(20);
        let none = |ids: &[String]| ids.iter().map(|_| Answer::Failed(String::new())).collect();
        ids.chunks(8).flat_map(|ids| if Instant::now() < end { about(ids) } else { none(ids) }).collect()
    }
    fn usage(&self) -> Box<dyn FnOnce() -> String + Send> {
        // --redact: account names never get here in full.
        Box::new(|| run::output("omp", &["usage", "--json", "--redact", "--no-extensions"]))
    }
    fn arguments(&self, pid: i32) -> Vec<String> {
        sys::arguments(pid)
    }
    fn seen(&self, procs: &Procs, at: Instant) {
        docker::seen(procs, at);
    }
    fn containers(&self) -> Engine {
        docker::engine()
    }
    fn wait_for_containers(&self) {
        docker::wait();
    }
}

/// Where the folder for temporary files is; on a Mac its name leads to the second one.
const TMP: &[&str] = if sys::MAC { &["/tmp", "/private/tmp"] } else { &["/tmp"] };

/// The app that a program in a terminal ends with, by what stands above it: the one that has its window. Empty where a server
/// keeps the terminal without one, as tmux does. None if nobody knows.
fn window_of(above: &[i32], procs: &Procs) -> Option<String> {
    const KEEP: [&str; 9] = ["tmux", "screen", "zellij", "dtach", "abduco", "shpool", "mosh-server", "wezterm-mux-server", "herdr"];
    // Elsewhere than on a Mac an app is known only by its program.
    const APPS: [(&str, &str); 22] = [
        ("alacritty", "Alacritty"),
        ("code", "VS Code"),
        ("cosmic-term", "COSMIC Terminal"),
        ("cursor", "Cursor"),
        ("foot", "foot"),
        ("ghostty", "Ghostty"),
        ("gnome-terminal-server", "GNOME Terminal"),
        ("kgx", "GNOME Console"),
        ("kitty", "kitty"),
        ("konsole", "Konsole"),
        ("ptyxis", "Ptyxis"),
        ("ptyxis-agent", "Ptyxis"),
        ("rio", "Rio"),
        ("st", "st"),
        ("terminator", "Terminator"),
        ("tilix", "Tilix"),
        ("urxvt", "urxvt"),
        ("warp-terminal", "Warp"),
        ("wezterm-gui", "WezTerm"),
        ("xfce4-terminal", "Xfce Terminal"),
        ("xterm", "xterm"),
        ("zed-editor", "Zed"),
    ];
    // An app, and what runs in it. The folders may have spaces in their names, and what lies elsewhere in an app is a tool.
    let app_of = |pid: &i32| {
        let args = procs[pid].args.as_str();
        let (before, inside) = args.split_once(".app/Contents/")?;
        let is_app = ["MacOS/", "Frameworks/", "Helpers/", "Resources/../"].iter().any(|folder| inside.starts_with(folder));
        // One may be called `Code - Insiders`, but with an option before it a command only names it.
        let named = before.contains('=') || before.split(' ').any(|word| word.starts_with('-') && word.len() > 1);
        let (_, command) = inside.split_once("MacOS/").filter(|_| is_app && !named && !before.contains(".framework/"))?;
        Some((bundle(args)?, command))
    };
    let nearest = above.iter().find_map(|pid| {
        let (args, app) = (procs[pid].args.as_str(), app_of(pid));
        let command = app.map_or(args, |(_, command)| command);
        let name = program_name(command).trim_end_matches(':').to_lowercase();
        let order = command.split(' ').nth(1);
        // Interpreters are apps too, but in other folders.
        let has_window = app.map(|(app, _)| app).filter(|(_, own)| *own && args.contains("/Applications/"));
        let known = match name.as_str() {
            name if KEEP.contains(&name) => "",
            "tern" if order == Some("daemon") => "",
            "rex" if order == Some("server") => "",
            _ if args.contains("/iTermServer") => "iTerm2",
            _ if is_ssh(args) => "", // no window on this computer is about it
            _ if args.contains("--paseo-terminal") => "Paseo",
            name => match has_window {
                Some((app, _)) => return Some(shown(app)),
                None => APPS.iter().find(|(program, _)| *program == name)?.1,
            },
        };
        Some(Some(known.to_owned()))
    });
    nearest.unwrap_or_else(|| above.iter().filter_map(app_of).rfind(|((_, own), _)| *own).and_then(|((name, _), _)| shown(name)))
}

/// What is known about a session that runs without Paseo.
#[derive(Clone, Debug, PartialEq)]
struct Alone {
    kind: Kind,
    /// The process in its terminal.
    pid: Option<i32>,
    /// Another one that works for this session only.
    server: Option<i32>,
    /// Whether these are all processes that work for it.
    all: bool,
    /// Without `pid`: the processes that may be it, or the one of its app.
    near: Vec<i32>,
    /// The app it is a chat in, if it is in no terminal.
    app: String,
    /// The process that works for this session and for others, and those at work in it, with this one.
    among: Option<(i32, Vec<Work>)>,
    /// The logs of its subagents that are at work, if nobody else tells what they do.
    below: Vec<(String, PathBuf)>,
    log: Option<PathBuf>,
    /// What its program says; omp leaves it to the log.
    state: Option<State>,
    /// A subagent is in this state.
    child: bool,
    served: Option<Served>,
}

/// What else the server of OpenCode tells about a session.
#[derive(Clone, Debug, Default, PartialEq)]
struct Served {
    /// Nobody has looked at its result yet, or nobody can tell that.
    new: bool,
    blind: bool,
    /// What it asks the user for, and the first of these in few words. Those with an id can be answered from here.
    requests: Vec<Request>,
    asks: String,
    /// The names of its subagents at work, and how many it has had.
    subagents: Vec<String>,
    all_subagents: usize,
    /// The commands that run for it. They are below the server or what keeps them, not below its window.
    commands: Vec<i32>,
    /// What may be below its window and works for others too.
    shared: Vec<i32>,
}

impl Alone {
    /// A session that has its process to itself, and only its log to tell about it.
    fn with(kind: Kind, pid: i32, log: PathBuf) -> Alone {
        let (pid, log) = (Some(pid), Some(log));
        Alone {
            kind,
            pid,
            server: None,
            all: true,
            near: vec![],
            app: String::new(),
            among: None,
            below: vec![],
            log,
            state: None,
            child: false,
            served: None,
        }
    }
}

/// What tells whose a process is, if one program works for several sessions.
#[derive(Clone, Debug, PartialEq)]
struct Work {
    id: String,
    cwd: String,
    commands: Vec<String>,
}

impl Work {
    fn of(id: &str, s: &Session) -> Work {
        let commands = s.running.values().filter(|(_, tool, _)| tool == "bash").map(|(.., text)| text.clone()).collect();
        Work { id: id.into(), cwd: s.cwd.clone(), commands }
    }
}

/// What a process of Claude Code or Codex was started with.
#[derive(Clone, Debug)]
struct Started {
    /// Somebody else tells about it: Paseo has started it, or an agent of Paseo's, or OpenCode, which has Claude Code answer for
    /// it where that is what the user subscribed to.
    apart: bool,
    set: Option<PathBuf>,
    /// In a pane of the Tern terminal, whose own chats run Codex as a server.
    tern: bool,
}

/// An agent as Paseo lists it, or a session without Paseo.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: String,
    short: String,
    status: String,
    name: String,
    cwd: String,
    provider: String,
    thinking: Option<String>,
    /// Its project in Paseo's words.
    label: String,
    /// Another agent started it, and that one reads its replies.
    worker: bool,
    /// How many agents and jobs it has started and still waits for, as Paseo counts them, and how many of them are jobs.
    awaits: i64,
    jobs: i64,
    /// It has set itself a reminder: then Paseo starts it again.
    wakes: bool,
    /// Paseo has closed it, and it still has news.
    closed: bool,
    alone: Option<Alone>,
}

/// Someone who was at work when seen last.
#[derive(Serialize, Deserialize)]
struct Going {
    name: String,
    untitled: bool,
    project: String,
    /// None for a program whose logs whodo does not know: Paseo has agents of those too.
    log: Option<(Kind, PathBuf)>,
    /// Whether it is one of Paseo's.
    paseo: bool,
    /// Its process, or that of its Paseo, and when that began, by the clock: after a restart the number may be that of another one.
    process: Option<(i32, f64)>,
    /// The end of its last turn, as `last_end` tells. If it waits for what it has started, it is still at work after that.
    ended: Option<String>,
    /// It was at work before the connection was lost, and was not seen since.
    #[serde(skip)]
    before: bool,
    /// Since when it is not listed any more.
    #[serde(skip)]
    gone: Option<f64>,
}

/// The agents that Paseo knows. The paseo command costs a third of a second of processor time, so in between, its records
/// tell what each agent does and whether there is a new one.
#[derive(Default)]
struct Paseo {
    rows: Vec<Row>,
    off: Off,
    at: Option<f64>,
    ids: HashSet<String>,
    /// Its database, open for one round. Before 0.23 there was a file for each agent.
    records: Option<rusqlite::Connection>,
    /// Whether listing all requests takes long: Paseo goes through every agent there ever was for that.
    slow: bool,
    /// The process that has all of these agents, and when that began, by the clock.
    daemon: Option<(i32, f64)>,
}

/// When Paseo told all requests last, and those of then.
#[derive(Default)]
struct Absent {
    asked: f64,
    since: HashMap<String, Listed>,
}

/// What is known about the time of a request.
#[derive(Clone, Copy, Debug, Default)]
struct Listed {
    /// When it surely was not there yet, and when it was listed first.
    absent: f64,
    seen: f64,
    /// A subagent was at work since: it may be that one's.
    shared: bool,
}

type Before = (f64, [u64; 4], HashMap<i32, (i32, f64, f64)>);
type Log = (Tail, Session);

pub struct Collector {
    world: Box<dyn World>,
    folders: Folders,
    paseo: Paseo,
    /// Set by whoever changed something in Paseo: ask it again now.
    pub look_again: Arc<AtomicBool>,
    limits: Vec<Provider>,
    asking: Option<mpsc::Receiver<String>>,
    asked: Option<f64>,
    absent: Absent,
    /// Agent -> Paseo's file about it, and when it was needed last.
    meta: HashMap<String, (PathBuf, f64)>,
    sessions: HashMap<PathBuf, Log>,
    /// Session id -> its log and when it was looked for or needed last, for those that Paseo knows only by id.
    found: HashMap<String, (Option<PathBuf>, f64)>,
    /// A provider in Paseo's settings -> the program it is, and the folder with its sessions if it has its own.
    derived: HashMap<String, (String, Option<PathBuf>)>,
    pub costs: Costs,
    /// The loads of the last minutes, and when they were needed last.
    /// The loads of agents and other programs, with when and in which look the latest one was added.
    history: HashMap<String, (VecDeque<f64>, f64, u64)>,
    looks: u64,
    owners: HashMap<String, i32>,
    held: HashMap<i32, PathBuf>,
    /// Other chats of the same process.
    chats: HashMap<i32, Vec<PathBuf>>,
    terminals: HashMap<i32, String>,
    known: HashSet<i32>,
    started: HashMap<i32, Started>,
    /// Claude Code and Codex without Paseo.
    sources: Vec<Source>,
    /// OpenCode's server, while it runs, and whether a window of OpenCode is open that this one knows nothing about.
    opencode: Option<(opencode::Service, Source)>,
    unasked: bool,
    /// Window of OpenCode -> whether its terminal shows all agents by itself, if it is one of this user's; and command below the
    /// server -> the session that it runs for.
    windows: HashMap<i32, Option<bool>>,
    commands: HashMap<i32, String>,
    owners_at: Option<f64>,
    /// Permission request -> what the log says it is about, since when.
    guessed: HashMap<String, (String, f64)>,
    /// Session of Codex -> its latest call that was seen to run.
    allowed: HashMap<String, HashSet<String>>,
    /// List of the names of Codex's sessions -> its size and when it was changed, session -> name.
    names: HashMap<PathBuf, ((u64, Option<SystemTime>), HashMap<String, String>)>,
    /// Log of a subagent -> its size and when it was changed last, whether its turn is open, and when it was needed last.
    children: HashMap<PathBuf, (u64, SystemTime, bool, f64)>,
    questions: HashMap<String, Vec<Request>>,
    questions_at: Option<f64>,
    /// For how many seconds that is good enough.
    pause: f64,
    /// Whether Paseo did not answer that time.
    unanswered: bool,
    /// Reading old logs takes a moment: 0 skips costs, 1 has the listed agents', 2 the whole day's.
    pub costed: u8,
    /// Leave out what only the screen shows and costs more: free memory, when the computer sleeps, and the subscriptions, for
    /// which omp asks the providers.
    pub frugal: bool,
    /// When the computer goes to sleep and what keeps it awake; when that was asked, and what was going on then.
    rest: (Rest, Vec<sys::rest::Waker>),
    rest_at: Option<f64>,
    resting: Option<mpsc::Receiver<(Rest, Vec<sys::rest::Waker>)>>,
    rest_of: Vec<(String, Group)>,
    /// What each agent did in the last look.
    doing: Vec<(String, Group)>,
    going: HashMap<String, Going>,
    /// Whose work was cut off, and when.
    cut: Vec<(Cut, f64)>,
    /// Which folders in /tmp have a Git repository, and when that was looked up.
    trees: RefCell<HashMap<PathBuf, (bool, f64)>>,
    /// The process of a virtual machine -> the app that it belongs to, as its row is called.
    guests: HashMap<i32, String>,
    /// Running container -> the agent that is known to have started it. The command may end long before the container does.
    begun: HashMap<String, Vec<String>>,
    /// Logs of agents and subagents, of which only the names that they gave to containers are read.
    namings: HashMap<PathBuf, Log>,
    /// The user wants to know everything anew.
    again: bool,
    before: Option<Before>,
    /// What the last round measured: the machine, and every process.
    measured: (f64, HashMap<i32, f64>),
    /// Seconds shown for ended children that the parent's counter has not collected yet.
    owed: HashMap<i32, f64>,
}

impl Default for Collector {
    fn default() -> Collector {
        Collector::new(Box::new(Here), Folders::own())
    }
}

impl Collector {
    pub fn new(world: Box<dyn World>, folders: Folders) -> Collector {
        Collector {
            world,
            folders,
            paseo: Paseo::default(),
            look_again: Arc::default(),
            limits: vec![],
            asking: None,
            asked: None,
            absent: Absent::default(),
            meta: HashMap::new(),
            sessions: HashMap::new(),
            found: HashMap::new(),
            derived: HashMap::new(),
            costs: Costs::default(),
            history: HashMap::new(),
            looks: 0,
            owners: HashMap::new(),
            held: HashMap::new(),
            chats: HashMap::new(),
            terminals: HashMap::new(),
            known: HashSet::new(),
            started: HashMap::new(),
            sources: vec![],
            opencode: None,
            unasked: false,
            windows: HashMap::new(),
            commands: HashMap::new(),
            owners_at: None,
            guessed: HashMap::new(),
            allowed: HashMap::new(),
            names: HashMap::new(),
            children: HashMap::new(),
            questions: HashMap::new(),
            questions_at: None,
            pause: 6.0,
            unanswered: false,
            costed: 0,
            frugal: false,
            rest: Default::default(),
            rest_at: None,
            resting: None,
            rest_of: vec![],
            doing: vec![],
            going: HashMap::new(),
            cut: vec![],
            trees: RefCell::default(),
            guests: HashMap::new(),
            begun: HashMap::new(),
            namings: HashMap::new(),
            again: false,
            before: None,
            measured: (0.0, HashMap::new()),
            owed: HashMap::new(),
        }
    }

    /// Set each process's CPU to its real use since the last round; returns the machine's, in percent. Both come from
    /// counters over the same interval, so the rows add up to the total.
    fn measure(&mut self, procs: &mut Procs) -> f64 {
        let (now, ticks) = (clock::mono(), self.world.cpu_ticks());
        if self.before.as_ref().is_some_and(|(at, _, _)| now - at < 0.2) {
            // The counters have hardly moved: what was measured last still holds.
            for (pid, p) in procs.iter_mut() {
                p.cpu = self.measured.1.get(pid).copied().unwrap_or(0.0);
            }
            return self.measured.0;
        }
        let total = self.compare(procs, now, ticks);
        self.measured = (total, procs.iter().map(|(pid, p)| (*pid, p.cpu)).collect());
        total
    }

    fn compare(&mut self, procs: &mut Procs, now: f64, ticks: [u64; 4]) -> f64 {
        let counters = procs.iter().map(|(pid, p)| (*pid, (p.ppid, p.spent, p.reaped))).collect();
        let Some((at, old_ticks, old)) = self.before.replace((now, ticks, counters)) else {
            // Nothing to compare with yet: the system's own recent average.
            return (sum(procs.values().map(|p| p.cpu)) / cores()).min(100.0);
        };
        // What a parent collected from a child that ended, less what earlier rounds showed for that child. When a whole
        // chain ended, its time arrives at the nearest ancestor still alive.
        let owed = std::mem::take(&mut self.owed);
        let mut shown: HashMap<i32, f64> = HashMap::new();
        for (pid, (ppid, spent, reaped)) in old.iter().filter(|(pid, _)| !procs.contains_key(*pid)) {
            let (mut up, mut left) = (*ppid, 64);
            while !procs.contains_key(&up) && left > 0 {
                let Some((above, _, _)) = old.get(&up) else { break };
                (up, left) = (*above, left - 1);
            }
            *shown.entry(up).or_default() += spent + reaped + owed.get(pid).copied().unwrap_or(0.0);
        }
        for (pid, p) in procs.iter_mut() {
            let (_, spent, reaped) = old.get(pid).copied().filter(|(_, spent, _)| *spent <= p.spent).unwrap_or_default(); // new, or its number was reused
            let shown = shown.get(pid).copied().unwrap_or(0.0);
            let extra = p.reaped - reaped - shown - owed.get(pid).copied().unwrap_or(0.0);
            if extra < 0.0 && shown != 0.0 {
                self.owed.insert(*pid, (-extra).min(shown));
            }
            p.cpu = 100.0 * (p.spent - spent + extra.max(0.0)) / (now - at).max(1e-3);
        }
        // The Mac's counters start over at 2^32; Linux's idle time can step back a little.
        let step = |i: usize| ticks[i].wrapping_sub(old_ticks[i]) & 0xffff_ffff;
        let spent: Vec<u64> = (0..4).map(step).map(|s| if s < 1 << 31 { s } else { 0 }).collect();
        100.0 * (1.0 - spent[2] as f64 / spent.iter().sum::<u64>().max(1) as f64)
    }

    /// Find out which process is which session, whenever a new one began and now and then.
    fn find_owners(&mut self, procs: &Procs) {
        static AGENT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^(?:omp\b|(\S*/)?(claude|codex)(\s|$)|\S*node\S* \S*(claude|codex)\S*(\s|$))").unwrap());
        let agents: HashSet<i32> =
            procs.iter().filter(|(_, p)| !p.args.starts_with("omp __omp") && AGENT.is_match(&p.args)).map(|(pid, _)| *pid).collect();
        // One that has just begun may have no file yet, and be over before the next look.
        let young = |pid: &i32| match self.held.get(pid) {
            Some(log) => !log.exists(),
            None => procs[pid].age < 120.0 && procs[pid].args.starts_with("omp"),
        };
        let patience = if agents.iter().any(young) { 3.0 } else { 30.0 };
        if agents.is_subset(&self.known) && self.owners_at.is_some_and(|at| clock::mono() - at <= patience) {
            return;
        }
        let mut oldest: Vec<i32> = agents.iter().copied().collect();
        oldest.sort_by(|a, b| procs[b].age.total_cmp(&procs[a].age).then(a.cmp(b)));
        let files = self.world.open_files(&oldest);
        self.owners.clear();
        // An idle agent may have no session file open, but it carries the id Paseo started it with; the oldest is the agent.
        for pid in &oldest {
            if let Some(id) = self.world.variable(*pid, "PASEO_AGENT_ID") {
                self.owners.entry(id.trim_matches('"').into()).or_insert(*pid);
            }
        }
        // omp and Codex keep a session's lock or log open.
        for (pid, path) in &files {
            if ["/session-owners/", "/sessions/", "/rollout-"].iter().any(|sign| path.contains(sign))
                && let Some(id) = UUID.find(path)
            {
                self.owners.entry(id.as_str().into()).or_insert(*pid);
            }
        }
        // Its sessions may be anywhere, but one that was given another home, as for a test, is none of this user's.
        let home = &self.folders.home;
        let ours = |pid: i32, path: &str| {
            Path::new(path).starts_with(home) || self.world.variable(pid, "HOME").is_some_and(|other| Path::new(&other) == home)
        };
        let of_omp: Vec<_> = files.into_iter().filter(|(pid, path)| procs[pid].args.starts_with("omp") && ours(*pid, path)).collect();
        let mut held = held_sessions(&self.folders, &of_omp);
        self.held = held.iter_mut().map(|(pid, logs)| (*pid, logs.remove(0))).collect();
        // One that serves an editor may have several chats at once; else what is open besides is what was left.
        static SERVES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^omp acp\b|^omp .*--mode[ =]acp\b").unwrap());
        held.retain(|pid, logs| !logs.is_empty() && SERVES.is_match(&procs[pid].args));
        self.chats = held;
        let omps = oldest.iter().filter(|pid| procs[*pid].args.starts_with("omp"));
        self.terminals = omps.filter_map(|pid| Some((*pid, self.world.terminal(*pid)?))).collect();
        self.known = agents;
        self.owners_at = Some(clock::mono());
    }

    /// The process of Paseo that has all agents: the one in its note only watches that one.
    fn daemon(&self, procs: &Procs, kids: &HashMap<i32, Vec<i32>>) -> Option<i32> {
        let note = json::parse(&fs::read(self.folders.paseo.join("paseo.pid")).ok()?)?;
        let first = i32::try_from(note["pid"].as_i64()?).ok().filter(|pid| procs.contains_key(pid))?;
        let below = kids.get(&first).and_then(|kids| kids.iter().find(|pid| procs[*pid].args.starts_with("Paseo Daemon")));
        Some(below.copied().unwrap_or(first))
    }

    /// Paseo's agents; `self.paseo.off` tells why there are none.
    fn listing(&mut self, procs: &Procs, kids: &HashMap<i32, Vec<i32>>) -> Vec<Row> {
        self.paseo.records = records(&self.folders.paseo);
        // All its agents ended with it, even if it is back before its list is asked for again. Without any process nobody knows.
        if !procs.is_empty() {
            let (before, daemon) = (self.paseo.daemon, self.daemon(procs, kids));
            // Another one may be there before it is gone, but not the one that has only just begun below it.
            let is_other = |pid: i32| daemon.is_some_and(|now| now != pid && procs[&now].ppid != pid);
            let has_ended = before.is_some_and(|(pid, _)| !procs.contains_key(&pid) || is_other(pid));
            let since = |pid: i32| before.filter(|(known, _)| *known == pid).unwrap_or_else(|| (pid, clock::now() - procs[&pid].age));
            // Its note goes a moment before it does.
            self.paseo.daemon = daemon.map(since).or(before.filter(|_| !has_ended));
            if has_ended {
                (self.paseo.rows, self.paseo.off, self.paseo.at) = (vec![], Off::Closed, None);
                return vec![];
            }
        }
        let ids = self.paseo_ids();
        let now = clock::mono();
        let patience = match self.paseo.off {
            Off::No => 30.0,
            Off::Broken => 15.0, // asking may take long, and the other agents wait for that
            // One that runs leaves this note.
            Off::Closed if !self.folders.paseo.join("paseo.pid").exists() => 30.0,
            _ => 5.0,
        };
        if self.again {
            self.questions_at = None; // what it told before may be answered
        }
        // Whether one whose turn has ended is done, or waits for what it has started, only the list tells.
        let told: Vec<(String, String)> = self.paseo.rows.iter().map(|row| (row.id.clone(), row.status.clone())).collect();
        let has_ended = told.iter().any(|(id, status)| status == "running" && str_of(&self.meta_of(id), "lastStatus") == "idle");
        let patience = if has_ended { 10.0_f64.min(patience) } else { patience };
        // Whether somebody is still there after the connection was lost.
        let patience = if self.going.values().any(|work| work.before && work.gone.is_some()) { 5.0 } else { patience };
        let mut is_new = false;
        if self.again || self.paseo.at.is_none_or(|at| now - at > patience) || !ids.is_subset(&self.paseo.ids) {
            let found = self.ask_listing();
            (self.paseo.at, self.paseo.ids) = (Some(clock::mono()), ids);
            match found {
                Ok((rows, off)) => (self.paseo.rows, self.paseo.off, is_new) = (rows, off, true),
                Err(_) => self.paseo.off = Off::Broken, // those it told last go on with what its records say
            }
        }
        let (mut rows, mut closed) = (self.paseo.rows.clone(), 0);
        rows.retain_mut(|row| {
            if is_new && row.status != "closed" {
                return true;
            }
            let meta = self.meta_of(&row.id);
            let status = str_of(&meta, "lastStatus");
            if !status.is_empty() {
                row.status = status.into();
            }
            if row.status == "closed" {
                let Some(status) = self.news(row, &meta) else { return false };
                (row.status, row.awaits, row.closed) = (status.into(), 0, true);
                closed += 1;
            }
            !is_some(&meta["archivedAt"]) && closed <= 40
        });
        if is_new {
            // The other closed ones have nothing to say any more.
            self.paseo.rows.retain(|row| row.status != "closed" || rows.iter().any(|kept| kept.id == row.id));
        }
        rows
    }

    fn ask_listing(&self) -> Result<(Vec<Row>, Off), Trouble> {
        let said = match self.world.paseo(&["ls", "--json"]) {
            Answer::Said(said) => said,
            Answer::Missing => return Ok((vec![], Off::Missing)),
            Answer::Failed(why) if why.contains("DAEMON_NOT_RUNNING") => return Ok((vec![], Off::Closed)),
            Answer::Failed(_) => return Err(Trouble::Broken),
        };
        let whole = |a: &Value| !str_of(a, "id").is_empty() && !str_of(a, "status").is_empty();
        let all = json::parse(said.as_bytes()).filter(|all| all.is_array() && list(all).all(whole)).ok_or(Trouble::Broken)?;
        let (mut closed, all): (Vec<&Value>, Vec<&Value>) = list(&all).partition(|a| a["status"] == "closed");
        // Those of the last days may have news. What another agent has started, that one reads.
        let now = clock::now(); // once: by a clock that goes on, two of the same second have no order, and that ends the program
        let since = |a: &Value| json::stamp(a, "updatedAt").map_or(0.0, |at| now - clock::moment(at) as f64);
        closed.retain(|a| since(a) < NEWS && !is_some(&a["labels"]["paseo.parent-agent-id"]));
        closed.sort_by(|a, b| since(a).total_cmp(&since(b)));
        let is_there = |id: &Value| is_some(id) && all.iter().any(|a| a["id"] == *id);
        // A pull request that an agent watches counts as well, for days. But the agent is done, and Paseo wakes it up.
        let watched = fs::read(self.folders.paseo.join("change-request-watches.json")).ok().and_then(|text| json::parse(&text));
        let watchers: Vec<&Value> = watched.iter().flat_map(list).flat_map(|pull| list(&pull["watchers"])).collect();
        let watches = |a: &Value| watchers.iter().filter(|watcher| watcher["agentId"] == a["id"]).count() as i64;
        let row = |a: &&Value| {
            let text = |key: &str| json::text(&a[key]);
            let or = |text: String, other: &str| if text.is_empty() { other.to_owned() } else { text };
            Row {
                id: text("id"),
                short: or(text("shortId"), crate::text::first(&text("id"), 7)),
                status: text("status"),
                name: text("name"),
                cwd: match text("cwd").strip_prefix("~/") {
                    Some(rest) => self.folders.home.join(rest).to_string_lossy().into_owned(),
                    None => text("cwd"),
                },
                provider: text("provider"),
                thinking: Some(text("thinking")).filter(|t| !t.is_empty()),
                label: json::text(&a["labels"]["project"]),
                worker: is_there(&a["labels"]["paseo.parent-agent-id"]),
                awaits: (a["waitingOn"].as_i64().unwrap_or(0) - watches(a)).max(0),
                jobs: {
                    let work = &a["backgroundWork"];
                    (work["runningCount"].as_i64().or(work["count"].as_i64()).unwrap_or(0) - watches(a)).max(0)
                },
                wakes: is_some(&a["backgroundWork"]["heartbeatCount"]),
                closed: false,
                alone: None,
            }
        };
        Ok((all.iter().chain(&closed).map(row).collect(), Off::No))
    }

    /// The agents that Paseo has a record of, without those that it has closed: one that goes on then is as new as any.
    fn paseo_ids(&mut self) -> HashSet<String> {
        if let Some(db) = &self.paseo.records {
            let read = || -> rusqlite::Result<(HashSet<String>, i64)> {
                let mut all = db.prepare("select id from agents where archived_at is null and last_status is not 'closed'")?;
                let ids = all.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
                Ok((ids, db.query_row("select count(*) from agents", [], |row| row.get(0))?))
            };
            // While it cannot be read, nothing is new.
            let Ok((ids, count)) = read() else { return HashSet::new() };
            self.paseo.slow |= count > 500;
            return ids;
        }
        let folders = crate::paths::entries(self.folders.paseo.join("agents"));
        let files = folders.iter().flat_map(crate::paths::entries);
        files.filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned())).collect()
    }

    /// What Paseo keeps about an agent, or nothing.
    fn meta_of(&mut self, id: &str) -> Value {
        if let Some(db) = &self.paseo.records {
            let record = db.query_row("select record_json from agents where id = ?1", [id], |row| row.get::<_, String>(0));
            return record.ok().and_then(|text| json::parse(text.as_bytes())).unwrap_or_default();
        }
        if !self.meta.contains_key(id) && !id.contains('/') {
            let name = format!("{id}.json");
            let folders = crate::paths::entries(self.folders.paseo.join("agents"));
            if let Some(path) = folders.into_iter().map(|folder| folder.join(&name)).find(|path| path.is_file()) {
                self.meta.insert(id.into(), (path, 0.0));
            }
        }
        // While it is being rewritten there is nothing; the next round has it.
        let Some((path, used)) = self.meta.get_mut(id) else { return Value::Null };
        *used = clock::mono();
        fs::read(path).ok().and_then(|text| json::parse(&text)).unwrap_or_default()
    }

    /// Where the log of a session is, and of which kind it is.
    fn log_of(&mut self, provider: &str, handle: &str) -> Option<(Kind, PathBuf)> {
        if handle.ends_with(".jsonl") {
            return Some((Kind::Omp, handle.into()));
        }
        let (provider, folder) = self.derived.get(provider).cloned().unwrap_or_else(|| (provider.into(), None));
        if provider == "opencode" {
            return Some((Kind::OpenCode, told_by_opencode(handle)));
        }
        let kind = match provider.as_str() {
            "claude" => Kind::Claude,
            "codex" => Kind::Codex,
            _ => return None,
        };
        if !UUID.find(handle).is_some_and(|m| m.as_str() == handle) {
            return None;
        }
        if let Some((path, at)) = self.found.get_mut(handle).filter(|(path, at)| path.is_some() || clock::mono() - *at <= 10.0) {
            if path.is_some() {
                *at = clock::mono();
            }
            return Some((kind, path.clone()?));
        }
        let path = if kind == Kind::Claude {
            log_in(folder.as_ref().unwrap_or(&self.folders.claude), handle)
        } else {
            let end = format!("{handle}.jsonl");
            let within = |folders: Vec<PathBuf>| folders.iter().flat_map(crate::paths::entries).collect::<Vec<_>>();
            let days = within(within(crate::paths::entries(folder.as_ref().unwrap_or(&self.folders.codex).join("sessions"))));
            // The latest day first: a session that is listed is seldom old.
            days.iter().rev().flat_map(crate::paths::entries).find(|path| {
                path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("rollout-") && name.ends_with(&end))
            })
        };
        self.found.insert(handle.into(), (path.clone(), clock::mono()));
        Some((kind, path?))
    }

    /// The program that a provider of Paseo runs: `claude` for a second account of Claude Code, whatever the user calls it.
    fn base_of<'a>(&'a self, provider: &'a str) -> &'a str {
        self.derived.get(provider).map_or(provider, |(base, _)| base)
    }

    /// The log of a session, read up to now. It is taken out of the kept ones; `keep` puts it back.
    fn session(&mut self, provider: &str, handle: &str) -> Option<Log> {
        let (kind, path) = self.log_of(provider, handle)?;
        let log = self.session_at(kind, path);
        if log.is_none() {
            self.found.remove(handle); // it may have moved
        }
        log
    }

    fn session_at(&mut self, kind: Kind, path: PathBuf) -> Option<Log> {
        if kind == Kind::OpenCode {
            let (mut tail, session) = self.sessions.remove(&path)?; // its server has told all of it
            tail.used = clock::mono();
            return Some((tail, session));
        }
        let (mut tail, mut session) = self.sessions.remove(&path).unwrap_or_else(|| (Tail::new(path), Session::new(kind)));
        match tail.update(&mut session) {
            Ok(()) => {
                if kind == Kind::Claude {
                    claude_tasks(&mut session, &tail.path);
                }
                Some((tail, session))
            }
            Err(e) if kind == Kind::Omp && e.kind() == std::io::ErrorKind::NotFound => {
                let (words, at) = first_words(&self.folders, &tail.path)?;
                Some((tail, crate::logs::begun(&words, at)))
            }
            Err(_) => None,
        }
    }

    fn keep(&mut self, (tail, session): Log) {
        self.sessions.insert(tail.path.clone(), (tail, session));
    }

    /// omp sessions that run without Paseo, in a terminal or an editor. `sessions`: ids that Paseo knows.
    fn alone(&mut self, procs: &Procs, sessions: &HashSet<String>) -> Vec<Row> {
        static INSIDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"--extension \S*paseo").unwrap());
        let mut held = self.held.clone();
        held.extend(noted_sessions(&self.folders, &self.terminals, procs).into_iter().filter(|(pid, _)| !self.chats.contains_key(pid)));
        let chats = self.chats.iter().flat_map(|(pid, logs)| logs.iter().map(|log| (*pid, log.clone())));
        let mut held: Vec<(i32, PathBuf)> = held.into_iter().chain(chats).filter(|(pid, _)| procs.contains_key(pid)).collect();
        held.sort_by(|a, b| procs[&b.0].age.total_cmp(&procs[&a.0].age).then(a.0.cmp(&b.0)));
        let mut rows = vec![];
        for (pid, path) in held {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let Some(id) = UUID.find_iter(&name).last().map(|m| m.as_str().to_owned()) else { continue };
            if sessions.contains(&id) || INSIDE.is_match(&procs[&pid].args) {
                continue;
            }
            let Some(mut log) = self.session_at(Kind::Omp, path.clone()) else { continue };
            // It goes on with what was cut off, but only in the session that it was started for.
            let restored = procs[&pid].args.split_once(" --restore ").and_then(|(_, rest)| rest.split_once(".jsonl"));
            if restored.is_some_and(|(path, _)| path.contains(&id)) {
                log.1.goes_on();
            }
            let s = &log.1;
            if !s.task.is_empty() {
                static WITHOUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^omp acp\b|^omp .*--mode[ =](?:rpc|acp)\b").unwrap());
                let several = self.chats.contains_key(&pid);
                let mut about = Alone::with(Kind::Omp, pid, path);
                if several {
                    about = Alone { pid: None, near: vec![pid], all: false, ..about };
                }
                // Its window is that of an app or an editor. Those in Tern are gone to by their pane.
                if WITHOUT.is_match(&procs[&pid].args) && self.world.variable(pid, "TERN_PANE").is_none() {
                    about.app = app_around(pid, procs);
                }
                let folder = if s.cwd.is_empty() { self.world.folder(pid).unwrap_or_default() } else { String::new() };
                rows.push(self.row_alone(id, s, "", &folder, about));
            }
            self.keep(log);
        }
        rows
    }

    /// `name`, `cwd`: what its program says, which counts more than the log.
    fn row_alone(&self, id: String, s: &Session, name: &str, cwd: &str, alone: Alone) -> Row {
        let or = |texts: &[&str]| texts.iter().find(|text| !text.is_empty()).unwrap_or(&"").to_string();
        Row {
            short: id[id.char_indices().rev().nth(6).map_or(0, |(at, _)| at)..].into(),
            id,
            status: "running".into(),
            name: or(&[name, &s.title, &clip(&s.task, 57), tx("New session")]),
            cwd: or(&[cwd, &s.cwd, &self.folders.home.to_string_lossy()]),
            provider: s.model.clone(),
            thinking: Some(s.thinking.clone()).filter(|t| !t.is_empty()),
            label: String::new(),
            worker: s.child,
            awaits: 0,
            jobs: 0,
            wakes: false,
            closed: false,
            alone: Some(alone),
        }
    }

    /// Sessions of Claude Code and Codex that run without Paseo. `sessions`: ids that Paseo knows.
    fn direct(&mut self, procs: &Procs, sessions: &HashSet<String>) -> Vec<Row> {
        let mut running: Vec<(i32, Kind)> = procs.iter().filter_map(|(pid, p)| Some((*pid, program(&p.args)?))).collect();
        // Apps bring a Claude Code of their own, wherever it lies and whatever it is called; its note tells.
        let usual = Some(self.folders.claude.clone()).filter(|folder| *folder != self.folders.home.join(".claude"));
        for source in [None, usual.clone()].map(|set| Source::new(Kind::Claude, set, &self.folders.home)) {
            let noted = source.noted().into_iter().filter(|pid| procs.contains_key(pid) && !running.iter().any(|(known, _)| known == pid));
            let noted: Vec<(i32, Kind)> = noted.map(|pid| (pid, Kind::Claude)).collect();
            running.extend(noted);
        }
        self.started.retain(|pid, _| running.iter().any(|(known, _)| known == pid));
        for (pid, kind) in &running {
            if self.started.contains_key(pid) || self.world.folder(*pid).is_none() {
                continue; // known, or another user's
            }
            let folder = if *kind == Kind::Claude { "CLAUDE_CONFIG_DIR" } else { "CODEX_HOME" };
            let set = self.world.variable(*pid, folder).map(PathBuf::from).filter(|path| path.is_absolute());
            let tern = self.world.variable(*pid, "TERN_PANE").is_some();
            let of_opencode = || self.world.variable(*pid, "CLAUDE_CODE_ENTRYPOINT").is_some_and(|entry| entry == "opencode");
            let apart = self.world.variable(*pid, "PASEO_AGENT_ID").is_some() || *kind == Kind::Claude && of_opencode();
            self.started.insert(*pid, Started { apart, set, tern });
        }
        let own: Vec<(i32, Kind)> = running.into_iter().filter(|(pid, _)| self.started.get(pid).is_some_and(|s| !s.apart)).collect();
        let wanted: Vec<(Kind, Option<PathBuf>)> = own.iter().map(|(pid, kind)| (*kind, self.started[pid].set.clone())).collect();
        let runs = |source: &Source| wanted.iter().any(|(kind, set)| (*kind, set) == (source.kind, &source.set));
        self.sources.retain(|source| runs(source) || source.has_background());
        for (kind, set) in wanted.iter().cloned().chain([(Kind::Claude, None), (Kind::Claude, usual)]) {
            if !self.sources.iter().any(|source| (source.kind, &source.set) == (kind, &set)) {
                let source = Source::new(kind, set, &self.folders.home);
                if runs(&source) || source.has_background() {
                    self.sources.push(source);
                }
            }
        }
        let mut told: Vec<(Told, Option<PathBuf>)> = vec![]; // and the folder its program was given
        for source in &mut self.sources {
            let running = runs(source);
            source.ask(running, |source| match source.kind {
                Kind::Claude => self.world.claude(source.set.clone()),
                _ => self.world.codex(source.folder.clone()),
            });
        }
        let end = Instant::now() + Duration::from_millis(700); // for all together
        for source in &mut self.sources {
            source.listen(end);
            for mut session in source.sessions() {
                // Claude Code also names those that others started, and until it is asked again, those that have ended.
                let apart = session.pid.and_then(|pid| self.started.get(&pid)).is_some_and(|s| s.apart);
                let over = !procs.is_empty() && session.pid.is_some_and(|pid| !procs.contains_key(&pid));
                if apart || over || sessions.contains(&session.id) || told.iter().any(|(known, _)| known.id == session.id) {
                    continue;
                }
                if session.kind == Kind::Claude {
                    session.log = claude_log(&mut self.found, &source.folder, &session.id);
                }
                told.push((session, source.set.clone()));
            }
        }

        // Which process has which session of Codex: they keep a lock or the log open.
        let codex: Vec<i32> = own.iter().filter(|(_, kind)| *kind == Kind::Codex).map(|(pid, _)| *pid).collect();
        let (mut holder, mut alone): (HashMap<String, i32>, HashMap<i32, Vec<PathBuf>>) = Default::default();
        for (pid, path) in self.world.open_files(&codex) {
            let log = path.contains("/rollout-") && path.ends_with(".jsonl");
            let Some(id) = UUID.find(&path).filter(|_| log || path.contains("/thread-writer-locks/")) else { continue };
            holder.insert(id.as_str().into(), pid);
            // The usual server can be asked; any other cannot, and keeps the logs of its open chats open.
            if log && (!is_server(&procs[&pid].args) || serves_an_app(&procs[&pid].args)) {
                alone.entry(pid).or_default().push(path.into());
            }
        }
        let mut served: HashMap<i32, usize> = HashMap::new();
        told.iter().filter_map(|(session, _)| holder.get(&session.id)).for_each(|pid| *served.entry(*pid).or_default() += 1);
        // The windows of sessions that a server has; npm's `codex` starts the real one.
        let windows: Vec<(i32, String, &Option<PathBuf>)> = codex
            .iter()
            .filter(|pid| !alone.contains_key(pid) && !is_server(&procs[*pid].args) && !codex.contains(&procs[*pid].ppid))
            .filter_map(|pid| Some((*pid, self.world.folder(*pid)?, &self.started[pid].set)))
            .collect();

        // How many sessions a folder has: with two, nobody knows which window is whose.
        let mut there: HashMap<(String, Option<PathBuf>), usize> = HashMap::new();
        let of_codex = told.iter().filter(|(session, _)| session.kind == Kind::Codex);
        of_codex.for_each(|(session, set)| *there.entry((session.cwd.clone(), set.clone())).or_default() += 1);
        // Which session is in which window, before the logs are read.
        let near = |session: &Told, set: &Option<PathBuf>| -> Vec<i32> {
            windows.iter().filter(|(_, folder, of)| *folder == session.cwd && *of == set).map(|(pid, ..)| *pid).collect()
        };
        let told: Vec<(Told, Option<i32>, Vec<i32>)> = told
            .into_iter()
            .map(|(session, set)| {
                if session.kind != Kind::Codex {
                    let pid = session.pid.filter(|pid| procs.contains_key(pid));
                    return (session, pid, vec![]);
                }
                let near = near(&session, &set);
                let only = near.len() == 1 && there[&(session.cwd.clone(), set)] == 1;
                (session, near.first().copied().filter(|_| only), near)
            })
            .collect();

        let mut rows = vec![];
        for (session, pid, near) in told {
            let (mut server, mut all) = (None, pid.is_some());
            if session.kind == Kind::Codex {
                server = holder.get(&session.id).copied().filter(|server| served[server] == 1);
                all = server.is_some();
            }
            let log = session.log.clone().and_then(|path| self.session_at(session.kind, path));
            let none = Session::new(session.kind);
            let s = log.as_ref().map_or(&none, |(_, s)| s);
            let wants = matches!(session.state, State::Permission | State::Question | State::Blocked | State::Failed);
            if wants || !s.task.is_empty() || !session.name.is_empty() {
                // Only what an app or an editor starts is told so.
                let entry = pid.filter(|_| session.kind == Kind::Claude).and_then(|pid| self.world.variable(pid, "CLAUDE_CODE_ENTRYPOINT"));
                let app = pid.filter(|_| entry.is_some_and(|entry| entry != "cli")).map(|pid| app_around(pid, procs)).unwrap_or_default();
                let (among, state) = (None, Some(session.state));
                let (below, child, served) = (vec![], session.child, None);
                let about = Alone { kind: session.kind, pid, server, all, near, app, among, below, log: session.log, state, child, served };
                rows.push(self.row_alone(session.id, s, &session.name, &session.cwd, about));
            }
            log.into_iter().for_each(|log| self.keep(log));
        }
        for (pid, mut paths) in alone {
            paths.sort();
            let began = clock::now() - procs[&pid].age;
            // A chat in Tern has a server to itself, like a window in a terminal.
            let of_app = is_server(&procs[&pid].args) && !self.started[&pid].tern;
            let (mut chats, mut below): (Vec<(String, Log)>, Vec<(String, Log)>) = Default::default();
            for path in paths.into_iter().rev() {
                let Some(id) = path.file_name().and_then(|name| UUID.find_iter(name.to_str()?).last()).map(|id| id.as_str().to_owned())
                else {
                    continue;
                };
                let known = sessions.contains(&id) || rows.iter().any(|row| row.id == id);
                let mut log = if known { None } else { self.session_at(Kind::Codex, path) };
                // It was opened again, and goes on with nothing by itself.
                let is_old = |s: &Session| s.when.as_deref().is_some_and(|when| clock::moment(when) as f64 + 1.5 < began);
                if let Some((_, s)) = log.as_mut().filter(|(_, s)| !s.turn_over && !s.task.is_empty() && is_old(s)) {
                    s.cut_off();
                }
                match log {
                    Some(log) if log.1.child => below.push((id, log)), // a subagent's
                    Some(log) => chats.push((id, log)),
                    None if of_app => continue,
                    None => break,
                }
                if !of_app && !chats.is_empty() {
                    break; // the latest is the one that is shown there
                }
            }
            let app = if of_app { app_around(pid, procs) } else { String::new() };
            let at_work: Vec<Work> =
                chats.iter().chain(&below).filter(|(_, log)| !log.1.turn_over).map(|(id, log)| Work::of(id, &log.1)).collect();
            // What a subagent asks, it asks in the window of the first one above it.
            let above = |id: &str| below.iter().find(|(other, _)| other == id).map(|(_, log)| log.1.parent.clone());
            let first = |id: &str| std::iter::successors(Some(id.to_owned()), |id| above(id)).take(16).last().unwrap_or_default();
            // Without a parent that is known it is one of the same folder, or of the latest.
            let first = |id: &str, log: &Log| {
                let near = || chats.iter().find(|(_, chat)| chat.1.cwd == log.1.cwd).or(chats.first());
                Some(first(id))
                    .filter(|first| chats.iter().any(|(id, _)| id == first))
                    .or_else(|| Some(near()?.0.clone()))
                    .unwrap_or_default()
            };
            let owners: Vec<(String, String, PathBuf)> = below
                .iter()
                .filter(|(_, log)| !log.1.turn_over)
                .map(|(id, log)| (first(id, log), id.clone(), log.0.path.clone()))
                .collect();
            below.into_iter().for_each(|(_, log)| self.keep(log));
            let only = chats.len() == 1;
            for (id, log) in chats {
                if !log.1.task.is_empty() {
                    let path = log.0.path.clone();
                    let name = self.name_in(&path, &id);
                    let mut about = Alone::with(Kind::Codex, pid, path);
                    about.among = (at_work.len() > 1 || !only).then(|| (pid, at_work.clone()));
                    about.below =
                        owners.iter().filter(|(first, ..)| *first == id).map(|(_, child, path)| (child.clone(), path.clone())).collect();
                    if of_app {
                        about = Alone { pid: None, server: only.then_some(pid), all: only, near: vec![pid], app: app.clone(), ..about };
                    }
                    rows.push(self.row_alone(id, &log.1, &name, "", about));
                }
                self.keep(log);
            }
        }
        rows
    }

    /// Sessions of OpenCode that run without Paseo. `sessions`: ids that Paseo knows; what the server says about those is kept.
    fn opencode(&mut self, procs: &Procs, kids: &HashMap<i32, Vec<i32>>, sessions: &HashSet<String>) -> Vec<Row> {
        let parts: Vec<(i32, Part)> = procs.iter().filter_map(|(pid, p)| Some((*pid, part_of(&p.args)?))).collect();
        self.windows.retain(|pid, _| procs.contains_key(pid));
        self.commands.retain(|pid, _| procs.contains_key(pid));
        self.unasked = false;
        if parts.is_empty() {
            self.opencode = None;
            return vec![];
        }
        let states = &self.folders.opencode;
        for (pid, _) in parts.iter().filter(|(_, part)| matches!(part, Part::Window { .. })) {
            let variable = |name: &str| self.world.variable(*pid, name);
            let state = |name: &str, below: &str| Some(PathBuf::from(variable(name)?).join(below));
            // One that was given another folder for its states has another server.
            let its = || state("XDG_STATE_HOME", "opencode").or_else(|| state("HOME", ".local/state/opencode"));
            let is_herd = || variable("HERDR_ENV").is_some_and(|set| set == "1") || variable("HC_TERMINAL_ID").is_some();
            let about = || its().is_none_or(|folder| folder == *states).then(is_herd);
            self.windows.entry(*pid).or_insert_with(about);
        }
        let now = clock::now();
        let window = |(pid, part): &(i32, Part)| {
            let (Part::Window { several }, herd) = (*part, (*self.windows.get(pid)?)?) else { return None };
            let (folder, p) = (self.world.folder(*pid)?, &procs[pid]);
            let session = opencode::session_in(&p.args).map(str::to_owned);
            Some(Window { pid: *pid, folder, since: (now - p.age - 1.0) * 1000.0, several, herd, session })
        };
        let (own, windows): (Vec<_>, Vec<_>) = parts.iter().filter_map(window).partition(|window| {
            // It has a server to itself, or was told of one, which may be anywhere.
            let below = kids.get(&window.pid).into_iter().flatten().filter_map(|pid| procs.get(pid));
            procs[&window.pid].args.contains(" --server") || below.into_iter().any(|p| p.args.contains(" serve --stdio"))
        });
        let service = opencode::service(states).filter(|service| parts.contains(&(service.pid, Part::Server)));
        // One that has just begun may still start the server.
        let unasked = own.iter().chain(windows.iter().filter(|_| service.is_none()));
        self.unasked = unasked.into_iter().any(|window| procs[&window.pid].age > 10.0);
        let Some(service) = service else {
            self.opencode = None;
            return vec![];
        };
        let app = parts.iter().find(|(_, part)| *part == Part::App).map(|(pid, _)| *pid);
        let named = sessions.iter().filter(|id| id.starts_with("ses_")).cloned().collect();
        let folders = [states.clone(), self.folders.opencode_config.clone()];
        // What another server has told no longer holds.
        let source = match self.opencode.take().filter(|(known, _)| *known == service) {
            Some((_, source)) => source,
            None => Source::new(Kind::OpenCode, Some(states.clone()), &self.folders.home),
        };
        let (_, source) = self.opencode.insert((service.clone(), source));
        if self.again {
            source.hurry();
        }
        let open: Vec<i32> = windows.iter().map(|window| window.pid).collect();
        let wish = Wish { windows, app: app.is_some(), named };
        source.ask(true, |source| self.world.opencode(service.clone(), folders, wish, source.said.clone()));
        source.listen(Instant::now() + Duration::from_millis(700));
        let (said, heard) = (source.said.clone(), source.is_heard());

        let mut told: Vec<(logs::opencode::Told, Vec<i32>)> = vec![];
        for d in said.iter() {
            let one = logs::opencode::told(d);
            if sessions.contains(&one.ids[0]) {
                let path = told_by_opencode(&one.ids[0]);
                self.sessions.insert(path.clone(), (Tail::new(path), one.session));
                continue;
            }
            let shows_it = |pid: &&i32| list(&d["windows"]).any(|shown| *shown == **pid);
            let near = open.iter().filter(shows_it).copied().collect();
            told.push((one, near));
        }
        // The commands of all sessions are below the server, or below what keeps them.
        let keepers = parts.iter().filter(|(_, part)| *part == Part::Keeper).map(|(pid, _)| *pid);
        let shared: Vec<i32> = keepers.chain([service.pid]).collect();
        for pid in shared.iter().flat_map(|pid| kids.get(pid).into_iter().flatten()).filter(|pid| part_of(&procs[*pid].args).is_none()) {
            if self.commands.contains_key(pid) {
                continue;
            }
            // A Mac does not tell the variables of its own programs, like the shell.
            let named = self.world.variable(*pid, "OPENCODE_SESSION_ID");
            let is_its = |one: &logs::opencode::Told| match &named {
                Some(id) => one.ids.contains(id),
                None => one.processes.contains(pid) || one.commands.iter().any(|command| is_said(&procs[pid].args, command)),
            };
            let mut its = told.iter().filter(|(one, _)| is_its(one));
            if let (Some((one, _)), None) = (its.next(), its.next()) {
                self.commands.insert(*pid, one.ids[0].clone());
            }
        }
        // A single one has the server to itself, unless a command runs there for another one.
        let only = told.len() == 1 && !told[0].0.others && self.commands.values().all(|of| *of == told[0].0.ids[0]);
        let several: Vec<i32> = told.iter().flat_map(|(_, near)| near).copied().collect();
        let mut rows = vec![];
        for (mut one, near) in told {
            let id = one.ids[0].clone();
            if !heard {
                one.state = State::Unknown;
            }
            if one.state == State::Unknown {
                one.requests.clear(); // nobody may allow what may no longer be asked
            }
            let log = told_by_opencode(&id);
            let mut commands: Vec<i32> = self.commands.iter().filter(|(_, of)| **of == id).map(|(pid, _)| *pid).collect();
            commands.sort();
            // A window for a single session does not tell that somebody has looked at it.
            let is_mini = near.iter().any(|pid| parts.contains(&(*pid, Part::Window { several: false })));
            let seen = one.seen.filter(|seen| *seen || !is_mini);
            let is_alone = near.len() == 1 && several.iter().filter(|pid| **pid == near[0]).count() == 1;
            let shown = near.is_empty().then_some(app).flatten();
            let about = Alone {
                kind: Kind::OpenCode,
                pid: near.first().copied().filter(|_| is_alone),
                server: only.then_some(service.pid),
                all: only,
                near: if is_alone { vec![] } else { near.into_iter().chain(shown).collect() },
                app: shown.map(|_| "OpenCode".to_owned()).unwrap_or_default(),
                among: None,
                below: vec![],
                log: Some(log.clone()),
                state: Some(one.state),
                child: one.child,
                served: Some(Served {
                    new: seen == Some(false),
                    blind: seen.is_none(),
                    requests: one.requests,
                    asks: one.asks,
                    subagents: one.subagents,
                    all_subagents: one.all_subagents,
                    commands,
                    shared: if only { vec![] } else { shared.clone() },
                }),
            };
            rows.push(self.row_alone(id, &one.session, "", "", about));
            self.sessions.insert(log.clone(), (Tail::new(log), one.session));
        }
        rows
    }

    /// The name that a session of Codex was given: its folder has a list of them, the latest last.
    fn name_in(&mut self, log: &Path, id: &str) -> String {
        // sessions/2026/12/28/rollout-….jsonl
        let Some(path) = log.ancestors().nth(5).map(|folder| folder.join("session_index.jsonl")) else { return String::new() };
        let Some(seen) = path.metadata().ok().map(|about| (about.len(), about.modified().ok())) else { return String::new() };
        if self.names.get(&path).is_none_or(|(known, _)| *known != seen) {
            let text = fs::read(&path).unwrap_or_default();
            let lines = text.split(|b| *b == b'\n').filter_map(json::parse);
            let names = lines.map(|d| (str_of(&d, "id").to_owned(), str_of(&d, "thread_name").to_owned())).collect();
            self.names.insert(path.clone(), (seen, names));
        }
        self.names[&path].1.get(id).cloned().unwrap_or_default()
    }

    /// The latest loads of an agent or another program, with this one.
    fn past(&mut self, key: &str, value: f64) -> Vec<f64> {
        let now = clock::mono();
        let (loads, used, look) = self.history.entry(key.into()).or_default();
        // In some looks it was not there. After a long gap nothing from before counts.
        let missed = self.looks.saturating_sub(*look + 1) as usize;
        if now - *used > 20.0 {
            loads.clear();
        } else {
            loads.extend(std::iter::repeat_n(0.0, missed));
        }
        (*used, *look) = (now, self.looks);
        loads.push_back(value);
        while loads.len() > 240 {
            loads.pop_front();
        }
        loads.iter().copied().collect()
    }

    /// Forget what nobody asked for in a while, so that weeks of running do not add up.
    fn tidy_up(&mut self) {
        let now = clock::mono();
        self.sessions.retain(|_, (tail, _)| now - tail.used <= 900.0);
        self.history.retain(|_, (_, used, _)| now - *used <= 900.0);
        self.found.retain(|_, (_, at)| now - *at <= 900.0);
        self.meta.retain(|_, (_, used)| now - *used <= 900.0);
        self.guessed.retain(|_, (_, since)| now - *since <= 86400.0);
        self.children.retain(|_, (.., used)| now - *used <= 900.0);
        self.namings.retain(|_, (tail, _)| now - tail.used <= 900.0);
        self.trees.get_mut().retain(|_, (_, at)| now - *at <= 900.0);
        self.allowed.retain(|_, calls| self.sessions.values().any(|(_, s)| calls.iter().any(|call| s.running.contains_key(call))));
    }

    /// When the computer sleeps changes seldom; what keeps it awake changes when an agent begins or ends something, or a program
    /// like `caffeinate` does. Only then, and when the user asks, the look waits for the answer.
    fn ask_rest(&mut self, procs: &Procs) {
        if self.frugal {
            return;
        }
        let mut going_on = self.doing.clone();
        going_on.extend(procs.iter().filter(|(_, p)| stays_up(&p.args)).map(|(pid, _)| (pid.to_string(), Group::Working)));
        let now = self.again || self.rest_at.is_none() || going_on != self.rest_of;
        let asks = self.resting.is_none() && (now || self.rest_at.is_some_and(|at| clock::mono() - at > 15.0));
        if asks {
            let (to, from) = mpsc::channel();
            let ask = self.world.rest();
            std::thread::spawn(move || to.send(ask()));
            (self.resting, self.rest_at, self.rest_of) = (Some(from), Some(clock::mono()), going_on);
        }
        // An answer that takes long comes with one of the next looks.
        let wait = Duration::from_secs(if now && asks { 3 } else { 0 });
        match self.resting.as_ref().map(|from| from.recv_timeout(wait)) {
            Some(Ok(rest)) => (self.rest, self.resting) = (rest, None),
            Some(Err(mpsc::RecvTimeoutError::Disconnected)) => self.resting = None,
            _ => {}
        }
    }

    /// Whether an agent may stop to ask for a permission, if that is known.
    fn may_ask(&self, row: &Row, meta: &Value, s: Option<&Session>, args: &str) -> Option<bool> {
        let mode = [&meta["lastModeId"], &meta["runtimeInfo"]["modeId"]].into_iter().find_map(Value::as_str);
        let provider = row.provider.split('/').next().unwrap_or("");
        // A rule for some tools asks in every mode of Claude Code.
        let has_rule = || {
            let managed = ["/Library/Application Support/ClaudeCode", "/etc/claude-code"]
                .map(|folder| Path::new(folder).join("managed-settings.json"));
            // Another account has settings of its own.
            let own = match &row.alone {
                Some(a) => a.pid.and_then(|pid| self.started.get(&pid)?.set.clone()),
                None => self.derived.get(provider).and_then(|(_, folder)| folder.clone()),
            };
            let own = own.unwrap_or_else(|| self.folders.claude.clone());
            let folders = Path::new(&row.cwd).ancestors().map(|folder| folder.join(".claude")).chain([own]);
            let files = folders.flat_map(|folder| ["settings.json", "settings.local.json"].map(|name| folder.join(name)));
            let mut files = files.chain(managed);
            !self.frugal
                && files.any(|file| {
                    settings(file).and_then(|text| json::parse(text.as_bytes())).is_some_and(|set| is_some(&set["permissions"]["ask"]))
                })
        };
        let claude = |asks: Option<bool>| asks.map(|asks| asks || has_rule());
        let (log, args) = match (&row.alone, self.base_of(provider), mode) {
            (Some(a), ..) if a.kind == Kind::Claude => return claude(s?.may_ask),
            (Some(a), ..) if a.kind == Kind::Codex => return s?.may_ask,
            (Some(a), ..) if a.kind == Kind::OpenCode => {
                let asks = || (!self.frugal).then(|| opencode_asks(&self.folders.opencode_config, &row.cwd));
                return s?.may_ask.or_else(asks);
            }
            (Some(a), ..) => (a.log.as_deref(), args),
            (_, "claude", Some(mode)) => return claude(claude_asks(mode)),
            (_, "codex", Some("auto")) | (_, "omp", Some("ask" | "write")) => return Some(true),
            (_, "codex", Some("full-access" | "auto-review")) => return Some(false),
            (_, "omp", Some("full")) => (None, "--yolo"),
            _ => return None,
        };
        // omp's log only tells that it has asked already.
        if self.frugal || s.is_some_and(|s| s.may_ask.is_some()) {
            return s.and_then(|s| s.may_ask);
        }
        let names = ["config.yml", "config.yaml", "settings.json"];
        let read = |folder: &Path| names.iter().find_map(|name| settings(folder.join(name)));
        let own = log.into_iter().flat_map(Path::ancestors).take(4).find_map(read);
        let own = own.or_else(|| self.folders.omp().iter().find_map(|folder| read(folder)));
        omp_asks(args, &read(&Path::new(&row.cwd).join(".omp")).into_iter().chain(own).collect::<Vec<_>>())
    }

    /// Keep `self.limits` fresh without waiting for it. omp answers from its own cache and asks the providers rarely.
    fn ask_limits(&mut self) {
        let answer = self.asking.as_ref().map(mpsc::Receiver::try_recv);
        self.heard(answer);
        if self.asking.is_none() && self.asked.is_none_or(|at| clock::mono() - at > 120.0) {
            self.asked = Some(clock::mono());
            let (to, from) = mpsc::channel();
            let ask = self.world.usage();
            std::thread::spawn(move || to.send(ask()));
            self.asking = Some(from);
        }
    }

    fn heard(&mut self, answer: Option<Result<String, mpsc::TryRecvError>>) {
        match answer {
            Some(Ok(said)) => {
                // Without omp, or with a report this program does not know, nothing changes.
                if let Some(report) = json::parse(said.as_bytes()).filter(|r| r["reports"].is_array()) {
                    self.limits = limits::of_report(&report, clock::now());
                }
                self.asking = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.asking = None,
            _ => {}
        }
    }

    /// Wait a moment for what the programs say, when the first look has to be right.
    pub fn wait_for_programs(&mut self) {
        let end = Instant::now() + Duration::from_secs(12);
        let opencode = self.opencode.iter_mut().map(|(_, source)| source);
        self.sources.iter_mut().chain(opencode).for_each(|source| source.listen(end));
        self.world.wait_for_containers();
    }

    /// Wait a moment for the subscriptions and for what the programs say, when there will be no other look.
    pub fn wait_for_answers(&mut self) {
        self.wait_for_programs();
        let answer =
            self.asking.as_ref().map(|from| from.recv_timeout(Duration::from_secs(15)).map_err(|_| mpsc::TryRecvError::Disconnected));
        self.heard(answer);
    }

    /// For how many seconds the open turn of a subagent has been silent; None if it is over.
    fn silent_child(&mut self, path: &Path) -> Option<f64> {
        let about = fs::metadata(path).ok()?;
        let changed = about.modified().ok()?;
        let now = clock::mono();
        let known = self.children.get(path).filter(|(size, at, ..)| (*size, *at) == (about.len(), changed)).map(|(.., open, _)| *open);
        // Claude Code notes beside the log that one is done: in auto mode, the usual one in Paseo, the last thing in the log is a call.
        let note = || json::parse(&fs::read(path.with_extension("meta.json")).ok()?);
        let open = known.or_else(|| is_open(path).ok())? && note().is_none_or(|note| note["finished"] != true);
        self.children.insert(path.into(), (about.len(), changed, open, now));
        open.then(|| changed.elapsed().unwrap_or_default().as_secs_f64())
    }

    /// Fill in the texts of an agent's requests. Only omp's requests for a shell command come with that command. What Paseo
    /// tells about any other may be the agent's own words for it, or only a file's name, so that must never pass for the
    /// request itself. omp's question leaves out what else the command was called with, and the end of a long one. Its log has
    /// both, and notes which call waits; without such a note it has to point to the same single call for a while. Claude Code's
    /// requests Paseo names only by the tool, so the command is taken from its log, if it surely is the one asked for: not from
    /// before the request, while nothing was asked, and not with a subagent at work, whose request this log does not have. A
    /// hook may still have changed it on the way, so the answer says what to run: the command that is shown.
    fn told(&mut self, asks: &mut [Request], provider: &str, log: Option<&mut Log>, subagents: bool) {
        let kind = log.as_ref().map(|(_, s)| s.kind);
        let (omp, claude) = (provider == "omp" || kind == Some(Kind::Omp), provider == "claude" || kind == Some(Kind::Claude));
        let mut told = vec![String::new(); asks.len()];
        for (ask, told) in asks.iter_mut().zip(&mut told) {
            match ask.text.strip_prefix("Command: ").map(str::to_owned) {
                Some(command) if omp && ask.tool == "bash" => ask.text = command,
                _ => *told = std::mem::take(&mut ask.text),
            }
        }
        let (mut read, mut session) = (false, None);
        if let Some((tail, s)) = log {
            read = tail.update(s).is_ok();
            session = Some(&*s);
        }
        let only = asks.len() == 1;
        // Two that ask alike cannot be told apart.
        let twins: Vec<bool> = asks.iter().map(|ask| asks.iter().filter(|other| other.text == ask.text).count() > 1).collect();
        for ((ask, twin), told) in asks.iter_mut().zip(twins).zip(told) {
            let mut noted = false;
            let mut unknown = Listed { seen: clock::now(), ..Listed::default() };
            let listed = self.absent.since.get_mut(&ask.id).unwrap_or(&mut unknown);
            listed.shared |= subagents;
            let Listed { absent, seen, shared } = *listed;
            // The call it is about began after the last time without it, and before it was listed.
            let near = |at: f64| at > (absent - 2.0).max(0.0) && at < seen + 2.0;
            let later = |at: &Option<String>| at.as_deref().is_some_and(|at| near(clock::moment(at) as f64));
            let (text, sure) = if ask.text.is_empty() {
                let (text, began, input) = unsaid(&ask.tool, session.filter(|_| !shared));
                let fits = later(&began);
                let sure = claude && only && fits && !input.is_empty();
                ask.input = if sure { input } else { String::new() };
                match if fits { text } else { ask.tool.clone() } {
                    _ if is_question(&ask.tool) && !told.is_empty() => (told, false),
                    text if text != ask.tool || told.is_empty() => (text, sure),
                    _ if omp => (told, false),
                    _ => (crate::tf!("In the agent's words: %s", told), false),
                }
            } else {
                noted = session.is_some_and(|s| !s.approvals.is_empty());
                let waits = |s: &Session, call: &String, at| if noted { s.approvals.contains(call) } else { later(at) };
                let commands = session.into_iter().flat_map(|s| s.commands.iter().filter(|(call, c)| waits(s, call, &c.at)));
                match meant(&ask.text, commands.map(|(_, command)| command)).filter(|_| !twin) {
                    Some(text) => (text, true),
                    None => (ask.text.clone(), false),
                }
            };
            ask.text = text;
            let guess = self.guessed.entry(ask.id.clone()).or_default();
            if guess.0 != ask.text {
                *guess = (ask.text.clone(), clock::mono());
            }
            // A request that was there before whodo looked may be older than the call, so that has to hold for longer.
            let patience = if absent > 0.0 { 1.5 } else { 5.0 };
            ask.complete = read && sure && (noted || clock::mono() - guess.1 >= patience);
            ask.checking = read && sure && !ask.complete;
        }
    }

    /// Ask Paseo what its agents ask the user, oldest first.
    fn ask_questions(&mut self) {
        let asked = clock::now();
        self.questions_at = Some(clock::mono());
        self.questions.clear(); // without an answer the state still shows, without the words
        self.unanswered = true;
        let Some(all) = (if self.paseo.slow { self.requests_of_each() } else { self.requests() }) else { return };
        for p in &all {
            let (agent, id) = (str_of(p, "agentId"), str_of(p, "id"));
            if agent.is_empty() || id.is_empty() || id.starts_with('-') {
                return self.questions.clear(); // not the answer this program knows
            }
            let text = str_of(p, "description"); // anything but words tells nothing
            let text = if text == "-" { "" } else { text };
            let ask = Request {
                id: id.into(),
                tool: json::text(&p["name"]),
                text: text.into(),
                complete: false,
                checking: false,
                input: String::new(),
            };
            self.questions.entry(agent.into()).or_default().push(ask);
        }
        let new = Listed { absent: self.absent.asked, seen: clock::now(), shared: false };
        let known = |id: &String| self.absent.since.get(id).copied().unwrap_or(new);
        let since = self.questions.values().flatten().map(|r| (r.id.clone(), known(&r.id))).collect();
        self.absent = Absent { asked, since };
        self.unanswered = false;
    }

    /// All requests in Paseo at once.
    fn requests(&mut self) -> Option<Vec<Value>> {
        match self.world.paseo(&["permit", "ls", "--json"]) {
            Answer::Said(said) => json::parse(said.as_bytes())?.as_array().cloned(),
            _ => {
                self.paseo.slow = true; // the next time each agent is asked for
                None
            }
        }
    }

    /// The requests of the agents that may have one, without their words: those only the list has.
    fn requests_of_each(&mut self) -> Option<Vec<Value>> {
        let known: Vec<(String, String)> = self.paseo.rows.iter().map(|row| (row.id.clone(), row.status.clone())).collect();
        let may_ask = |(id, status): (String, String)| {
            let meta = self.meta_of(&id);
            let now = Some(str_of(&meta, "lastStatus")).filter(|now| !now.is_empty()).unwrap_or(&status);
            let told = is_some(&meta["requiresAttention"]) && meta["attentionReason"] == "permission";
            let provider = str_of(&meta, "provider");
            // Whether an omp waits is in its own log.
            let may = told
                || self.base_of(provider) != "omp"
                    && (now == "running"
                        || now == "idle"
                            && self
                                .log_of(provider, str_of(&meta["persistence"], "nativeHandle"))
                                .is_some_and(|(kind, log)| children_of(kind, &log).iter().any(|path| self.silent_child(path).is_some())));
            may.then_some(id)
        };
        let ids: Vec<String> = known.into_iter().filter_map(may_ask).collect();
        self.pause = (ids.len() as f64 * 2.0).max(6.0); // each costs a third of a second of processor time
        let mut all = vec![];
        for (id, answer) in ids.iter().zip(self.world.paseo_about(&ids)) {
            let said = match answer {
                Answer::Said(said) => said,
                Answer::Failed(why) if why.contains("AGENT_NOT_FOUND") => continue, // it is gone since
                _ => return None,
            };
            let about = json::parse(said.as_bytes())?;
            for ask in about["PendingPermissions"].as_array()? {
                all.push(serde_json::json!({"agentId": id, "id": ask["id"], "name": ask["tool"], "description": "-"}));
            }
        }
        Some(all)
    }

    pub fn snapshot(&mut self) -> Result<Snapshot, Trouble> {
        self.looks += 1;
        let known: Vec<i32> = self.before.iter().flat_map(|(_, _, procs)| procs.keys().copied()).collect();
        let at = (Instant::now(), clock::now());
        let mut procs = self.world.processes(&known);
        self.world.seen(&procs, at.0);
        let kids = kids(&procs);
        let total = self.measure(&mut procs);
        self.find_owners(&procs);
        self.again = self.look_again.swap(false, Ordering::AcqRel); // before asking: another wish may come meanwhile
        self.ask_rest(&procs);
        let units = services(&self.folders.home.join(".omp/run/daemon/daemon.db"));
        let paseo = json::parse(&fs::read(self.folders.paseo.join("config.json")).unwrap_or_default()).unwrap_or_default();
        self.derived = derived(&paseo["agents"]["providers"], &self.folders.home);
        let mut rows = self.listing(&procs, &kids);
        let metas: HashMap<String, Value> =
            rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>().into_iter().map(|id| (id.clone(), self.meta_of(&id))).collect();
        let ids =
            |meta: &Value| [str_of(&meta["runtimeInfo"], "sessionId"), str_of(&meta["persistence"], "nativeHandle")].map(str::to_owned);
        // One that has nothing to do in Paseo may go on in a terminal.
        let mut away: HashSet<String> = HashSet::new();
        for row in rows.iter().filter(|row| matches!(row.status.as_str(), "idle" | "error")) {
            let log = self.log_in_paseo(row, &metas[&row.id]).and_then(|(kind, path)| self.session_at(kind, path));
            if row.closed || log.as_ref().is_some_and(|(_, s)| went_on(s, &metas[&row.id])) {
                away.insert(row.id.clone());
            }
            log.into_iter().for_each(|log| self.keep(log));
        }
        let of_paseo = rows.iter().filter(|row| !away.contains(&row.id)).filter_map(|row| metas.get(&row.id));
        let sessions = of_paseo.flat_map(ids).filter(|id| !id.is_empty()).collect();
        let mut alone = self.alone(&procs, &sessions);
        alone.extend(self.direct(&procs, &sessions));
        alone.extend(self.opencode(&procs, &kids, &sessions));
        let of_paseo = rows.iter().filter(|row| !away.contains(&row.id)).filter_map(|row| self.log_in_paseo(row, &metas[&row.id]));
        let mut open: HashSet<PathBuf> = of_paseo.map(|(_, log)| log).collect();
        open.extend(alone.iter().filter_map(|row| row.alone.as_ref()?.log.clone()));
        rows.retain(|row| !away.contains(&row.id) || self.log_in_paseo(row, &metas[&row.id]).is_none_or(|(_, log)| !open.contains(&log)));
        // What an agent started is one of its jobs, so the oldest come first.
        let age = |row: &Row| {
            let own = row.alone.iter().flat_map(|a| a.pid.iter().chain(a.served.iter().flat_map(|served| &served.commands)));
            own.filter_map(|pid| Some(procs.get(pid)?.age)).fold(0.0, f64::max)
        };
        // Two of the same second: whoever has fewer above it.
        let depth = |row: &Row| {
            let first = row.alone.as_ref().and_then(|a| a.pid);
            std::iter::successors(first, |pid| procs.get(pid).map(|p| p.ppid)).take(64).count()
        };
        alone.sort_by(|a, b| age(b).total_cmp(&age(a)).then_with(|| depth(a).cmp(&depth(b))).then_with(|| a.id.cmp(&b.id)));
        rows.extend(alone);
        // Two may be called alike for short, and an order is meant for one of them.
        let mut alike: HashMap<String, usize> = HashMap::new();
        rows.iter().for_each(|row| *alike.entry(row.short.clone()).or_default() += 1);
        rows.iter_mut().filter(|row| alike[&row.short] > 1).for_each(|row| row.short.clone_from(&row.id));
        let omp = !self.folders.omp().is_empty();
        let others = [&self.folders.claude, &self.folders.codex, &self.folders.opencode].iter().any(|folder| folder.is_dir());
        let off = self.paseo.off;
        let nobody = rows.is_empty() && self.going.is_empty() && self.cut.is_empty();
        match off {
            Off::Closed if nobody && !others && self.mute(&procs).is_empty() => return Err(Trouble::Closed),
            Off::Broken if nobody => return Err(Trouble::Broken),
            Off::Missing if nobody && !omp && !others && self.mute(&procs).is_empty() => return Err(Trouble::Missing),
            _ => {}
        }
        let engine = self.world.containers();
        let unknown = engine.running.iter().filter(|c| !c.placed && !self.begun.contains_key(&c.id));
        let mut round = Round {
            paseo: self.paseo_app(&procs),
            server: server_id(&self.folders.paseo),
            midnight: clock::midnight(clock::now() as i64),
            units,
            taken: HashSet::new(),
            awake: HashSet::new(),
            asked: false,
            edits: BTreeMap::new(),
            limits: None,
            at: at.1,
            users: (!engine.running.is_empty()).then(Vec::new),
            unknown: unknown.map(|c| c.created).min_by(f64::total_cmp),
        };
        let mut agents = vec![];
        for row in &rows {
            let meta = metas.get(&row.id).unwrap_or(&Value::Null);
            let agent = self.agent(row, meta, &procs, &kids, &mut round);
            self.watch_over(row, meta, agent.as_ref(), &procs);
            agents.extend(agent);
        }
        self.find_cut(&rows, &open, &procs);
        for a in &mut agents {
            for (path, names) in round.edits.iter().filter(|(_, names)| names.len() > 1 && names.contains_key(&a.full)) {
                let mut others: Vec<String> = names.iter().filter(|(id, _)| **id != a.full).map(|(_, name)| name.clone()).collect();
                others.sort();
                a.shared.push((base_name(path).into(), others));
            }
        }
        let containers = self.with_users(&engine, round.users.take().unwrap_or_default(), &mut agents);
        // What the system itself does on a Mac lasts for a moment, or as long as the screen is on.
        let is_other = |pid: &i32| {
            let folders = ["/usr/libexec/", "/usr/sbin/", "/System/Library/"];
            let system = |args: &str| folders.iter().any(|folder| args.starts_with(folder)) && program_name(args) != "coreaudiod";
            !round.awake.contains(pid) && procs.get(pid).is_some_and(|p| !sys::MAC || !system(&p.args))
        };
        let others = || self.rest.1.iter().filter(|(pid, _)| is_other(pid));
        // The process of omp is named after its version.
        let named = |(pid, name): &(i32, String)| match name.as_str() {
            "coreaudiod" => tx("sound").to_owned(),
            name if name.starts_with(|c: char| c.is_ascii_digit()) => program_name(&procs[pid].args).to_owned(),
            name => name.to_owned(),
        };
        let mut held: Vec<String> = others().map(named).collect();
        held.sort();
        held.dedup();
        // What was started over SSH ends with the connection.
        let stays = |pid: &i32| keeps_on(&procs[pid].args) && !above(*pid, &procs).iter().any(|pid| is_ssh(&procs[pid].args));
        let kept = self.rest.0.nap != Nap::Never && others().any(|(pid, _)| stays(pid));
        let nap = if kept { Nap::Kept } else { self.rest.0.nap };
        self.doing = agents.iter().map(|a| (a.id.clone(), a.group)).collect();
        let others = self.others(&procs, &round.taken, total - sum(agents.iter().map(|a| a.cpu)), &engine.host, containers);
        if !self.frugal {
            self.ask_limits();
        }
        let told = round.limits.map(|(_, limits)| limits::renewed(limits, clock::now())).unwrap_or_default();
        let (today, hourly) = if self.costed > 1 {
            let (today, hourly) = self.costs.of_all(&self.folders.omp(), round.midnight);
            (Some(today), hourly)
        } else {
            (None, vec![])
        };
        self.tidy_up();
        let (disk_free, disk_total) = sys::disk(&self.folders.home);
        let shared = round.edits.into_iter().filter(|(_, names)| names.len() > 1).map(|(path, names)| {
            let mut names: Vec<String> = names.into_values().collect();
            names.sort();
            (path, names)
        });
        Ok(Snapshot {
            rest: Rest { nap, held, ..self.rest.0.clone() },
            resumes: paseo["agents"]["resumeOnStartup"] == true,
            time: clock::wall(),
            cpu: total,
            history: self.past("total", total),
            limits: if self.limits.is_empty() { told } else { limits::renewed(self.limits.clone(), clock::now()) },
            omp,
            off: if off == Off::Missing { Off::No } else { off },
            mute: self.mute(&procs),
            cut: self.cut.iter().map(|(cut, _)| cut.clone()).collect(),
            missing: self.going.values().any(|work| work.before && work.gone.is_some()),
            shared: shared.collect(),
            today,
            hourly,
            mem_free: if self.frugal { None } else { self.world.memory_free() },
            disk_free: disk_free / 1e9,
            disk_total: disk_total / 1e9,
            agents,
            others,
            ahead: 0,
        })
    }

    /// Who is at work now, for the one on the other side to keep: this may end with the connection.
    pub fn at_work(&self) -> Value {
        serde_json::to_value(&self.going).unwrap_or_default()
    }

    /// What `at_work` told last, before the connection was lost.
    pub fn remember(&mut self, going: Value) {
        let known: HashMap<String, Going> = serde_json::from_value(going).unwrap_or_default();
        self.going.extend(known.into_iter().map(|(id, work)| (id, Going { before: true, ..work })));
    }

    /// Remember who is at work, for its end may come before it is done.
    fn watch_over(&mut self, row: &Row, meta: &Value, agent: Option<&Agent>, procs: &Procs) {
        // Without any process nobody knows who is there, and one that Paseo has closed may have been at work until then.
        if row.closed || row.alone.is_some() && procs.is_empty() {
            return;
        }
        if let Some(work) = agent.filter(|a| a.is_going()).and_then(|a| self.at_work_as(row, meta, a, procs)) {
            self.going.insert(row.id.clone(), work);
            return;
        }
        // Before Paseo ends it breaks off what its agents do, and for a moment they look idle.
        let Some(mut work) = self.going.remove(&row.id).filter(|_| row.alone.is_none()) else { return };
        work.before = false;
        let now = clock::mono();
        if now - *work.gone.get_or_insert(now) < 10.0 {
            self.going.insert(row.id.clone(), work);
        }
    }

    fn at_work_as(&mut self, row: &Row, meta: &Value, a: &Agent, procs: &Procs) -> Option<Going> {
        let paseo = row.alone.is_none();
        let (log, process) = match &row.alone {
            Some(about) if about.kind == Kind::OpenCode => return None, // that goes on in its server
            Some(about) => {
                // A chat ends with its app.
                let pid = about.pid.or(about.near.first().copied().filter(|_| !about.app.is_empty()))?;
                let began = procs.get(&pid).map_or(0.0, |p| (clock::now() - p.age).round());
                // Seconds are not that exact, and what is told again and again should stay the same.
                let known = self.going.get(&row.id).and_then(|work| work.process).filter(|(_, known)| (known - began).abs() < 60.0);
                (Some((about.kind, about.log.clone()?)), Some((pid, known.map_or(began, |(_, known)| known))))
            }
            None => (self.log_in_paseo(row, meta), self.paseo.daemon),
        };
        let ended = if paseo || !a.subagents.is_empty() { self.last_end(log.as_ref(), meta).0 } else { None };
        let (name, untitled, project) = (a.name.clone(), a.untitled, a.project.clone());
        Some(Going { name, untitled, project, log, paseo, process, ended, before: false, gone: None })
    }

    fn log_in_paseo(&mut self, row: &Row, meta: &Value) -> Option<(Kind, PathBuf)> {
        self.log_of(provider_of(row, meta), str_of(&meta["persistence"], "nativeHandle"))
    }

    /// When its last turn ended, by its log, if that is over, and whether it was not broken off. Without a log, what Paseo calls the
    /// last turn that is over.
    fn last_end(&mut self, log: Option<&(Kind, PathBuf)>, meta: &Value) -> (Option<String>, bool) {
        let Some((kind, path)) = log else {
            return (Some(str_of(meta, "lastSettledTurnId")).filter(|turn| !turn.is_empty()).map(str::to_owned), true);
        };
        let Some(log) = self.session_at(*kind, path.clone()) else { return (None, false) };
        let end = (log.1.ended.clone(), !log.1.stopped);
        self.keep(log);
        end
    }

    /// The state of an agent that Paseo has closed, if nobody has looked at its result yet: Paseo closes whoever has done nothing for
    /// an hour, and everybody when it is closed itself. What another agent has started, that one reads.
    fn news(&mut self, row: &Row, meta: &Value) -> Option<&'static str> {
        // Of several results Paseo notes when the first one came, for as long as nobody looks.
        let latest = ["attentionTimestamp", "lastActivityAt"].iter().filter_map(|key| json::stamp(meta, key).map(clock::moment)).max();
        let is_old = clock::now() - latest.unwrap_or(0) as f64 > NEWS;
        if !is_some(&meta["requiresAttention"]) || is_some(&meta["labels"]["paseo.parent-agent-id"]) || is_old {
            return None;
        }
        let log = self.log_in_paseo(row, meta).and_then(|(kind, path)| self.session_at(kind, path));
        let went_on = log.as_ref().is_some_and(|(_, s)| went_on(s, meta));
        // It may have gone on by itself since, as at the end of a job in the background, and was closed in the middle of that.
        let is_cut = log.as_ref().is_some_and(|(_, s)| !s.turn_over || s.stopped);
        log.into_iter().for_each(|log| self.keep(log));
        match str_of(meta, "attentionReason") {
            _ if went_on => None,
            "finished" if !is_cut => Some("idle"),
            "error" => Some("error"), // that is gone once it goes on
            _ => None,
        }
    }

    /// Whether an agent that Paseo does not list as open any more has finished since, was put away, or has failed: that is told anyway.
    fn is_done(&mut self, id: &str, work: &Going) -> bool {
        let meta = self.meta_of(id);
        let (ended, by_itself) = self.last_end(work.log.as_ref(), &meta);
        // Without a log the turn may also be over because Paseo was closed.
        let is_sure = work.log.is_some() || work.before || meta["attentionReason"] == "finished";
        let is_new = ended.is_some() && ended != work.ended;
        is_some(&meta["archivedAt"]) || meta["attentionReason"] == "error" || is_sure && by_itself && is_new
    }

    /// Those that ended before their work did. `open`: the logs of all that are listed.
    fn find_cut(&mut self, rows: &[Row], open: &HashSet<PathBuf>, procs: &Procs) {
        let (now, off) = (clock::mono(), self.paseo.off);
        let listed: HashSet<&str> = rows.iter().filter(|row| !row.closed).map(|row| row.id.as_str()).collect();
        let left: Vec<String> = self.going.keys().filter(|id| !listed.contains(id.as_str())).cloned().collect();
        for id in left {
            let Some(mut work) = self.going.remove(&id) else { continue };
            // The same session goes on in a terminal, or in Paseo.
            if work.log.as_ref().is_some_and(|(_, log)| open.contains(log)) || work.paseo && self.is_done(&id, &work) {
                continue;
            }
            let since = now - *work.gone.get_or_insert(now);
            // Nobody knows, or not yet.
            let waits = match off {
                // One that only changed its process is back within seconds.
                _ if !work.paseo => procs.is_empty() || since < 5.0,
                Off::Closed => false,
                // It does not answer, or its command is not found.
                Off::Broken => true,
                Off::Missing if self.paseo.daemon.is_some() => true,
                // A Paseo that begins anew may start them again, and one that ends takes them from its list a moment before.
                _ => since < if work.before { 15.0 } else { 30.0 },
            };
            if waits {
                self.going.insert(id, work);
                continue;
            }
            let is_there = |(pid, began): (i32, f64)| procs.get(&pid).is_some_and(|p| (clock::now() - p.age - began).abs() < 60.0);
            let is_cut = match &work.log {
                // Whoever leaves a Paseo that goes on was closed by its user, or by Paseo after an hour without work.
                _ if work.paseo => off == Off::Closed || work.before && !work.process.is_some_and(is_there),
                // A window that is still there goes on with another session; one that closes may let go of its log first.
                _ if work.process.is_some_and(is_there) => false,
                Some((kind, path)) => self.session_at(*kind, path.clone()).is_some_and(|log| {
                    let s = &log.1;
                    // Its subagents were at work, and it has not gone on after them.
                    let waited = work.ended.is_some() && work.ended == s.ended;
                    // One that was started for a single task has written that it is done.
                    let is_cut = !s.closed && (!s.turn_over || !s.error.is_empty() || waited);
                    self.keep(log);
                    is_cut
                }),
                None => false,
            };
            if is_cut {
                let paseo = work.paseo && off == Off::Closed;
                let Going { name, untitled, project, .. } = work;
                let at = clock::stamp_of(clock::now() as i64);
                self.cut.push((Cut { id, name, untitled, project, machine: None, paseo, at }, now));
            }
        }
        self.cut.retain(|(_, at)| now - at < 300.0);
    }

    /// One agent, or None if another agent started it: then it is one of that one's jobs.
    fn agent(&mut self, row: &Row, meta: &Value, procs: &Procs, kids: &HashMap<i32, Vec<i32>>, round: &mut Round) -> Option<Agent> {
        let alone = row.alone.is_some();
        let of_app = |a: &Alone| a.near.first().copied().filter(|_| !a.app.is_empty());
        if row.alone.as_ref().and_then(|a| a.pid.or_else(|| of_app(a))).is_some_and(|pid| round.taken.contains(&pid)) {
            return None;
        }
        let served = row.alone.as_ref().and_then(|a| a.served.as_ref());
        let mut state = row.alone.as_ref().and_then(|a| a.state);
        let sid = if alone { &row.id } else { str_of(&meta["runtimeInfo"], "sessionId") };
        let pid = match &row.alone {
            Some(a) => a.pid,
            None if row.closed => None,
            None => self.owners.get(&row.id).or_else(|| self.owners.get(sid)).copied().filter(|pid| procs.contains_key(pid)),
        };
        let roots: Vec<i32> = pid.into_iter().chain(row.alone.as_ref().and_then(|a| a.server)).collect();
        // Whichever window came first has started the server of them all.
        let shared: HashSet<i32> = served.into_iter().flat_map(|served| &served.shared).flat_map(|pid| tree(*pid, kids)).collect();
        let started = roots.iter().flat_map(|pid| tree(*pid, kids)).filter(|p| !shared.contains(p));
        let commands = served.into_iter().flat_map(|served| &served.commands).flat_map(|pid| tree(*pid, kids));
        let started: IndexSet<i32> = started.chain(commands).filter(|p| procs.contains_key(p)).collect();
        let started: Vec<i32> = started.into_iter().collect();
        let services: Vec<&(String, i32, String)> =
            round.units.iter().filter(|(_, pid, owner)| procs.contains_key(pid) && !sid.is_empty() && owner.contains(sid)).collect();
        let below = services.iter().flat_map(|(_, pid, _)| tree(*pid, kids)).filter(|p| procs.contains_key(p));
        let own: Vec<i32> = started.iter().copied().chain(below).collect::<IndexSet<i32>>().into_iter().collect();
        round.taken.extend(&own);
        let mut used: IndexMap<&'static str, f64> = IndexMap::new();
        for p in own.iter().map(|pid| &procs[pid]) {
            if let Some(name) = tool_name(&p.args) {
                *used.entry(name).or_default() += p.cpu;
            }
        }
        used.sort_by(|_, a, _, b| b.total_cmp(a));
        let tools: Vec<&'static str> = used.keys().take(3).copied().collect();

        let mut log = match &row.alone {
            Some(a) => a.log.clone().and_then(|path| self.session_at(a.kind, path)),
            None => self.session(provider_of(row, meta), str_of(&meta["persistence"], "nativeHandle")),
        };
        let children = log.as_ref().map_or(vec![], |(tail, s)| children_of(s.kind, &tail.path));
        let silent: Vec<(&PathBuf, f64)> = children.iter().filter_map(|path| Some((path, self.silent_child(path)?))).collect();
        let mut subs: Vec<String> = silent
            .iter()
            .filter(|(_, silent)| *silent <= 1800.0)
            .map(|(path, _)| path.file_stem().unwrap_or_default().to_string_lossy().into_owned())
            .collect();
        subs.extend(served.into_iter().flat_map(|served| served.subagents.iter().map(|name| discreet(name).into_owned())));
        // One that waits for the user says nothing, for however long. What was left open by a process before this one is over.
        let age = pid.map_or(f64::INFINITY, |pid| procs[&pid].age);
        let shared = silent.iter().any(|(_, silent)| *silent <= age + 1.5); // its age is told in whole seconds
        let cpu = sum(own.iter().map(|pid| procs[pid].cpu)) / cores();
        let history = self.past(&row.id, cpu);
        let s = log.as_ref().map(|(_, s)| s);
        // Claude Code calls itself busy for as long as a subagent is that it has left in the background, though its turn is over.
        if state == Some(State::Working) && shared && s.is_some_and(|s| s.kind == Kind::Claude && s.turn_over) {
            state = Some(State::Between);
        }
        let prices = s.is_some_and(|s| s.kind == Kind::Omp); // only omp's logs have them
        // Without a readable log Paseo still knows when a finished agent was last at work.
        let ended = match s {
            Some(s) => s.when.clone(),
            None if row.closed => json::stamp(meta, "attentionTimestamp").map(str::to_owned),
            None => json::stamp(meta, "lastActivityAt").filter(|_| row.status == "idle").map(str::to_owned),
        };
        let quiet = clock::seconds_since(ended.as_deref());

        let above = pid.map_or(vec![], |pid| above(pid, procs));
        // It keeps the computer awake itself, or a program does that for it. What else it has started does so for reasons of its own.
        let holds = |(waker, _): &(i32, String)| {
            let p = procs.get(waker)?;
            let ends = has_end(&p.args);
            let hold = match () {
                () if roots.contains(waker) => Awake::Yes,
                () if !stays_up(&p.args) => return None,
                () if waits_for(&p.args).is_some_and(|pid| roots.contains(&pid)) => Awake::Yes,
                () if above.contains(waker) && !ends => Awake::Yes,
                // Claude Code ends its `caffeinate -t 300` every four minutes before it starts the next one. If the display is off,
                // a Mac may fall asleep between them: https://github.com/anthropics/claude-code/issues/81832
                () if roots.contains(&p.ppid) && is_for_it(&p.args) => {
                    if ends {
                        Awake::Barely
                    } else {
                        Awake::Yes
                    }
                }
                () => return None,
            };
            Some((*waker, hold))
        };
        let awake: Vec<(i32, Awake)> = self.rest.1.iter().filter_map(holds).collect();
        round.awake.extend(awake.iter().map(|(waker, _)| waker));

        // Whether it seems to wait for the user, and whether that is certain; also what its subagents ask.
        let (mut held, mut by_child, mut asking) = (None, false, false);
        if let Some((a, s)) = row.alone.as_ref().filter(|a| a.kind == Kind::Codex && state.is_none()).zip(s) {
            let among = a.among.as_ref();
            held = self.held_up(&row.id, s, &roots, &started, among, procs, kids);
            for (id, path) in &a.below {
                let Some(log) = self.session_at(Kind::Codex, path.clone()) else { continue };
                let child = self.held_up(id, &log.1, &roots, &started, among, procs, kids);
                asking |= log.1.running.values().any(|(_, tool, _)| tool == "ask");
                self.keep(log);
                if child > held {
                    (held, by_child) = (child, true);
                }
            }
        }
        let below = row.alone.as_ref().map_or(0, |a| a.below.len());
        by_child |= asking || row.alone.as_ref().is_some_and(|a| a.child);
        // omp shows a plan and waits for what the user says to it.
        let silent = held.is_some() || alone && s.is_some_and(|s| s.planned);
        state = state.or(held.filter(|certain| *certain).map(|_| State::Permission)).or(asking.then_some(State::Question));
        // Its turn is over because the model could not answer: that is no "your turn" like any other.
        let over = state.is_none() || matches!(state, Some(State::Idle | State::Menu));
        if alone && over && s.is_some_and(|s| s.turn_over && !s.error.is_empty()) {
            state = Some(State::Failed);
        } else if state == Some(State::Menu) {
            state = Some(if s.is_some_and(|s| s.turn_over || s.task.is_empty()) { State::Idle } else { State::Blocked });
        }
        let mut status = row.status.as_str();
        let mut attention = is_some(&meta["requiresAttention"]).then(|| str_of(meta, "attentionReason"));
        if state == Some(State::Idle) || alone && state.is_none() && !silent && subs.len() + below == 0 && s.is_some_and(|s| s.turn_over) {
            // Its prompt is free again.
            (attention, status) = (Some(if served.is_some_and(|served| served.new) { "finished" } else { "reply" }), "idle");
        } else if alone && served.is_none() && quiet > 30 && s.is_some_and(|s| !s.error.is_empty()) {
            status = "error"; // omp has given up trying again; the server of OpenCode tells that itself
        } else if !alone
            && !prices
            && (status == "running"
                && attention.is_none_or(str::is_empty)
                && s.is_none_or(|s| shared || !s.running.is_empty() && quiet >= 3)
                // Its turn is over, but a subagent goes on in the background and may ask something.
                || status == "idle" && shared && pid.is_some())
        {
            // Only omp's log tells a tool that runs from one that waits for permission, so Paseo is asked, but not all the time.
            if !round.asked {
                if self.questions_at.is_none_or(|at| clock::mono() - at > self.pause) {
                    self.ask_questions();
                }
                round.asked = true;
            }
            attention = self.questions.contains_key(&row.id).then_some("permission").or(attention);
            // It may work or wait for the user, unless its log tells that it asks something.
            if self.unanswered && !s.is_some_and(|s| s.running.values().any(|(_, tool, _)| tool == "ask")) {
                state = Some(State::Unknown);
            }
        } else if !alone
            && !prices
            && status == "running"
            && attention.is_none_or(str::is_empty)
            && self.questions_at.is_some_and(|at| clock::mono() - at <= self.pause)
            && self.questions.contains_key(&row.id)
        {
            // Its log is behind, or it was answered elsewhere in the meantime.
            if !round.asked {
                self.ask_questions();
                round.asked = true;
            }
            attention = self.questions.contains_key(&row.id).then_some("permission");
        }
        if !alone && let Some(s) = s {
            if matches!(status, "idle" | "error") && went_on(s, meta) {
                (status, attention) = ("idle", None); // and whoever has done that knows its result
            } else if s.kind == Kind::Claude && status == "idle" && shared && pid.is_some() && !subs.is_empty() {
                // It goes on by itself when its subagents are done, even if it was stopped. Paseo does not count them, and calls it
                // finished.
                status = "running";
            }
        }
        // Of what it has started only that counts which its running call may have begun: a program that watches the code for
        // hours does not tell what the agent does.
        let calls = s.into_iter().flat_map(|s| s.running.values()).filter(|(_, tool, _)| tool != "wait");
        let since = calls.map(|(at, ..)| clock::seconds_since(at.as_deref()) as f64 + 1.5).reduce(f64::max).unwrap_or(f64::INFINITY);
        let at_work: Vec<&'static str> =
            own.iter().filter(|pid| procs[*pid].age < since).filter_map(|pid| tool_name(&procs[pid].args)).collect();
        // What came with it are servers for its tools, no jobs.
        let is_job = |p: &i32| !roots.contains(p) && !helper(&procs[p].args) && age - procs[p].age > 5.0;
        let over = s.filter(|_| status == "idle").and_then(|s| s.ended.clone());
        let (quiet, ended) = match over {
            Some(over) => (clock::seconds_since(Some(&over)), Some(over)),
            // A subagent that has just finished is about to start it again.
            None if s.is_some_and(|s| s.turn_over) => {
                let written = children.iter().filter_map(|path| self.children.get(path)?.1.elapsed().ok());
                (written.min().map_or(quiet, |at| quiet.min(at.as_secs() as i64)), ended)
            }
            None => (quiet, ended),
        };
        let recent = &history[history.len().saturating_sub(3)..];
        // What it has left is news if it was about that list since the user wrote to it, and he has not broken it off himself, but
        // not for weeks, and not if it goes on with that at a time of its own. What one that another agent has started has left is
        // for that one to see.
        let is_news = |s: &&Session| !row.worker && !row.wakes && s.on_list && !s.stopped && (quiet as f64) < NEWS;
        let undone = s.filter(is_news).map_or(&[][..], |s| &s.undone);
        // Paseo does not know that omp does not go on by itself once a server ends that it has started. The log may not tell its
        // end, but Paseo then counts one less.
        let aside = s.map_or(0, |s| s.jobs.values().filter(|goes_on| !**goes_on).count() as i64).min(row.jobs);
        let (group, text, stuck) = doing(&words::Facts {
            told: state,
            silent,
            status,
            attention,
            session: s,
            tools: &at_work,
            cpu: sum(recent.iter().copied()) / recent.len() as f64,
            quiet,
            queue: queued(&own, procs, kids),
            awaits: row.awaits - aside,
            subagents: subs.len() + below,
            busy: started.iter().any(is_job),
            // With what the user has broken off it does not.
            resumes: s.is_some_and(|s| !s.stopped && !row.closed && s.jobs.values().any(|goes_on| *goes_on)),
            left: undone.len(),
        });
        // More nobody reads.
        let most = if group == Group::Idle { 12 } else { 0 };
        let unfinished = undone.iter().take(most).map(|text| first(&discreet(&joined(first(text, 2000))), 400).to_owned()).collect();

        let (mut usd, mut today, mut subs_usd) = (None, None, None);
        if !prices {
            usd = paseo_cost(meta).or(s.and_then(|s| s.usd));
        } else if self.costed > 0 {
            let own: Vec<PathBuf> = log.iter().map(|(tail, _)| tail.path.clone()).collect();
            let [(all, day), (subs_all, subs_day)] = self.costs.of_session(&own, &children, round.midnight);
            (usd, today, subs_usd) = (Some(all + subs_all), Some(day + subs_day), Some(subs_all));
        }
        if let Some(s) = s.filter(|s| !s.limits.is_empty()) {
            let at = s.limits_at.clone().unwrap_or_default();
            if round.limits.as_ref().is_none_or(|(known, _)| at > *known) {
                round.limits = Some((at, s.limits.clone()));
            }
        }

        // omp leaves it to its log what it asks.
        let of_log = |state: Option<State>| {
            let waits =
                s.filter(|_| group == Group::Needs).into_iter().flat_map(|s| s.approvals.iter().filter_map(|call| s.commands.get(call)));
            let waits = waits.map(|command| Request {
                id: String::new(),
                tool: String::new(),
                text: command.text.clone(),
                complete: false,
                checking: false,
                input: String::new(),
            });
            let asking = || s.is_some_and(|s| s.running.values().any(|(_, tool, _)| tool == "ask")).then_some(State::Question);
            let state = if silent { Some(State::Permission) } else { state.or_else(asking) };
            waits.chain(s.filter(|_| !shared && !by_child).and_then(|s| asked_for(state, s))).collect::<Vec<_>>()
        };
        // Only for the eyes: these cannot be answered from here.
        let mut read = if alone || prices && group == Group::Needs && !row.closed { of_log(state) } else { vec![] };
        let mut asks = vec![];
        if !alone {
            if group == Group::Needs && status != "error" && !round.asked {
                self.ask_questions();
                round.asked = true;
            }
            if round.asked {
                asks.extend(self.questions.get(&row.id).cloned().unwrap_or_default());
            }
        }
        let program = self.base_of(row.provider.split('/').next().unwrap_or("")).to_owned();
        self.told(&mut asks, &program, log.as_mut(), shared);
        asks.extend(served.into_iter().flat_map(|served| served.requests.iter().cloned()));
        if asks.is_empty() {
            asks.append(&mut read);
        }
        let s = log.as_ref().map(|(_, s)| s);
        let (project, name) = words::title(&row.name, if row.label.is_empty() { &row.cwd } else { &row.label });
        // It may be the first words of a message, which the task has without the marks of Markdown.
        let bare = |text: &str| crate::logs::plain(text).chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let untitled = name == tx("Untitled session") || s.is_none_or(|s| s.task.is_empty() || bare(&s.task).contains(&bare(&name)));
        let (project, name) = (discreet(&project).into_owned(), discreet(&name).into_owned());
        if let Some(s) = s.filter(|_| group != Group::Idle) {
            for (path, _) in s.edits.iter().filter(|(_, at)| clock::seconds_since(at.as_deref()) < 1800) {
                round.edits.entry(path.clone()).or_default().insert(row.id.clone(), name.clone());
            }
        }
        let question = asks.first().map_or(String::new(), |first| {
            let more = if asks.len() > 1 { format!(" (+{})", asks.len() - 1) } else { String::new() };
            let text = served.map_or(&first.text, |served| &served.asks);
            discreet(&joined(text)).into_owned() + &more
        });
        // A question ("OMP ask", "AskUserQuestion") wants more than yes or no.
        asks.retain(|ask| !ask.id.is_empty() && (served.is_some() || !is_question(&ask.tool)));
        let of = |field: fn(&Session) -> &String| s.map(|s| discreet(field(s)).into_owned()).unwrap_or_default();
        // Its turn is over, even where its subagents or jobs go on. What it asks then holds up nobody but itself.
        let ends = !row.worker && (group == Group::Idle || group != Group::Needs && matches!(state, None | Some(State::Between)));
        let asks_at = s.filter(|_| ends).and_then(|s| s.asks_at.as_ref());
        // A session that the server of Codex or OpenCode tells about goes on there without its window.
        let in_server =
            served.is_some() || row.alone.as_ref().is_some_and(|a| a.kind == Kind::Codex && a.state.is_some() && a.app.is_empty());
        let tool = match &row.alone {
            Some(a) => a.kind.name().to_owned(),
            None => row.provider.split('/').next().unwrap_or("").to_owned(),
        };
        if let Some(users) = &mut round.users {
            // One that was told to talk to another engine than whodo does.
            let is_away = |pid: &i32| {
                let own = |name: &&str| self.world.variable(*pid, name) != std::env::var(name).ok().filter(|value| !value.is_empty());
                docker::ELSEWHERE.iter().any(own)
            };
            let folders = [row.cwd.as_str(), s.map_or("", |s| &s.cwd)].into_iter().filter(|folder| folder.starts_with('/'));
            let clients = own.iter().filter(|pid| docker::is_docker(&procs[*pid].args) && !is_away(pid));
            let mut user = docker::User {
                folders: folders.map(PathBuf::from).collect(),
                clients: clients.filter_map(|pid| Some((docker::call(&self.world.arguments(*pid))?, round.at - procs[pid].age))).collect(),
                ..docker::User::default()
            };
            if let (Some(since), Some((tail, s))) = (round.unknown, &log)
                && !roots.iter().any(is_away)
            {
                user.named = match s.kind {
                    Kind::OpenCode => s.containers.iter().cloned().collect(),
                    kind => self.names_given(kind, std::iter::once(&tail.path).chain(&children), since),
                };
            }
            users.push(user);
        }
        let agent = Agent {
            limited_by: match tool.as_str() {
                "claude" => limits::name_of("anthropic"),
                "codex" => limits::name_of("openai-codex"),
                _ => s.map_or(String::new(), |s| limits::name_of(&s.provider)),
            },
            may_ask: self.may_ask(row, meta, s, pid.map_or("", |pid| &procs[&pid].args)),
            awake: awake.iter().map(|(_, hold)| *hold).max().unwrap_or_default(),
            over_ssh: above.iter().any(|pid| is_ssh(&procs[pid].args)) && !in_server,
            can_be_visited: alone
                && pid.is_some_and(|pid| above.iter().any(|pid| is_ssh(&procs[pid].args)) || self.world.variable(pid, "TMUX").is_some()),
            ends_with: match &row.alone {
                None => round.paseo.clone(),
                Some(_) if in_server => Some(String::new()),
                Some(a) if !a.app.is_empty() => Some(a.app.clone()).filter(|app| app != tx("another program")),
                Some(_) => {
                    let window = pid.and_then(|pid| self.world.terminal(pid)).and_then(|_| window_of(&above, procs));
                    window.and_then(|app| if app == "Paseo" { round.paseo.clone() } else { Some(app) })
                }
            },
            in_tmp: sys::empties_tmp() && {
                let within = |folder: &str| TMP.iter().any(|tmp| Path::new(folder).starts_with(tmp));
                within(&row.cwd) || s.is_some_and(|s| within(&s.cwd) || s.in_tmp.iter().any(|path| self.in_tree(path)))
            },
            tool,
            id: row.short.clone(),
            full: row.id.clone(),
            server: round.server.clone(),
            alone,
            pid,
            near: row.alone.as_ref().map(|a| a.near.clone()).unwrap_or_default(),
            app: row.alone.as_ref().map(|a| a.app.clone()).unwrap_or_default(),
            name,
            untitled,
            project,
            group,
            doing: text,
            stuck,
            new: served.map_or(group == Group::Idle && attention == Some("finished"), |served| ends && served.new),
            blind: served.is_some_and(|served| served.blind),
            question,
            asks: if ends { of(|s| &s.asks) } else { String::new() },
            went_on: asks_at.zip(ended.as_ref()).map_or(0, |(asked, ended)| (clock::moment(ended) - clock::moment(asked)).max(0)),
            asks_at: asks_at.cloned(),
            wrote: s.and_then(|s| s.wrote.clone()),
            requests: asks,
            ended,
            failing: status == "running" && s.is_some_and(Session::failing),
            plan: s.and_then(|s| s.plan.clone()).map(|(done, all, now)| (done, all, discreet(&now).into_owned())),
            unfinished,
            priced: usd.is_some() || prices,
            jobs: jobs(&own, procs),
            task: of(|s| &s.task),
            asked: of(|s| &s.asked),
            model: base_name(&row.provider).into(),
            thinking: row.thinking.clone(),
            found: row.alone.as_ref().map_or(pid.is_some() || row.closed, |a| a.all),
            closed: row.closed,
            cpu,
            history,
            mem: sum(own.iter().map(|pid| procs[pid].mem)),
            tools: tools.iter().map(|t| t.to_string()).collect(),
            services: services.iter().map(|(label, _, _)| discreet(label).into_owned()).collect(),
            steps: s.map(|s| s.steps.iter().cloned().collect()).unwrap_or_default(),
            note: of(|s| if s.error.is_empty() { &s.note } else { &s.error }),
            quiet,
            context: s.map_or(0, |s| s.context),
            usd,
            today,
            subs_usd,
            subagents: subs,
            subs_total: children.len() + served.map_or(0, |served| served.all_subagents),
            shared: vec![],
            containers: vec![],
            machine: None,
            lost: false,
            watch_only: false,
        };
        log.into_iter().for_each(|log| self.keep(log));
        Some(agent)
    }

    /// In Codex's log a command that waits for a permission looks like one that runs, but then nothing was started for it.
    /// Returns whether a session seems to wait for the user, and if so, whether that is certain.
    #[allow(clippy::too_many_arguments)]
    fn held_up(
        &mut self,
        id: &str,
        s: &Session,
        roots: &[i32],
        started: &[i32],
        among: Option<&(i32, Vec<Work>)>,
        procs: &Procs,
        kids: &HashMap<i32, Vec<i32>>,
    ) -> Option<bool> {
        if s.turn_over || s.never_asks {
            return None;
        }
        let others: Vec<&Work> = among.into_iter().flat_map(|(_, all)| all).filter(|work| work.id != id).collect();
        let host = among.map(|(host, _)| *host);
        let near = host.map_or_else(|| started.to_vec(), |host| tree(host, kids));
        // Codex starts the host of its tools with the first call, whether it may run or not.
        let near: Vec<i32> = near
            .into_iter()
            .filter(|p| !roots.contains(p) && Some(*p) != host)
            .filter(|p| procs.get(p).is_some_and(|p| !p.args.contains("codex-code-mode-host")))
            .collect();
        let mut found = None;
        for (call, (at, tool, detail)) in &s.running {
            let (since, asks) = (clock::seconds_since(at.as_deref()), s.escalated.contains(call));
            if since < 5 {
                continue; // it may just begin
            }
            if s.gated.contains(call) {
                // No process tells about these. Most take less time, if they were allowed.
                if asks || since >= 10 {
                    found = found.max(Some(asks));
                }
                continue;
            }
            if !matches!(tool.as_str(), "bash" | "edit") {
                continue;
            }
            let more: Vec<&String> =
                s.running.iter().filter(|(other, (_, tool, _))| *other != call && tool == "bash").map(|(_, (.., text))| text).collect();
            let known = self.allowed.get(id).is_some_and(|calls| calls.contains(call));
            let (mut ran, mut unclear) = (false, known);
            // Both times are cut to whole seconds. What began a moment before it, like a server for its tools, is not its.
            for p in near.iter().filter(|p| procs[*p].age < since as f64 + 1.5) {
                if others.is_empty() && more.is_empty() && !asks {
                    ran = true;
                    break;
                }
                // Its words tell whose it is, and if two run the same, the folder does.
                let above = std::iter::successors(Some(procs[p].ppid), |p| procs.get(p).map(|p| p.ppid));
                let mut above = above.take_while(|p| near.contains(p)).take(16);
                let all = || more.iter().copied().chain(others.iter().flat_map(|work| &work.commands)).chain([detail]);
                if above.any(|p| all().any(|command| is_said(&procs[&p].args, command))) {
                    continue; // a part of that one
                }
                let said = |command: &String| is_said(&procs[p].args, command);
                let folder = self.world.folder(*p).unwrap_or_default();
                let inside = |cwd: &String| Path::new(&folder).starts_with(cwd);
                let (here, there) = (inside(&s.cwd), others.iter().any(|work| inside(&work.cwd)));
                let twin = more.iter().any(|command| said(command));
                let (mine, theirs) = (said(detail), twin || others.iter().any(|work| work.commands.iter().any(said)));
                match (mine, theirs) {
                    (true, false) => ran = true,
                    (false, true) => {}
                    (false, false) if there && !here => {}
                    // One that has to ask first has not run without a sign of it.
                    (false, false) if asks => unclear = true,
                    _ if twin || here && there || !mine && !more.is_empty() => unclear = true,
                    (true, true) => (ran, unclear) = (ran || here, unclear || !here && !there),
                    (false, false) => ran |= !there,
                }
            }
            if ran {
                // Whatever it does next, this one no longer waits.
                let calls = self.allowed.entry(id.into()).or_default();
                calls.retain(|call| s.running.contains_key(call));
                calls.insert(call.clone());
            } else {
                found = found.max(Some(asks && !unclear));
            }
        }
        found
    }

    /// The app that Paseo's agents and terminals end with: its own, if that has started the daemon and is not told to leave it
    /// running; empty without one. None if its note about the daemon does not fit to what runs.
    fn paseo_app(&self, procs: &Procs) -> Option<String> {
        let read = |path: PathBuf| json::parse(&fs::read(path).ok()?);
        let daemon = read(self.folders.paseo.join("paseo.pid"))?;
        let pid = i32::try_from(daemon["pid"].as_i64()?).ok().filter(|pid| procs.contains_key(pid))?;
        let app = procs[&pid].ppid;
        let started = daemon["desktopManaged"] == true && app > 1;
        let keeps = || read(self.folders.app.clone()).is_some_and(|set| set["settings"]["daemon"]["keepRunningAfterQuit"] == true);
        match started && !keeps() {
            true if !procs.contains_key(&app) => None,
            true => Some("Paseo".into()),
            false => Some(String::new()),
        }
    }

    /// Whether a path in /tmp is in a Git repository there. Each folder is looked at once a minute, and again where none was if
    /// the user wants to know.
    fn in_tree(&self, path: &str) -> bool {
        let Some(tmp) = TMP.iter().map(Path::new).find(|tmp| Path::new(path).starts_with(tmp)) else { return false };
        let (now, mut trees) = (clock::mono(), self.trees.borrow_mut());
        let mut folders = Path::new(path).ancestors().take_while(|folder| *folder != tmp);
        folders.any(|folder| {
            let known = trees.get(folder).filter(|(is_tree, at)| now - at < 60.0 && (*is_tree || !self.again));
            if let Some((is_tree, _)) = known {
                return *is_tree;
            }
            let is_tree = is_repository(folder);
            trees.insert(folder.into(), (is_tree, now));
            is_tree
        })
    }

    /// Which programs run without telling about their sessions.
    fn mute(&self, procs: &Procs) -> Vec<String> {
        let sources = self.sources.iter().chain(self.opencode.iter().map(|(_, source)| source));
        let mute = sources.filter(|source| source.is_mute()).map(|source| source.kind);
        let mute = mute.chain(self.unasked.then_some(Kind::OpenCode)).map(|kind| words::program(kind.name()));
        // A Linux that hides what runs, as some containers do.
        let mute = mute.chain(procs.is_empty().then(|| if sys::MAC { "macOS" } else { "Linux" }.to_owned()));
        // Paseo runs, but its command is not on the PATH.
        let daemon = json::parse(&fs::read(self.folders.paseo.join("paseo.pid")).unwrap_or_default());
        let runs = || daemon.and_then(|d| i32::try_from(d["pid"].as_i64()?).ok()).is_some_and(|pid| procs.contains_key(&pid));
        let paseo = (self.paseo.off == Off::Missing && runs()).then(|| "Paseo".to_owned());
        mute.chain(paseo).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    }

    /// What else keeps the computer busy; `load` is all that no agent causes, and `containers` run in the row called `host`.
    fn others(&mut self, procs: &Procs, taken: &HashSet<i32>, load: f64, host: &str, mut containers: Vec<Container>) -> Vec<Other> {
        let mut rest: IndexMap<String, (f64, Vec<i32>)> = IndexMap::new();
        self.guests.retain(|pid, _| procs.contains_key(pid));
        for (pid, p) in procs.iter().filter(|(pid, _)| !taken.contains(*pid)) {
            let name = other_name(p, procs);
            let name = if name == "macOS" && is_guest(&p.args) { self.guest(*pid) } else { name };
            let (cpu, pids) = rest.entry(name).or_default();
            *cpu += p.cpu / cores();
            pids.push(*pid);
        }
        rest.sort_by(|_, a, _, b| b.0.total_cmp(&a.0));
        let mut big = rest.values().take(6).take_while(|(cpu, _)| *cpu >= 2.0).count();
        // Containers are listed however little they do, for somebody may have left them there.
        if let Some(at) = rest.get_index_of(host).filter(|at| !containers.is_empty() && *at >= big) {
            rest.move_index(at, big);
            big += 1;
        }
        let small = load - sum(rest.values().take(big).map(|(cpu, _)| *cpu));
        let small_pids: Vec<i32> = rest.values().skip(big).flat_map(|(_, pids)| pids).copied().collect();
        // What was listed a moment ago goes on being measured.
        let known = self.history.iter().filter(|(_, (_, used, _))| clock::mono() - used <= 20.0).filter_map(|(key, _)| {
            let (place, _, (cpu, _)) = rest.get_full(key.strip_prefix("other ")?)?;
            (place >= big).then(|| (key.clone(), *cpu))
        });
        for (key, cpu) in known.collect::<Vec<_>>() {
            self.past(&key, cpu);
        }
        let mut rows: Vec<(String, f64, Vec<i32>)> = rest.into_iter().take(big).map(|(name, (cpu, pids))| (name, cpu, pids)).collect();
        if small >= 1.0 {
            rows.push((tx("Kernel and small jobs").into(), small, small_pids));
        }
        if !containers.is_empty() && !rows.iter().any(|(name, ..)| name == host) {
            rows.push((host.into(), 0.0, vec![])); // the program that runs them goes by another name here, with its load
        }
        let row = |(name, cpu, pids): (String, f64, Vec<i32>)| {
            let name = discreet(&name).into_owned(); // a program may call itself as it likes
            Other {
                id: format!("other {name}"),
                containers: if name == host { std::mem::take(&mut containers) } else { vec![] },
                cpu,
                mem: sum(pids.iter().map(|pid| procs[pid].mem)),
                history: self.past(&format!("other {name}"), cpu),
                jobs: jobs(&pids, procs),
                name,
                machine: None,
            }
        };
        rows.into_iter().map(row).collect()
    }

    /// The names that an agent and its subagents gave to containers. Otherwise only the last part of its own log is known, so
    /// these are read whole, unless they have not changed since then.
    fn names_given<'a>(&mut self, kind: Kind, logs: impl Iterator<Item = &'a PathBuf>, since: f64) -> Vec<docker::Named> {
        let mut found = vec![];
        for path in logs {
            let log = self.namings.remove(path).or_else(|| {
                let changed = fs::metadata(path).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
                // What begins in the background may be done after the last word.
                (changed.as_secs_f64() + BACKGROUND + 2.0 >= since).then(|| (Tail::new(path.clone()), Session::new(kind)))
            });
            let Some((mut tail, mut session)) = log else { continue };
            if tail.update(&mut Namings(&mut session)).is_ok() {
                found.extend(session.containers.iter().cloned());
                self.namings.insert(path.clone(), (tail, session));
            }
        }
        found
    }

    /// The containers with the names of those who use them; each agent gets its own.
    fn with_users(&mut self, engine: &Engine, mut users: Vec<docker::User>, agents: &mut [Agent]) -> Vec<Container> {
        if engine.running.is_empty() {
            return vec![];
        }
        let now = clock::now();
        for (user, a) in users.iter_mut().zip(agents.iter()) {
            user.begun = self.begun.iter().filter(|(_, all)| all.contains(&a.full)).map(|(id, _)| id.clone()).collect();
        }
        let starters = docker::starters(&engine.running, &users);
        let begun = engine.running.iter().zip(&starters).filter(|(_, all)| !all.is_empty());
        self.begun = begun.map(|(c, all)| (c.id.clone(), all.iter().map(|i| agents[*i].full.clone()).collect())).collect();
        let one = |(c, used_by): (&docker::Found, Vec<usize>)| {
            let project = c.folders.first().map_or(String::new(), |folder| words::title("", &folder.to_string_lossy()).0);
            let c = Container {
                name: discreet(&c.name).into_owned(),
                image: docker::image(&c.image),
                health: c.health,
                age: (now - c.started).max(0.0),
                cpu: c.cpu,
                mem: c.mem,
                project: discreet(&project).into_owned(),
                used_by: used_by.iter().map(|i| agents[*i].called(agents)).collect(),
            };
            (c, used_by)
        };
        let mut all: Vec<_> = engine.running.iter().zip(docker::users(&engine.running, &users, starters)).map(one).collect();
        // What is ill or busy comes first; the rest stays in its place.
        let is_fine = |c: &Container| !matches!(c.health, Health::Unhealthy | Health::Restarting) && c.cpu.unwrap_or(0.0) < 8.0;
        all.sort_by(|(a, _), (b, _)| (is_fine(a), &a.project, numbered(&a.name)).cmp(&(is_fine(b), &b.project, numbered(&b.name))));
        for (c, used_by) in &all {
            used_by.iter().for_each(|i| agents[*i].containers.push(Container { used_by: vec![], ..c.clone() }));
        }
        all.into_iter().map(|(c, _)| c).collect()
    }

    /// Whose a virtual machine is: on a Mac it runs in a process of the system, but the files it has open are its app's.
    fn guest(&mut self, pid: i32) -> String {
        if let Some(known) = self.guests.get(&pid) {
            return known.clone();
        }
        let files = self.world.open_files(&[pid]);
        let app = |path: &String| Some(path.split_once(".app/")?.0.rsplit_once('/')?.1.to_owned() + tx(" (app)"));
        let found = files.iter().find_map(|(_, path)| app(path).or_else(|| docker::machine_in(path).map(str::to_owned)));
        let Some(found) = found else { return tx("Virtual machine").into() }; // it may have opened nothing yet
        self.guests.insert(pid, found.clone());
        found
    }
}

/// By which name a session that OpenCode's server tells about is kept among the logs. There is no such file.
fn told_by_opencode(id: &str) -> PathBuf {
    PathBuf::from(format!("opencode:{id}"))
}

fn is_guest(args: &str) -> bool {
    args.starts_with("/System/") && args.contains("/com.apple.Virtualization.VirtualMachine")
}

/// What one look keeps while it goes from agent to agent.
struct Round {
    server: String,
    /// The app that Paseo's agents end with, see `paseo_app`.
    paseo: Option<String>,
    midnight: i64,
    units: Vec<(String, i32, String)>,
    /// Processes that belong to an agent.
    taken: HashSet<i32>,
    /// Processes that keep the computer awake for an agent.
    awake: HashSet<i32>,
    /// Whether `Collector::questions` are those of this round.
    asked: bool,
    /// File -> the agents that changed it lately: id -> name.
    edits: BTreeMap<String, IndexMap<String, String>>,
    limits: Option<(String, Vec<Provider>)>,
    /// When the processes were seen, in Unix seconds.
    at: f64,
    /// What each agent has to do with Docker, while containers run there.
    users: Option<Vec<docker::User>>,
    /// Since when there is a container that nobody is known to have started, in Unix seconds.
    unknown: Option<f64>,
}

/// A name and the number at its end, so that the tenth comes after the second.
fn numbered(name: &str) -> (&str, u64) {
    let text = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (text, name[text.len()..].parse().unwrap_or(0))
}

/// Whether a process is Claude Code or Codex.
fn program(args: &str) -> Option<Kind> {
    static PROGRAM: LazyLock<Regex> = LazyLock::new(|| {
        let node = r"\S*node\S* \S*/(claude|codex)(?:\.js)?(?:\s|$)";
        // The name of an app may have spaces, but none before a slash: there the next word would begin.
        let app = r"/(?:[^/]*[^/ ]/)*[^/]*\.app/(?:\S*/)?(claude|codex)(?:\s|$)";
        Regex::new(&format!(r"^(?:(?:\S*/)?(claude|codex)(?:\s|$)|{node}|{app})")).unwrap()
    });
    // Editors and other apps keep what they bring there, and nothing else tells that this is not the end of a word.
    let args = args.replace("/Library/Application Support/", "/Library/Application-Support/");
    let found = PROGRAM.captures(&args)?;
    let name = found.iter().skip(1).flatten().next()?.as_str();
    Some(if name == "claude" { Kind::Claude } else { Kind::Codex })
}

/// What a Codex without a window serves others as. Its command comes first; the words of a prompt do not count.
fn served_as(args: &str) -> Option<&str> {
    let mut words = args.split_whitespace().skip_while(|word| base_name(word).trim_end_matches(".js") != "codex").skip(1);
    while let Some(word) = words.next() {
        let word = match word {
            "-c" | "--config" | "-p" | "--profile" | "--enable" | "--disable" => words.next()?,
            word if word.starts_with('-') => word,
            word => return Some(word).filter(|word| matches!(*word, "app-server" | "mcp-server" | "remote-control")),
        };
        // A value in quotes may have spaces.
        let quoted = |word: &str| word.matches('"').count() % 2 == 1;
        if quoted(word) {
            words.by_ref().find(|word| quoted(word));
        }
    }
    None
}

fn is_server(args: &str) -> bool {
    served_as(args).is_some()
}

/// One that an app, an editor or the user started for itself: whodo can ask only the server at the usual place.
fn serves_an_app(args: &str) -> bool {
    let to = args.split("--listen").nth(1).and_then(|to| to.strip_prefix([' ', '=']));
    let usual = to.is_some_and(|to| to.split(' ').next() == Some("unix://"));
    served_as(args).is_some_and(|served| served != "mcp-server") && !usual
}

/// `ChatGPT` of a program inside /Applications/ChatGPT.app, and whether that is an app to look at.
pub fn bundle(args: &str) -> Option<(&str, bool)> {
    let path = &args[..args.find(".app/")?];
    (path.starts_with('/') && !path.contains(" /")).then(|| (base_name(path), !path.contains("/Library/")))
}

/// The app that such a server is part of, or that started it.
fn app_around(pid: i32, procs: &Procs) -> String {
    let above = std::iter::successors(Some(pid), |pid| procs.get(pid).map(|p| p.ppid).filter(|parent| *parent > 1)).take(16);
    let above: Vec<&str> = above.filter_map(|pid| procs.get(&pid)).map(|p| p.args.as_str()).collect();
    // Elsewhere than on a Mac only the program that started it has a name.
    let parent = || above.get(1).map(|args| base_name(args.split(' ').next().unwrap_or_default()));
    // What lies in a Library folder was brought by an app and has no window.
    let bundles = || above.iter().filter_map(|args| bundle(args));
    let name = bundles().find(|(_, own)| *own).or_else(|| bundles().next()).map(|(name, _)| name).or_else(parent).unwrap_or_default();
    shown(name).unwrap_or_else(|| tx("another program").into())
}

/// The name of an app, if it is one that can be shown.
fn shown(name: &str) -> Option<String> {
    let fine = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || " .-_".contains(c)) && discreet(name) == name;
    fine.then(|| clip(name, 20).into())
}

/// Whether a process was started with a command, whatever a shell made of its quotes. If something is hidden in the command,
/// the same is hidden in what the process says.
fn is_said(args: &str, command: &str) -> bool {
    let bare = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let words: String = bare(command).chars().take(60).collect();
    let within = |args: &str| {
        let args = bare(args);
        // A short one may be part of other words.
        if words.len() >= 8 { args.contains(&words) } else { !words.is_empty() && args.ends_with(&words) }
    };
    within(args) || command.contains("•••") && within(&discreet(args))
}

/// What the providers in Paseo's settings are: a second account of Claude Code `extends` the first one, and may have a folder of
/// its own.
fn derived(providers: &Value, home: &Path) -> HashMap<String, (String, Option<PathBuf>)> {
    let about = |id: &String| {
        let above = |id: &&str| Some(str_of(&providers[*id], "extends")).filter(|id| !id.is_empty());
        let line: Vec<&str> = std::iter::successors(Some(id.as_str()), above).take(8).collect();
        let base = line.last().copied().unwrap_or(id);
        let name = if base == "codex" { "CODEX_HOME" } else { "CLAUDE_CONFIG_DIR" };
        let folder = line.iter().find_map(|id| providers[*id]["env"][name].as_str());
        let folder = folder.map(|folder| folder.strip_prefix("~/").map_or_else(|| folder.into(), |rest| home.join(rest)));
        (id.clone(), (base.to_owned(), folder))
    };
    providers.as_object().into_iter().flat_map(|all| all.keys()).map(about).collect()
}

/// The log of a session of Claude Code, below its folder.
fn log_in(folder: &Path, id: &str) -> Option<PathBuf> {
    let projects = crate::paths::entries(folder.join("projects"));
    projects.into_iter().map(|project| project.join(format!("{id}.jsonl"))).find(|path| path.is_file())
}

/// The same, remembered: there may be many projects.
fn claude_log(found: &mut HashMap<String, (Option<PathBuf>, f64)>, folder: &Path, id: &str) -> Option<PathBuf> {
    if !UUID.find(id).is_some_and(|m| m.as_str() == id) {
        return None;
    }
    let (now, key) = (clock::mono(), format!("{}/{id}", folder.display()));
    if let Some((path, at)) = found.get_mut(&key).filter(|(path, at)| path.as_ref().map_or(now - *at <= 3.0, |path| path.is_file())) {
        if path.is_some() {
            *at = now;
        }
        return path.clone();
    }
    let path = log_in(folder, id);
    found.insert(key, (path.clone(), now));
    path
}

/// What a session without Paseo asks for, if its log has a single call that can be meant.
fn asked_for(state: Option<State>, s: &Session) -> Option<Request> {
    let mut calls = s.running.iter().filter(|(_, (_, tool, _))| match state {
        Some(State::Question) => tool == "ask",
        Some(State::Permission) => true,
        _ => false,
    });
    let (Some((call, (_, tool, detail))), None) = (calls.next(), calls.next()) else { return None };
    // A subagent's request is not in this log.
    let text = if tool == "task" {
        ""
    } else {
        s.commands.get(call).map(|command| &command.text).or_else(|| s.questions.get(call)).unwrap_or(detail)
    };
    (!text.is_empty()).then(|| Request {
        id: String::new(),
        tool: String::new(),
        text: text.into(),
        complete: false,
        checking: false,
        input: String::new(),
    })
}

/// Whether omp may stop to ask for a permission, from how it was started and from its settings, those of the project first.
fn omp_asks(args: &str, settings: &[String]) -> Option<bool> {
    // These ask in every mode: a tool with a rule of its own, and a restricted folder.
    static RULES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?m)^[^#\n]*?(\w+)["']?:\s*["']?prompt["']?\s*(?:$|[,}#])|^[^#\n]*\brestrictedFolders["']?:\s*(?:\[\s*[^\]\s]|\n\s+-)"#,
        )
        .unwrap()
    });
    static STARTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"--approval-mode[ =]([a-z-]+)").unwrap());
    static SET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m)^[^#\n]*\bapprovalMode["']?:\s*["']?([a-z-]+)"#).unwrap());
    let mode = |pattern: &Regex, text: &str| Some(pattern.captures(text)?[1].to_owned());
    if settings.iter().any(|text| RULES.captures_iter(text).any(|m| m.get(1).is_none_or(|key| key.as_str() != "whenPolicy"))) {
        return Some(true);
    }
    if ["--yolo", "--auto-approve"].iter().any(|word| args.contains(word)) {
        return Some(false);
    }
    let set = || settings.iter().find_map(|text| mode(&SET, text));
    match mode(&STARTED, args) {
        Some(mode) => Some(mode != "yolo"),
        None if args.contains("--config") => None,
        None => match set() {
            Some(mode) => Some(mode != "yolo"),
            None if args.contains(" acp") => Some(true), // an editor is asked for more, unless it was told otherwise
            None => (!settings.is_empty()).then_some(false),
        },
    }
}

/// Whether a rule of OpenCode's settings asks for a permission, those of the project included. Without one it asks only before it
/// reads a file with passwords.
fn opencode_asks(own_settings: &Path, cwd: &str) -> bool {
    static ASKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m):\s*["']?ask["']?\s*(?:$|[,}])"#).unwrap());
    let asks = |file: PathBuf| settings(file).is_some_and(|text| ASKS.is_match(&text));
    let set = |folder: &Path| ["opencode.json", "opencode.jsonc"].into_iter().any(|name| asks(folder.join(name)));
    let agents = |folder: &Path| {
        let all = ["agent", "agents"].into_iter().flat_map(|name| crate::paths::entries(folder.join(name)));
        all.into_iter().any(|file| file.extension().is_some_and(|end| end == "md") && asks(file))
    };
    let own = |folder: &Path| set(folder) || agents(folder);
    let managed = Path::new(if sys::MAC { "/Library/Application Support/opencode" } else { "/etc/opencode" });
    own(managed) || own(own_settings) || Path::new(cwd).ancestors().any(|folder| set(folder) || own(&folder.join(".opencode")))
}

/// A program that keeps the computer awake, for the one that it runs or that has started it.
fn stays_up(args: &str) -> bool {
    matches!(program_name(args), "caffeinate" | "systemd-inhibit" | "gnome-session-inhibit")
}

/// The processes that a process descends from, the nearest first.
fn above(pid: i32, procs: &Procs) -> Vec<i32> {
    // In a container the first process of all may be one that says nothing about the others.
    let parent = |pid: &i32| procs.get(pid).map(|p| p.ppid).filter(|pid| *pid > 1 && procs.contains_key(pid));
    std::iter::successors(parent(&pid), parent).take(64).collect()
}

/// Whether such a program, started by an agent, keeps the computer awake for it and not for a command that it runs. On a Mac
/// `caffeinate` becomes the command, and what is below that keeps the computer awake for it.
fn is_for_it(args: &str) -> bool {
    program_name(args) == "caffeinate" || args.contains(" sleep ")
}

/// Whether `caffeinate` was told for how long.
fn has_end(args: &str) -> bool {
    let mut flags = args.split_whitespace().skip(1).take_while(|word| word.starts_with('-'));
    program_name(args) == "caffeinate" && flags.any(|word| word.contains('t'))
}

/// The process whose end `caffeinate -w` waits for.
fn waits_for(args: &str) -> Option<i32> {
    static WAITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s-[a-z]*w\s*(\d+)").unwrap());
    WAITS.captures(args)?[1].parse().ok()
}

/// What ends with an SSH connection has one of these above it.
fn is_ssh(args: &str) -> bool {
    program_name(args).starts_with("sshd") || program_name(args) == "dropbear" || args.contains("be-child ssh")
}

/// `caffeinate -i` without anything to wait for: it goes on until the user ends it.
fn keeps_on(args: &str) -> bool {
    match program_name(args) {
        "caffeinate" => args.split_whitespace().skip(1).all(|word| word.starts_with('-') && !word.contains(['t', 'w'])),
        "systemd-inhibit" => args.ends_with("sleep infinity"),
        _ => false,
    }
}

fn is_question(tool: &str) -> bool {
    static ASK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bask").unwrap());
    ASK.is_match(tool)
}

/// The program of an agent of Paseo, or the name that its settings have for one.
fn provider_of<'a>(row: &'a Row, meta: &'a Value) -> &'a str {
    Some(str_of(meta, "provider")).filter(|p| !p.is_empty()).unwrap_or_else(|| row.provider.split('/').next().unwrap_or(""))
}

/// How long a result that nobody has looked at is news, in seconds: from Friday to Monday.
pub const NEWS: f64 = 3.0 * 86400.0;

/// Whether somebody has gone on with an agent of Paseo outside of it, as in a terminal: what an agent does in Paseo, Paseo notes as
/// its last activity.
fn went_on(s: &Session, meta: &Value) -> bool {
    let last = json::stamp(meta, "lastActivityAt").map(clock::moment);
    // What is written after its end, or after it has failed, is no work.
    let latest = if s.turn_over || s.closed || !s.error.is_empty() { &s.ended } else { &s.when };
    latest.as_deref().zip(last).is_some_and(|(at, last)| clock::moment(at) > last + 5)
}

/// The logs of a session's subagents.
fn children_of(kind: Kind, log: &Path) -> Vec<PathBuf> {
    let base = log.with_extension("");
    if kind != Kind::Claude {
        return child_logs(&base);
    }
    // The agents of a workflow have a folder for each run, with a journal in it.
    let base = base.join("subagents");
    let runs = crate::paths::entries(base.join("workflows"));
    let all = child_logs(&base).into_iter().chain(runs.iter().flat_map(|run| child_logs(run)));
    all.filter(|path| !path.ends_with("journal.jsonl")).collect()
}

/// The logs of omp's sessions that each process has open, at least one, the latest first.
fn held_sessions(folders: &Folders, files: &[(i32, String)]) -> HashMap<i32, Vec<PathBuf>> {
    static HELD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"^(.*/sessions/[^/]+/[^/]*{0})(?:\.jsonl$|/)|/session-owners/({0})\.lock$", UUID.as_str())).unwrap()
    });
    let own = RefCell::new(None);
    let mut logs: HashMap<i32, Vec<PathBuf>> = HashMap::new();
    for (pid, path) in files {
        let Some(found) = HELD.captures(path) else { continue };
        if let Some(log) = found.get(1) {
            logs.entry(*pid).or_default().push(format!("{}.jsonl", log.as_str()).into());
        } else if let Some(id) = found.get(2) {
            // An idle omp may hold only this.
            let end = format!("{}.jsonl", id.as_str());
            let mut own = own.borrow_mut();
            let all = own.get_or_insert_with(|| {
                let all = folders.omp().into_iter().flat_map(|folder| crate::paths::entries(folder.join("sessions")));
                all.flat_map(crate::paths::entries).collect::<Vec<_>>()
            });
            let log = all.iter().find(|p| p.to_string_lossy().ends_with(&end));
            // Before the first answer there is no file yet, but its history may know the session.
            let none = || Path::new(path).with_file_name(&end);
            logs.entry(*pid).or_default().push(log.cloned().unwrap_or_else(none));
        }
    }
    let changed = |path: &PathBuf| fs::metadata(path).and_then(|m| m.modified()).ok();
    let latest = |paths: Vec<PathBuf>| {
        // One without a file yet comes last.
        let mut paths: Vec<_> = paths.into_iter().map(|p| (changed(&p), p)).collect();
        paths.sort_by(|a, b| b.cmp(a));
        paths.dedup();
        paths.into_iter().map(|(_, path)| path).collect::<Vec<_>>()
    };
    logs.into_iter().map(|(pid, paths)| (pid, latest(paths))).filter(|(_, paths)| !paths.is_empty()).collect()
}

/// The same from omp's own notes: for every terminal it writes down the session that was opened there last.
fn noted_sessions(folders: &Folders, terminals: &HashMap<i32, String>, procs: &Procs) -> HashMap<i32, PathBuf> {
    let omp = folders.omp();
    let note = |folder: &PathBuf, terminal: &str, age: f64| {
        let note = folder.join("terminal-sessions").join(terminal.replace('/', "-"));
        let at = fs::metadata(&note).and_then(|m| m.modified()).ok()?;
        if at.elapsed().unwrap_or_default().as_secs_f64() >= age + 5.0 {
            return None; // from an omp that ran there before
        }
        let text = fs::read_to_string(note).ok()?;
        let (cwd, rest) = text.split_once('\n')?;
        Some((at, Path::new(cwd).join(rest.lines().next()?)))
    };
    let latest = |(pid, terminal): (&i32, &String)| {
        let age = procs.get(pid)?.age;
        // Of several in one terminal, all but one suspended, only the youngest can have opened the last session there.
        let younger = |(other, there): (&i32, &String)| other != pid && there == terminal && procs.get(other).is_some_and(|p| p.age < age);
        if terminals.iter().any(younger) {
            return None;
        }
        let (_, path) = omp.iter().filter_map(|folder| note(folder, terminal, age)).max()?;
        UUID.is_match(&path.file_name()?.to_string_lossy()).then_some((*pid, path))
    };
    terminals.iter().filter_map(latest).collect()
}

/// Paseo's database if its records of agents are in there and this program knows how. A copy that nobody has open is left
/// alone: opening it would leave files behind.
fn records(paseo: &Path) -> Option<rusqlite::Connection> {
    let path = paseo.join("paseo.db");
    if !paseo.join("paseo.db-shm").is_file() {
        return None;
    }
    let db = database(&path).ok()?;
    let reader: i64 = db.query_row("select min_reader_version from schema_versions where module = 'agents'", [], |row| row.get(0)).ok()?;
    // Set once it has taken over the files, which may still be there.
    let moved = db.query_row("select 1 from agent_storage_meta where key = 'legacy_json_import_v1'", [], |_| Ok(())).is_ok();
    (reader <= 2 && moved).then_some(db)
}

/// A database of another program, only to read.
fn database(path: &Path) -> rusqlite::Result<rusqlite::Connection> {
    let how = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = rusqlite::Connection::open_with_flags(path, how)?;
    db.busy_timeout(Duration::from_secs(3))?;
    Ok(db)
}

/// What the user wrote in a session of omp that has no log yet, and when: that is in its history at once. Commands to omp
/// itself and to the shell are no message.
fn first_words(folders: &Folders, log: &Path) -> Option<(String, i64)> {
    let id = UUID.find_iter(log.file_name()?.to_str()?).last()?;
    let read = |history: &Path| -> rusqlite::Result<(String, i64)> {
        let find = "select prompt, created_at from history where session_id = ?1 and substr(prompt, 1, 1) not in ('/', '!', '$') \
                    order by created_at desc, id desc limit 1";
        database(history)?.query_row(find, [id.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))
    };
    let all = folders.omp().into_iter().map(|folder| folder.join("history.db")).filter(|history| history.is_file());
    all.filter_map(|history| read(&history).ok()).max_by_key(|(_, at)| *at)
}

/// (name, process, session) of what omp runs in the background.
fn services(db: &Path) -> Vec<(String, i32, String)> {
    let read = || -> rusqlite::Result<Vec<(String, i32, String)>> {
        let db = database(db)?;
        let mut all = db.prepare("select label, pid, owner from units where pid is not null and owner is not null")?;
        let rows = all.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.flatten().collect())
    };
    if db.is_file() { read().unwrap_or_default() } else { vec![] }
}

/// What Paseo calls this computer in its links, or nothing.
fn server_id(paseo: &Path) -> String {
    let id = fs::read_to_string(paseo.join("server-id")).unwrap_or_default();
    crate::text::first(&id, 200).trim().into()
}

/// The sum that Paseo knows for agents whose logs have no prices.
fn paseo_cost(meta: &Value) -> Option<f64> {
    let cost = list(&meta["sessionMetrics"]).find(|m| m["label"] == "Cost")?;
    json::text(&cost["value"]).strip_prefix('$')?.replace(',', "").parse().ok().filter(|usd: &f64| usd.is_finite())
}

static CUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[…(\d+)ch elided…\]").unwrap());

/// All of the call that omp `asked` for, if only one of these can be meant: with what else the command was called with, and
/// uncut. After 2000 characters a mark says how many are missing.
fn meant<'a>(asked: &str, commands: impl Iterator<Item = &'a logs::Command>) -> Option<String> {
    let mark = CUT.captures(asked);
    let place = mark.as_ref().map_or(asked.len()..asked.len(), |mark| mark.get(0).unwrap().range());
    let (head, rest) = (&asked[..place.start], &asked[place.end..]);
    let size = |text: &str| text.encode_utf16().count(); // as JavaScript counts
    let missing = mark.map_or(0, |mark| mark[1].parse().unwrap_or(usize::MAX));
    let mut calls = commands.filter(|c| c.text.starts_with(head) && size(&c.text) - size(head) == missing).map(|c| (&c.text, &c.more));
    let (text, more) = calls.next()?;
    let is_clear = !head.is_empty() && !CUT.is_match(rest) && calls.all(|other| other == (text, more));
    is_clear.then(|| format!("{text}{rest}{more}"))
}

/// The text of a permission request that Paseo names only by its tool, if the log has a single call that may be meant; since
/// when that runs; and the whole call, if the text tells what it does, as for a command. What an edit would write is not shown.
fn unsaid(tool: &str, session: Option<&Session>) -> (String, Option<String>, String) {
    let running = || session.into_iter().flat_map(|s| &s.running);
    if running().any(|(_, (_, name, _))| name == "task") {
        return (tool.into(), None, String::new());
    }
    let mut calls = running().filter(|(_, (_, name, _))| name == claude_tool(tool));
    let (Some((call, (began, _, detail))), None) = (calls.next(), calls.next()) else {
        return (tool.into(), None, String::new());
    };
    match session.and_then(|s| s.commands.get(call)).filter(|command| !command.text.is_empty()) {
        Some(command) => (command.text.clone(), began.clone(), command.input.clone()),
        None => (format!("{tool} {detail}"), began.clone(), String::new()),
    }
}

#[cfg(test)]
mod tests;
