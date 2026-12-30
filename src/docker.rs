//! Docker's containers, as its engine tells them, and whose they are. whodo only reads there.
//!
//! It must never start an engine, nor keep one from stopping:
//! - On a Mac the engine runs in a virtual machine that Docker stops while no container runs. A question may start it again or
//!   keep it awake; listening to its events does neither.
//! - On Linux the system may listen in the place of the engine, and start it for whoever connects. An engine that is about to
//!   stop accepts nobody any more, but the system keeps the connection, and starts it again as soon as it has stopped.
//!
//! So whodo connects only once it has just seen the engine run and the system is not stopping it, for its events and for the
//! list of what runs; and once that has just answered, for how busy they are. When the engine ends one of these connections, it
//! is left alone until it was seen again. Where a virtual machine may fall asleep, only the one for events is open while no
//! container runs.

use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use memchr::memmem::find;
use regex::Regex;
use serde_json::Value;

use crate::json::{self, list, str_of};
use crate::lang::tx;
use crate::model::Health;
use crate::paths::{HOME, base_name, entries, is_repository};
use crate::sys::{self, MAC, Procs, cores};
use crate::text::first;
use crate::words::{discreet, program_name};

mod commands;
pub use commands::{Call, ELSEWHERE, call, is_docker, named};

/// A container that runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub image: String,
    pub health: Health,
    /// Unix seconds.
    pub created: f64,
    pub started: f64,
    /// The project that it was started in, or else those whose files it uses.
    pub folders: Vec<PathBuf>,
    /// It was started in there, by Compose or as a dev container: all who work on that project use it.
    pub placed: bool,
    /// That is a Git repository. One within it, as a worktree may be, is a project of its own.
    pub repository: bool,
    /// Share of the computer, and GB, as far as they are known.
    pub cpu: Option<f64>,
    pub mem: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Engine {
    /// The row of the list that its processes are in.
    pub host: String,
    pub running: Vec<Found>,
}

/// A name that a command gave to a container, and the Unix seconds between which that was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub name: String,
    pub image: String,
    pub from: f64,
    pub until: f64,
}

/// A command that starts a container for an agent. Without a name Docker makes one up.
struct Launch<'a> {
    agent: usize,
    name: Option<&'a str>,
    image: &'a str,
    from: f64,
    until: f64,
}

/// What an agent has to do with Docker.
#[derive(Clone, Debug, Default)]
pub struct User {
    pub folders: Vec<PathBuf>,
    /// The commands of Docker that run for it, and when they began.
    pub clients: Vec<(Call, f64)>,
    pub named: Vec<Named>,
    /// The ids of containers it is known to have started.
    pub begun: Vec<String>,
}

/// Between two looks at how busy they are, and before the engine is tried again. Tests do not wait that long.
const EVERY: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 3000 });
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 5000 });
/// While containers run, the list is asked for again after this time: an event may have been missed, or the engine may hang.
const OLD: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });
/// How long an answer may take, and all about how busy they are; and when a list that is late is not waited for any more.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
const MEASURING: Duration = Duration::from_millis(if cfg!(test) { 400 } else { 2000 });
const LATE: Duration = Duration::from_secs(60);
/// How many are measured at a time; if there are more, they take turns.
const MEASURED: usize = 40;
/// Bytes; no list is longer.
const MOST: usize = 32 << 20;

/// `{"type":["container"],"event":["start","stop","die","pause","unpause","rename","health_status"]}`
const EVENTS: &str = "/events?filters=%7B%22type%22%3A%5B%22container%22%5D%2C%22event%22%3A%5B%22start%22%2C%22stop%22%2C%22die%22%2C\
                      %22pause%22%2C%22unpause%22%2C%22rename%22%2C%22health_status%22%5D%7D";

#[derive(Default)]
struct Shared {
    /// Where the engine listens, what tells it from the one before it, and since when it was known to run when it was seen last.
    /// None: it does not.
    runs: Option<(PathBuf, u64, Instant)>,
    engine: Engine,
    /// When it told the list last.
    at: Option<Instant>,
    /// There is a whole answer, even if it is that there is no engine.
    told: bool,
}

#[derive(Default)]
struct Watch {
    shared: Mutex<Shared>,
    news: Condvar,
}

impl Watch {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn seen(&self, runs: Option<(PathBuf, u64, Instant)>) {
        let mut shared = self.shared();
        let which = |runs: &Option<(PathBuf, u64, Instant)>| runs.as_ref().map(|(socket, engine, _)| (socket.clone(), *engine));
        if which(&shared.runs) != which(&runs) {
            *shared = Shared::default(); // what another one has told
        }
        shared.runs = runs;
        self.news.notify_all();
    }

    /// Whether this is still the engine that is meant.
    fn means(shared: &Shared, socket: &Path, engine: u64) -> bool {
        shared.runs.as_ref().is_some_and(|(meant, its, _)| meant == socket && *its == engine)
    }

    /// `at`: when it told the list. `whole`: nothing about it is still to be measured.
    fn tell(&self, (socket, engine): (&Path, u64), all: Engine, at: Instant, whole: bool) {
        let mut shared = self.shared();
        if Self::means(&shared, socket, engine) {
            (shared.engine, shared.at) = (all, Some(at));
            shared.told |= whole;
            self.news.notify_all();
        }
    }

    fn run(&self) {
        // An engine has to be seen after this to be tried again.
        let mut since = None;
        loop {
            let (socket, engine) = {
                let mut shared = self.shared();
                loop {
                    match &shared.runs {
                        Some((socket, engine, seen)) if since.is_none_or(|since| *seen > since) => break (socket.clone(), *engine),
                        _ => shared = self.news.wait(shared).unwrap_or_else(|broken| broken.into_inner()),
                    }
                }
            };
            let mut heard = false;
            let well = !sys::is_ending(engine as i32) && self.listen((&socket, engine), &mut heard).is_ok();
            if !heard {
                self.tell((&socket, engine), Engine::default(), Instant::now(), true);
            }
            since = Some(Instant::now() + if well { Duration::ZERO } else { PAUSE }); // well: another one is meant now
        }
    }

    /// Listen to an engine until it ends the connection, or is no longer the one that is meant.
    fn listen(&self, from: (&Path, u64), heard: &mut bool) -> io::Result<()> {
        let socket = from.0;
        // Both at once: later the engine may already be about to stop.
        let (mut events, mut talk, mut busy) = (Talk::begin(socket)?, Some(Talk::begin(socket)?), None);
        // What happens between this and the list is told as well.
        events.ask(&format!("{EVENTS}&since={}", crate::clock::now() as i64 - 1))?;
        let end = Instant::now() + PATIENCE;
        while head(&events.left)?.is_none() {
            events.read_on(end)?;
        }
        if !head(&events.left)?.is_some_and(|(head, _)| is_yes(&head)) {
            return Err(odd());
        }
        let (host, sleeps) = (host(socket), MAC || is_desktop(socket));
        let (mut running, mut listed, mut spent, mut next) = (vec![], Instant::now(), HashMap::new(), 0);
        // Whether the list has to be asked for, and when something happened last.
        let (mut asks, mut happened) = (true, Instant::now());
        // Two values make the first load, so the second comes soon.
        let (mut wait, mut whole) = (EVERY / 3, false);
        loop {
            if asks || !running.is_empty() && listed.elapsed() >= OLD {
                match ask_list(&mut talk, socket) {
                    Err(e) if is_late(&e) => asks = true, // it is waited for in the next round
                    said => {
                        let (asked, said) = said?;
                        // It has just answered, so another connection starts nothing.
                        let runs = list(&said).next().is_some();
                        busy = busy.filter(|busy: &Talk| runs && !busy.waits(PATIENCE));
                        if runs && busy.is_none() {
                            busy = Some(Talk::begin(socket)?);
                        }
                        let mut now = found_in(&said, crate::clock::now());
                        for c in &mut now {
                            if let Some(old) = running.iter().find(|old: &&Found| old.id == c.id) {
                                (c.cpu, c.mem) = (old.cpu, old.mem);
                            }
                        }
                        (running, listed, *heard) = (now, Instant::now(), true);
                        asks = asked < happened; // that does not tell what has happened since
                    }
                }
            }
            if *heard {
                self.tell(from, Engine { host: host.clone(), running: running.clone() }, listed, running.is_empty());
                if let Some(busy) = &mut busy {
                    match measure(busy, &mut running, &mut spent, &mut next) {
                        Err(e) if is_late(&e) => {} // that one too
                        measured => measured?,
                    }
                    self.tell(from, Engine { host: host.clone(), running: running.clone() }, listed, whole);
                } else if !asks {
                    talk = talk.filter(|_| !sleeps); // nothing but listening then
                }
                (wait, whole) = if whole { (EVERY, true) } else { (wait, true) };
            }
            if events.news(wait)? {
                (asks, wait) = (true, EVERY);
                // The containers of a project start one after the other. An engine that is about to stop ends its events now.
                let end = Instant::now() + MEASURING;
                while events.news(Duration::from_millis(500))? && Instant::now() < end {}
                happened = Instant::now();
            }
            if !Self::means(&self.shared(), socket, from.1) {
                return Ok(());
            }
        }
    }
}

static WATCH: LazyLock<&'static Watch> = LazyLock::new(|| {
    let watch: &Watch = Box::leak(Box::default());
    std::thread::spawn(|| watch.run());
    watch
});

/// Tell the listener which processes there were at that time: from them it knows whether the engine runs.
pub fn seen(procs: &Procs, at: Instant) {
    WATCH.seen(socket().and_then(|socket| Some((runs(&socket, procs)?, socket))).map(|(engine, socket)| (socket, engine, at)));
}

/// The containers that ran a moment ago.
pub fn engine() -> Engine {
    let shared = WATCH.shared();
    // The list is new every 20 seconds, unless the engine hangs.
    let is_new = shared.runs.is_some() && shared.at.is_some_and(|at| at.elapsed() < Duration::from_secs(60));
    if is_new { shared.engine.clone() } else { Engine::default() }
}

/// Wait a moment for the first answer, when there will be no other look.
pub fn wait() {
    let shared = WATCH.shared();
    let _ = WATCH.news.wait_timeout_while(shared, Duration::from_secs(3), |shared| shared.runs.is_some() && !shared.told);
}

/// What tells the engine that listens there from others, if it runs, so that a connection starts nothing.
fn runs(socket: &Path, procs: &Procs) -> Option<u64> {
    static MACHINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:\S*/)?com\.docker\.(?:virtualization|krun|hyperkit)(?:\s|$)|^\S*qemu-system\S* .*docker-desktop").unwrap()
    });
    let real = fs::canonicalize(socket).unwrap_or_else(|_| socket.into());
    let mut all = procs.iter();
    if is_desktop(&real) {
        // Docker Desktop is there without its virtual machine while it saves power.
        return all.find(|(_, p)| MACHINE.is_match(&p.args)).map(|(pid, _)| *pid as u64);
    }
    if MAC {
        return fs::metadata(&real).ok().map(|about| about.ino()); // nobody but the engine itself listens there
    }
    // There may be several, each as another user.
    let is_it =
        |(pid, p): &(&i32, &sys::Proc)| program_name(&p.args) == "dockerd" && sys::owner(format!("/proc/{pid}")) == sys::owner(&real);
    all.find(is_it).map(|(pid, _)| *pid as u64)
}

/// Whether Docker Desktop listens there, for the engine in its virtual machine.
fn is_desktop(socket: &Path) -> bool {
    let real = fs::canonicalize(socket).unwrap_or_else(|_| socket.into());
    real.to_string_lossy().contains(if MAC { "/.docker/" } else { "/.docker/desktop/" })
}

/// Where the engine listens that the user's `docker` command talks to; None if that is on another computer.
fn socket() -> Option<PathBuf> {
    let set = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    let local = |host: &str| host.strip_prefix("unix://").map(PathBuf::from).filter(|path| path.exists());
    if let Some(host) = set("DOCKER_HOST") {
        return local(&host);
    }
    let folder = set("DOCKER_CONFIG").map_or_else(|| HOME.join(".docker"), PathBuf::from);
    let read = |path: PathBuf| json::parse(&fs::read(path).ok()?);
    let context = set("DOCKER_CONTEXT").or_else(|| Some(str_of(&read(folder.join("config.json"))?, "currentContext").to_owned()));
    if let Some(context) = context.filter(|name| !name.is_empty() && name != "default") {
        let mut all = entries(folder.join("contexts/meta")).into_iter().filter_map(|one| read(one.join("meta.json")));
        return local(str_of(&all.find(|about| about["Name"] == *context)?["Endpoints"]["docker"], "Host"));
    }
    [PathBuf::from("/var/run/docker.sock"), HOME.join(".docker/run/docker.sock")].into_iter().find(|path| path.exists())
}

/// The row of the list with the program that runs the engine.
fn host(socket: &Path) -> String {
    let real = fs::canonicalize(socket).unwrap_or_else(|_| socket.into());
    let real = real.to_string_lossy();
    let apps = [("/.docker/", "Docker"), ("/.orbstack/", "OrbStack"), ("/.rd/", "Rancher Desktop")];
    match apps.iter().find(|(folder, _)| MAC && real.contains(folder)) {
        Some((_, app)) => format!("{app}{}", tx(" (app)")),
        None => machine_in(&real).unwrap_or("Docker").into(),
    }
}

/// The program whose virtual machine this path or command line is about, if that is none of an app of a Mac.
pub fn machine_in(text: &str) -> Option<&'static str> {
    [("/.colima/", "Colima"), ("/.lima/", "Lima"), ("/docker-desktop/", "Docker")]
        .into_iter()
        .find(|(folder, _)| text.contains(folder))
        .map(|(_, name)| name)
}

/// A connection to the engine, on which one question follows the other.
struct Talk {
    stream: UnixStream,
    /// What has come and was not looked at yet.
    left: Vec<u8>,
    /// What was asked for and has not been answered yet, and since when.
    owed: Option<(String, Instant)>,
}

impl Talk {
    fn begin(socket: &Path) -> io::Result<Talk> {
        let stream = crate::direct::connected(socket)?;
        stream.set_write_timeout(Some(PATIENCE))?;
        Ok(Talk { stream, left: vec![], owed: None })
    }

    fn ask(&mut self, path: &str) -> io::Result<()> {
        self.owed = Some((path.into(), Instant::now()));
        self.stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: docker\r\nUser-Agent: whodo\r\n\r\n").as_bytes())
    }

    /// Whether an answer has been due for longer than this.
    fn waits(&self, time: Duration) -> bool {
        self.owed.as_ref().is_some_and(|(_, since)| since.elapsed() > time)
    }

    /// Ask, unless that was done before, and wait for the whole answer; None if the engine says no.
    fn answer(&mut self, path: &str, end: Instant) -> io::Result<Option<Value>> {
        if self.owed.is_none() {
            self.ask(path)?;
        }
        let Some(said) = self.heard(end)? else { return Ok(None) };
        json::parse(&said).map(Some).ok_or_else(odd)
    }

    fn heard(&mut self, end: Instant) -> io::Result<Option<Vec<u8>>> {
        loop {
            if let Some((length, said)) = whole(&self.left)? {
                self.left.drain(..length);
                self.owed = None;
                return Ok(said);
            }
            if self.left.len() > MOST {
                return Err(odd());
            }
            self.read_on(end)?;
        }
    }

    /// Whether events come within this time.
    fn news(&mut self, wait: Duration) -> io::Result<bool> {
        self.left.clear();
        match self.read_on(Instant::now() + wait) {
            // An engine that is about to stop says that there will be no more, before it ends the connection.
            Ok(()) if self.left.ends_with(b"0\r\n\r\n") => Err(ErrorKind::UnexpectedEof.into()),
            Ok(()) => Ok(true),
            Err(e) if is_late(&e) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Wait for more, until then.
    fn read_on(&mut self, end: Instant) -> io::Result<()> {
        let mut buffer = [0; 16384];
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            // A Mac refuses this once the other end is closed; then nothing has to be waited for.
            let _ = self.stream.set_read_timeout(Some(left));
            match self.stream.read(&mut buffer) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    self.left.extend_from_slice(&buffer[..n]);
                    return Ok(());
                }
                // On Linux a wait with an end is over as soon as any program that whodo has started ends.
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// The first answer in these bytes, if it is there to its end: how long it is, and what it says, unless that is a no.
fn whole(all: &[u8]) -> io::Result<Option<(usize, Option<Vec<u8>>)>> {
    let Some((head, mut at)) = head(all)? else { return Ok(None) };
    let mut said = vec![];
    if head.contains("\r\ntransfer-encoding: chunked") {
        loop {
            let Some(end) = find(&all[at..], b"\r\n") else { return Ok(None) };
            let size = std::str::from_utf8(&all[at..at + end]).ok().and_then(|size| usize::from_str_radix(size, 16).ok());
            let size = size.filter(|size| *size <= MOST && said.len() + size <= MOST).ok_or_else(odd)?;
            let from = at + end + 2;
            let Some(part) = all.get(from..from + size + 2) else { return Ok(None) }; // behind each part a line ends
            said.extend_from_slice(&part[..size]);
            at = from + size + 2;
            if size == 0 {
                break;
            }
        }
    } else {
        let length: Option<usize> = head.split("\r\n").find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
        let length = length.filter(|length| *length <= MOST).ok_or_else(odd)?;
        let Some(part) = all.get(at..at + length) else { return Ok(None) };
        said.extend_from_slice(part);
        at += length;
    }
    Ok(Some((at, is_yes(&head).then_some(said))))
}

/// The head of an answer in small letters, and where what it says begins.
fn head(all: &[u8]) -> io::Result<Option<(String, usize)>> {
    match find(all, b"\r\n\r\n") {
        Some(at) if all.starts_with(b"HTTP/1.1 ") => Ok(Some((String::from_utf8_lossy(&all[..at]).to_ascii_lowercase(), at + 4))),
        None if all.len() < 1 << 16 => Ok(None),
        _ => Err(odd()),
    }
}

fn is_yes(head: &str) -> bool {
    head.starts_with("http/1.1 200 ")
}

/// This is no answer of an engine.
fn odd() -> io::Error {
    ErrorKind::InvalidData.into()
}

/// Nothing has come in time.
fn is_late(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// When the list was asked for, and what it says.
fn ask_list(talk: &mut Option<Talk>, socket: &Path) -> io::Result<(Instant, Value)> {
    let talk = match talk {
        Some(talk) if talk.waits(LATE) => return Err(ErrorKind::UnexpectedEof.into()), // as good as gone
        Some(talk) => talk,
        None => talk.insert(Talk::begin(socket)?),
    };
    let asked = talk.owed.as_ref().map_or_else(Instant::now, |(_, at)| *at);
    let said = talk.answer("/containers/json", Instant::now() + PATIENCE)?;
    Ok((asked, said.ok_or_else(odd)?))
}

/// The containers in the engine's answer.
fn found_in(said: &Value, now: f64) -> Vec<Found> {
    let one = |d: &Value| {
        let labels = &d["Labels"];
        let started_in = ["com.docker.compose.project.working_dir", "devcontainer.local_folder"].map(|label| str_of(labels, label));
        let started_in = started_in.into_iter().map(Path::new).find(|folder| folder.is_absolute() && !HOME.starts_with(folder));
        let project = started_in.and_then(project_of);
        // Docker Desktop tells the folders of this computer as its machine sees them.
        let bound = list(&d["Mounts"]).filter(|m| m["Type"] == "bind").map(|m| str_of(m, "Source"));
        let bound = bound.map(|path| Path::new(path.strip_prefix("/host_mnt").unwrap_or(path)));
        let status = str_of(d, "Status");
        let mut c = Found {
            id: str_of(d, "Id").into(),
            name: list(&d["Names"]).next().map(json::text).unwrap_or_default().trim_start_matches('/').to_owned(),
            image: str_of(d, "Image").into(),
            health: health(str_of(d, "State"), status),
            created: d["Created"].as_f64().unwrap_or(now),
            started: now - up_for(status),
            folders: project.or(started_in).map(Path::to_owned).into_iter().collect(),
            placed: started_in.is_some(),
            repository: started_in.is_none() || project.is_some(),
            cpu: None,
            mem: None,
        };
        if !c.placed {
            c.folders = bound.filter_map(project_of).map(Path::to_owned).collect();
            c.folders.sort();
            c.folders.dedup();
        }
        c
    };
    list(said).map(one).filter(|c| !c.id.is_empty()).collect()
}

/// The folder of the Git repository around a path, if there is one below the user's own.
fn project_of(path: &Path) -> Option<&Path> {
    path.ancestors().take_while(|folder| !HOME.starts_with(folder)).find(|folder| is_repository(folder))
}

fn health(state: &str, status: &str) -> Health {
    match state {
        "paused" => Health::Paused,
        "restarting" => Health::Restarting,
        _ if status.contains("(unhealthy)") => Health::Unhealthy,
        _ if status.contains("(health: starting)") => Health::Starting,
        _ => Health::Fine,
    }
}

/// Seconds in `Up 3 hours (healthy)`, `Up About a minute`, `Up Less than a second`.
fn up_for(status: &str) -> f64 {
    static UP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^Up (?:(\d+)|(About an?)|Less than an?) (second|minute|hour|day|week|month|year)s?\b").unwrap());
    let Some(found) = UP.captures(status) else { return 0.0 };
    let unit = match &found[3] {
        "second" => 1.0,
        "minute" => 60.0,
        "hour" => 3600.0,
        "day" => 86400.0,
        "week" => 604_800.0,
        "month" => 2_592_000.0,
        _ => 31_536_000.0,
    };
    let count = match found.get(1) {
        Some(number) => number.as_str().parse().unwrap_or(0.0),
        None => f64::from(found.get(2).is_some()),
    };
    count * unit
}

/// An image without where it is kept: `registry.example.com/shop/worker:2.4` is `worker:2.4`.
pub fn image(told: &str) -> String {
    match told.strip_prefix("sha256:") {
        Some(sum) => first(sum, 12).into(),
        None => {
            let name = base_name(told.split('@').next().unwrap_or(told));
            discreet(name.strip_suffix(":latest").unwrap_or(name)).into_owned()
        }
    }
}

/// How much of this computer each of them uses, as far as the engine tells soon. `spent`: container -> its CPU seconds when it
/// was measured last, and when that was. `next`: whose turn it is.
fn measure(talk: &mut Talk, running: &mut [Found], spent: &mut HashMap<String, (f64, Instant)>, next: &mut usize) -> io::Result<()> {
    spent.retain(|id, _| running.iter().any(|c| c.id == *id));
    let path = |c: &Found| format!("/containers/{}/stats?stream=false&one-shot=true", c.id);
    let (count, end) = (running.len(), Instant::now() + MEASURING);
    for _ in 0..count.min(MEASURED) {
        if Instant::now() >= end {
            break;
        }
        // The answer of one that was late may have come since, or that one has gone.
        let late = talk.owed.as_ref().and_then(|(asked, _)| running.iter().position(|c| path(c) == *asked));
        if late.is_none() && talk.owed.is_some() {
            talk.heard(end)?;
        }
        *next = late.unwrap_or((*next + 1) % count);
        let c = &mut running[*next];
        let asked = talk.owed.as_ref().map_or_else(Instant::now, |(_, at)| *at);
        let said = talk.answer(&path(c), end);
        if said.is_ok() || asked.elapsed() > EVERY {
            (c.cpu, c.mem) = (None, None); // what it said before is too old by now
        }
        let Some(said) = said? else { continue }; // it has just gone
        let memory = &said["memory_stats"];
        // Without the files it has read, which the system forgets when it needs the room; as `docker stats` counts.
        let files = ["total_inactive_file", "inactive_file"].iter().find_map(|key| memory["stats"][*key].as_f64()).unwrap_or(0.0);
        c.mem = memory["usage"].as_f64().map(|used| (used - files).max(0.0) / 1_073_741_824.0);
        let total = said["cpu_stats"]["cpu_usage"]["total_usage"].as_f64().map(|spent| spent / 1e9);
        if let Some(total) = total.filter(|_| c.mem.is_some())
            && let Some((before, at)) = spent.insert(c.id.clone(), (total, asked))
        {
            c.cpu = Some(100.0 * (total - before).max(0.0) / asked.duration_since(at).as_secs_f64().max(1e-3) / cores());
        }
    }
    Ok(())
}

/// Seconds by which two clocks may differ that tell whole ones.
const APART: f64 = 2.0;
/// Whether Docker made up this name, as nobody gave one.
fn is_made_up(name: &str) -> bool {
    static MADE_UP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]+_[a-z]+\d*$").unwrap());
    MADE_UP.is_match(name)
}

/// For each container the agent that started it; none if that is not known, and more than one if it may be any of them.
pub fn starters(running: &[Found], agents: &[User]) -> Vec<Vec<usize>> {
    let clients = agents.iter().enumerate().flat_map(|(i, agent)| {
        agent.clients.iter().filter_map(move |(call, at)| match call {
            Call::Starts(name, image) => Some(Launch { agent: i, name: name.as_deref(), image, from: *at, until: f64::INFINITY }),
            Call::Talks(_) => None,
        })
    });
    let (named, mut left): (Vec<Launch>, Vec<Launch>) = clients.partition(|launch| launch.name.is_some());
    let told = agents.iter().enumerate().flat_map(|(i, agent)| {
        agent.named.iter().map(move |n| Launch { agent: i, name: Some(&n.name), image: &n.image, from: n.from, until: n.until })
    });
    let named: Vec<Launch> = told.chain(named).collect();
    // One it was seen to start, or that got its name from the last command to give that.
    let known = |c: &Found| -> Vec<usize> {
        let seen: Vec<usize> = (0..agents.len()).filter(|i| agents[*i].begun.contains(&c.id)).collect();
        if !seen.is_empty() {
            return seen;
        }
        // The engine tells an image by its number once its name has gone to a newer one.
        let fits = |image: &str| image == c.image || image.contains(['$', '`']) || c.image.starts_with("sha256:");
        let gave = |l: &&Launch| l.name == Some(&c.name) && fits(l.image) && (l.from - APART..=l.until + APART).contains(&c.created);
        let last = named.iter().filter(gave).map(|l| l.from).fold(0.0, f64::max);
        // A session that goes on from a copy of another one has the same command.
        let mut mine: Vec<usize> = named.iter().filter(gave).filter(|l| l.from == last).map(|l| l.agent).collect();
        mine.sort_unstable();
        mine.dedup();
        mine
    };
    let mut found: Vec<Vec<usize>> = running.iter().map(known).collect();
    // The others have names that Docker made up. Of the commands with the same image each has started one, in their order.
    left.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut order: Vec<usize> = (0..running.len()).filter(|i| is_made_up(&running[*i].name)).collect();
    order.sort_by(|a, b| running[*a].created.total_cmp(&running[*b].created));
    let mut guessed = vec![];
    for i in order {
        let may = |l: &Launch| {
            (found[i].is_empty() || found[i].contains(&l.agent)) && l.image == running[i].image && l.from <= running[i].created + APART
        };
        if let Some(at) = left.iter().position(may) {
            let starter = left.remove(at).agent;
            if found[i].is_empty() {
                guessed.push((i, starter));
            }
        }
    }
    for (i, _) in &guessed {
        // Of two in the same second nobody can tell which is whose.
        let same = |other: usize| running[other].image == running[*i].image && running[other].created == running[*i].created;
        found[*i] = guessed.iter().filter(|(other, _)| same(*other)).map(|(_, starter)| *starter).collect();
    }
    found
}

/// Which agents use each container: its starters, those whose command talks to it now, and all who work in the project that it
/// was started for. Where nothing of that is known, nobody is named.
pub fn users(running: &[Found], agents: &[User], starters: Vec<Vec<usize>>) -> Vec<Vec<usize>> {
    let place = |folder: &PathBuf| plain(project_of(folder).unwrap_or(folder));
    let places: Vec<Vec<PathBuf>> = agents.iter().map(|agent| agent.folders.iter().map(place).collect()).collect();
    let one = |(c, mut found): (&Found, Vec<usize>)| {
        let is_it = |word: &String| *word == c.name || word.len() >= 12 && c.id.starts_with(&**word);
        // A command that began before it talks to one that had the name before.
        let talks = |(call, at): &(Call, f64)| matches!(call, Call::Talks(all) if all.iter().any(is_it)) && c.created <= at + APART;
        found.extend((0..agents.len()).filter(|i| agents[*i].clients.iter().any(talks)));
        if c.placed || found.is_empty() {
            for project in &c.folders {
                let project = plain(project);
                let here = |place: &PathBuf| if c.repository { *place == project } else { place.starts_with(&project) };
                found.extend((0..agents.len()).filter(|i| places[*i].iter().any(here)));
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    };
    running.iter().zip(starters).map(one).collect()
}

/// A folder by one name: on a Mac these have two.
fn plain(path: &Path) -> PathBuf {
    let is_moved = MAC && ["/private/tmp", "/private/var"].iter().any(|moved| path.starts_with(moved));
    if is_moved { Path::new("/").join(path.strip_prefix("/private").unwrap_or(path)) } else { path.to_owned() }
}

#[cfg(test)]
mod tests;
