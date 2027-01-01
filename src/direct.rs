//! Claude Code and Codex that run without Paseo: what these programs themselves say about their sessions. Claude Code
//! answers `claude agents --json`; Codex keeps its sessions in a server that listens on a socket. Nothing here changes
//! anything, and no session is joined.

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::json::{self, is_some, list, str_of};
use crate::logs::Kind;
use crate::paths::entries;
use crate::words::State;
use crate::{clock, run};

/// Seconds after which an answer is too old to go by.
pub const OLD: f64 = 30.0;

/// A session as its program tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub kind: Kind,
    pub id: String,
    pub pid: Option<i32>,
    pub cwd: String,
    /// Only a name that somebody gave it.
    pub name: String,
    pub log: Option<PathBuf>,
    pub state: State,
    /// One of its subagents is in this state.
    pub child: bool,
}

/// How to ask one program: a job for a thread, with nothing if there is no usable answer.
pub type Question = Box<dyn FnOnce() -> Option<Vec<Value>> + Send>;

/// One program with one configuration folder.
pub struct Source {
    pub kind: Kind,
    /// The folder that the program was told in its environment.
    pub set: Option<PathBuf>,
    pub folder: PathBuf,
    asking: Option<mpsc::Receiver<Option<Vec<Value>>>>,
    asked: Option<f64>,
    heard: Option<f64>,
    failed: bool,
    /// What it has told last.
    pub said: Arc<Vec<Value>>,
    /// What the folder looked like when it was asked.
    seen: Vec<(PathBuf, u64, Option<std::time::SystemTime>)>,
}

impl Source {
    pub fn new(kind: Kind, set: Option<PathBuf>, home: &Path) -> Source {
        let folder = set.clone().unwrap_or_else(|| home.join(if kind == Kind::Claude { ".claude" } else { ".codex" }));
        Source { kind, set, folder, asking: None, asked: None, heard: None, failed: false, said: Arc::default(), seen: vec![] }
    }

    /// The processes of the sessions that Claude Code has a note about here, however they were started; some may have ended.
    pub fn noted(&self) -> Vec<i32> {
        let notes = if self.kind == Kind::Claude { entries(self.folder.join("sessions")) } else { vec![] };
        notes.iter().filter_map(|note| note.file_name()?.to_str()?.strip_suffix(".json")?.parse().ok()).collect()
    }

    /// Whether Claude Code keeps notes about background sessions here: one may wait for the user without a process.
    pub fn has_background(&self) -> bool {
        self.kind == Kind::Claude && !entries(self.folder.join("jobs")).is_empty()
    }

    /// Starting `claude` costs a tenth of a second of processor time, so it is asked when its notes change, and now and then.
    /// The servers of Codex and OpenCode answer for next to nothing.
    fn is_due(&mut self, running: bool) -> bool {
        let since = self.asked.map_or(f64::INFINITY, |at| clock::mono() - at);
        if self.kind != Kind::Claude {
            return since > 1.0;
        }
        let about = |path: PathBuf| path.metadata().ok().map(|m| (path, m.len(), m.modified().ok()));
        let notes = entries(self.folder.join("sessions")).into_iter().chain(entries(self.folder.join("jobs")));
        let now: Vec<_> = notes.filter_map(about).collect();
        let pause = match running {
            _ if now.is_empty() => 3.0,
            true => 15.0,
            false => 20.0, // before the last answer gets too old
        };
        let due = now != self.seen || since > pause;
        self.seen = now;
        due || self.failed && since > 5.0
    }

    /// Ask if it is time.
    pub fn ask(&mut self, running: bool, question: impl FnOnce(&Source) -> Question) {
        if self.asking.is_none() && self.is_due(running) {
            self.asked = Some(clock::mono());
            let (to, from) = mpsc::channel();
            let question = question(self);
            std::thread::spawn(move || to.send(question()));
            self.asking = Some(from);
        }
    }

    /// Take the answer if it comes in time; a later one is there the next time.
    pub fn listen(&mut self, end: Instant) {
        let Some(from) = &self.asking else { return };
        let answer = match from.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Err(mpsc::RecvTimeoutError::Timeout) => return,
            answer => answer.ok().flatten(),
        };
        self.asking = None;
        self.failed = answer.is_none();
        if let Some(said) = answer {
            (self.said, self.heard) = (said.into(), Some(clock::mono()));
        }
    }

    /// Whether it runs, but does not tell what whodo needs to know.
    pub fn is_mute(&self) -> bool {
        self.asked.is_some() && !self.is_heard()
    }

    /// What was told before may no longer hold, nor what is on its way: ask again, however short ago that was.
    pub fn hurry(&mut self) {
        (self.asking, self.asked) = (None, None);
    }

    #[cfg(test)]
    pub fn heard_ago(&mut self, seconds: f64) {
        self.heard = Some(clock::mono() - seconds);
    }

    pub fn is_heard(&self) -> bool {
        self.heard.is_some_and(|at| clock::mono() - at < OLD)
    }

    /// Its sessions. After a while without an answer nobody knows what they do.
    pub fn sessions(&self) -> Vec<Told> {
        let heard = self.is_heard();
        let one = if self.kind == Kind::Claude { of_claude } else { of_codex };
        let known = self.said.iter().filter_map(one);
        let mut known: Vec<Told> = known.collect();
        // What a thread that another one started asks, it asks in the window of the first one.
        for child in self.said.iter().filter(|d| self.kind == Kind::Codex && is_some(&d["parentThreadId"])) {
            let state = state_of_codex(child);
            let above = |d: &&Value| self.said.iter().find(|up| up["id"] == d["parentThreadId"]);
            let first = std::iter::successors(Some(child), above).take(16).last();
            let root = known.iter_mut().find(|told| first.is_some_and(|d| str_of(d, "id") == told.id));
            let Some(root) = root else {
                // Nobody knows the first one, but the user has to know that somebody waits.
                let mut orphan = child.clone();
                orphan["parentThreadId"] = Value::Null;
                known.extend(of_codex(&orphan).filter(|_| matches!(state, State::Permission | State::Question)));
                continue;
            };
            match (state, root.state) {
                (_, State::Permission | State::Question) | (State::Unknown, State::Failed) => {}
                (State::Permission | State::Question | State::Unknown, _) => (root.state, root.child) = (state, true),
                (State::Working, State::Idle) => root.state = State::Between, // it goes on once that one is done
                _ => {}
            }
        }
        if !heard {
            known.iter_mut().for_each(|told| told.state = State::Unknown);
        }
        known
    }
}

/// An entry of `claude agents --json`. Its documentation names the values; others say nothing that whodo could rely on. Only
/// its notes say `shell`: its turn is over, and a command that it has left in the background goes on.
fn of_claude(d: &Value) -> Option<Told> {
    // One in the background may have only a short one yet.
    let id = Some(str_of(d, "sessionId")).filter(|id| !id.is_empty()).unwrap_or(str_of(d, "id"));
    let pid = d["pid"].as_i64().and_then(|pid| i32::try_from(pid).ok());
    let state = match (str_of(d, "status"), str_of(d, "state")) {
        // Of those without a process only the ones that go on by themselves, or once the user has done something.
        ("", "blocked") => State::Blocked,
        ("", "working") if pid.is_some() => State::Working,
        ("", "working") => State::Between,
        ("", "done" | "stopped" | "failed") => return None,
        ("waiting", _) => match str_of(d, "waitingFor") {
            "permission prompt" | "sandbox request" | "worker request" => State::Permission,
            "input needed" => State::Question,
            "dialog open" => State::Menu,
            _ => State::Blocked,
        },
        ("busy", _) => State::Working,
        ("idle" | "shell", "blocked") => State::Blocked,
        ("idle" | "shell", "failed") => State::Failed,
        ("idle" | "shell", "working") => State::Between,
        ("idle" | "shell", _) => State::Idle,
        _ => State::Unknown,
    };
    let (name, cwd) = (str_of(d, "name"), str_of(d, "cwd"));
    // `shop-5f`: made from the folder by Claude Code itself.
    let made = name.rsplit_once('-').is_some_and(|(_, end)| end.len() == 2 && end.bytes().all(|b| b.is_ascii_hexdigit()));
    let name = if made { "" } else { name }.to_owned();
    (!id.is_empty()).then(|| Told { kind: Kind::Claude, id: id.into(), pid, cwd: cwd.into(), name, log: None, state, child: false })
}

/// A thread of Codex's server.
fn of_codex(d: &Value) -> Option<Told> {
    let id = str_of(d, "id");
    // One that keeps no log, one without a message yet, or one that another thread started. The message may be a picture.
    let begun = !str_of(d, "preview").is_empty() || d["status"]["type"] == "active";
    if id.is_empty() || is_some(&d["ephemeral"]) || !begun || is_some(&d["parentThreadId"]) {
        return None;
    }
    if str_of(&d["status"], "type") == "notLoaded" {
        return None;
    }
    let state = state_of_codex(d);
    let log = Some(str_of(d, "path")).filter(|p| p.starts_with('/')).map(PathBuf::from);
    let (cwd, name) = (str_of(d, "cwd").into(), str_of(d, "name").into());
    Some(Told { kind: Kind::Codex, id: id.into(), pid: None, cwd, name, log, state, child: false })
}

fn state_of_codex(d: &Value) -> State {
    let waits = |flag: &str| list(&d["status"]["activeFlags"]).any(|f| f == flag);
    match str_of(&d["status"], "type") {
        "active" if waits("waitingOnApproval") => State::Permission,
        "active" if waits("waitingOnUserInput") => State::Question,
        // It waits for something this program does not know yet.
        "active" if list(&d["status"]["activeFlags"]).next().is_some() => State::Unknown,
        "active" => State::Working,
        "idle" => State::Idle,
        "systemError" => State::Failed,
        _ => State::Unknown,
    }
}

/// Ask Claude Code about its sessions; `folder` as the sessions have it in their environment.
pub fn ask_claude(folder: Option<PathBuf>) -> Option<Vec<Value>> {
    let noted = folder.clone().unwrap_or_else(|| crate::paths::HOME.join(".claude"));
    if run::which("claude").is_none() {
        return Some(noted_claude(&noted));
    }
    let ask = |args: &[&str]| {
        let mut command = Command::new("claude");
        command.args(args).env_remove("CLAUDECODE");
        match &folder {
            Some(folder) => command.env("CLAUDE_CONFIG_DIR", folder),
            None => command.env_remove("CLAUDE_CONFIG_DIR"),
        };
        let done = run::run_for(10, &mut command).ok().filter(|done| done.well)?;
        json::parse(&done.out)?.as_array().cloned()
    };
    // Those without a process are only told with --all, which came later.
    let told = ask(&["agents", "--json", "--all"]).or_else(|| ask(&["agents", "--json"]))?;
    Some(told.into_iter().map(|entry| with_note(entry, &noted)).collect())
}

/// The command calls a session busy for as long as anything goes on that it has left in the background, be it a server that
/// never ends. Its note knows better.
fn with_note(mut entry: Value, folder: &Path) -> Value {
    let note = || json::parse(&std::fs::read(folder.join(format!("sessions/{}.json", entry["pid"]))).ok()?);
    if entry["status"] == "busy" && note().is_some_and(|note| note["status"] == "shell" && note["sessionId"] == entry["sessionId"]) {
        entry["status"] = "shell".into();
    }
    entry
}

/// The same from the notes of the sessions themselves. The Claude app brings a Claude Code of its own, without the command.
fn noted_claude(folder: &Path) -> Vec<Value> {
    let notes = entries(folder.join("sessions")).into_iter().filter(|note| note.extension().is_some_and(|end| end == "json"));
    let notes = notes.filter_map(|note| json::parse(&std::fs::read(note).ok()?));
    // SAFETY: signal 0 only asks whether the process is there.
    let runs = |note: &Value| note["pid"].as_i64().is_some_and(|pid| pid > 0 && unsafe { libc::kill(pid as i32, 0) } == 0);
    notes.filter(runs).collect()
}

/// The socket of Codex's server, if there is one.
pub fn codex_socket(folder: &Path) -> Option<PathBuf> {
    folder.join("app-server-control/app-server-control.sock").canonicalize().ok()
}

/// Ask Codex's server about the sessions it has open. This starts no server and joins no session.
pub fn ask_codex(folder: &Path) -> Option<Vec<Value>> {
    // Without a server there are only sessions that run on their own.
    let Some(socket) = codex_socket(folder) else { return Some(vec![]) };
    let mut server = match Server::connect(&socket) {
        Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound) => return Some(vec![]),
        server => server.ok()?,
    };
    let about = json!({"name": "whodo", "title": "whodo", "version": env!("CARGO_PKG_VERSION")});
    server.call("initialize", json!({"clientInfo": about})).ok()?;
    server.send(&json!({"method": "initialized"})).ok()?;
    let loaded = server.loaded()?;
    let (mut threads, mut refused) = (vec![], vec![]);
    for id in &loaded {
        let mut read = server.call("thread/read", json!({"threadId": id})).ok()?;
        if read.is_null() {
            refused.push(id);
            continue;
        }
        let mut thread = read.as_object_mut()?.remove("thread")?;
        if !thread["status"].is_object() {
            return None; // not the answer this program knows
        }
        const WANTED: [&str; 8] = ["id", "ephemeral", "preview", "parentThreadId", "status", "path", "cwd", "name"];
        thread.as_object_mut()?.retain(|key, _| WANTED.contains(&key.as_str()));
        threads.push(thread);
    }
    // One that was closed in between is no longer listed. Else something is missing, and nobody may take it for finished.
    if !refused.is_empty() {
        let still = server.loaded()?;
        if refused.iter().any(|id| still.contains(id)) {
            return None;
        }
    }
    Some(threads)
}

/// Connect without waiting: one that does not take connections must not hold a thread.
pub fn connected(path: &Path) -> io::Result<UnixStream> {
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: a zeroed sockaddr_un is valid; the path is checked to fit with a zero behind it, and the new descriptor has
    // one owner from the start.
    unsafe {
        let mut place = std::mem::zeroed::<libc::sockaddr_un>();
        if bytes.len() >= place.sun_path.len() {
            return Err(ErrorKind::InvalidInput.into());
        }
        place.sun_family = libc::AF_UNIX as libc::sa_family_t;
        for (to, from) in place.sun_path.iter_mut().zip(bytes) {
            *to = *from as libc::c_char;
        }
        let socket = libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0);
        if socket < 0 {
            return Err(io::Error::last_os_error());
        }
        let stream = UnixStream::from(OwnedFd::from_raw_fd(socket));
        libc::fcntl(socket, libc::F_SETFD, libc::FD_CLOEXEC);
        stream.set_nonblocking(true)?;
        let size = size_of::<libc::sockaddr_un>() as libc::socklen_t;
        if libc::connect(socket, (&raw const place).cast(), size) != 0 {
            return Err(io::Error::last_os_error());
        }
        stream.set_nonblocking(false)?;
        Ok(stream)
    }
}

/// A connection to Codex's server: JSON messages in the frames of a WebSocket.
struct Server {
    stream: UnixStream,
    end: Instant,
    calls: u64,
    /// Bytes that may still come.
    left: u64,
}

impl Server {
    fn connect(path: &Path) -> io::Result<Server> {
        let mut server = Server { stream: connected(path)?, end: Instant::now() + Duration::from_secs(5), calls: 0, left: 20_000_000 };
        // The key only shows that the other side speaks WebSocket; between two programs of one user it protects nothing.
        server.write(
            b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
              Sec-WebSocket-Key: d2hvZG8gYXNrcyBjb2RleA==\r\n\r\n",
        )?;
        let mut head = vec![];
        while !head.ends_with(b"\r\n\r\n") {
            head.extend(server.read::<1>()?);
            if head.len() > 16_384 {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        if head.starts_with(b"HTTP/1.1 101") { Ok(server) } else { Err(ErrorKind::InvalidData.into()) }
    }

    /// What is left of its time.
    fn time(&self) -> io::Result<Option<Duration>> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() { Err(ErrorKind::TimedOut.into()) } else { Ok(Some(left)) }
    }

    fn write(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            self.stream.set_write_timeout(self.time()?)?;
            match self.stream.write(bytes) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn fill(&mut self, to: &mut [u8]) -> io::Result<()> {
        let mut at = 0;
        while at < to.len() {
            self.stream.set_read_timeout(self.time()?)?;
            match self.stream.read(&mut to[at..]) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => at += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn read<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.fill(&mut bytes)?;
        Ok(bytes)
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        self.frame(1, message.to_string().as_bytes())
    }

    fn frame(&mut self, kind: u8, content: &[u8]) -> io::Result<()> {
        let mut out = vec![0x80 | kind];
        // The first bit: masked, as a client has to. A mask of zeros leaves the content as it is.
        match content.len() {
            n @ 0..126 => out.push(0x80 | n as u8),
            n @ 126..65_536 => {
                out.push(0x80 | 126);
                out.extend((n as u16).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend((n as u64).to_be_bytes());
            }
        }
        out.extend([0; 4]);
        out.extend(content);
        self.write(&out)
    }

    /// The next whole message.
    fn next(&mut self) -> io::Result<Vec<u8>> {
        let mut message = vec![];
        loop {
            let [first, second] = self.read()?;
            let length = match second & 0x7f {
                126 => u16::from_be_bytes(self.read()?) as u64,
                127 => u64::from_be_bytes(self.read()?),
                n => n as u64,
            };
            if second & 0x80 != 0 || length > self.left {
                return Err(ErrorKind::InvalidData.into());
            }
            self.left -= length;
            let mut content = vec![0; length as usize];
            self.fill(&mut content)?;
            match first & 0x0f {
                0..=2 => {
                    message.append(&mut content);
                    if first & 0x80 != 0 {
                        return Ok(message);
                    }
                }
                8 => return Err(ErrorKind::ConnectionAborted.into()),
                9 => self.frame(10, &content)?,
                _ => {}
            }
        }
    }

    /// The sessions it has open.
    fn loaded(&mut self) -> Option<Vec<String>> {
        let all = self.call("thread/loaded/list", json!({})).ok()?;
        Some(all["data"].as_array()?.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect())
    }

    /// The result of a call, null if the server refused it; what it says besides is passed over.
    fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.calls += 1;
        let id = self.calls;
        self.send(&json!({"id": id, "method": method, "params": params}))?;
        loop {
            let mut said = json::parse(&self.next()?).ok_or(ErrorKind::InvalidData)?;
            if said["id"] == id && !said["method"].is_string() {
                return Ok(said["result"].take());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn claude_without_its_command() {
        let folder = crate::logs::tests::Folder::new();
        let note = |pid: u32, more: Value| {
            let mut note = json!({"pid": pid, "sessionId": format!("s{pid}"), "cwd": "/w/shop", "entrypoint": "claude-desktop"});
            note.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            folder.write(&format!("sessions/{pid}.json"), &[note]);
        };
        note(std::process::id(), json!({"status": "waiting", "waitingFor": "input needed"}));
        note(i32::MAX as u32, json!({"status": "busy"})); // it has ended
        folder.write("sessions/1.key", &[json!({"pid": 1})]);
        let told: Vec<_> = noted_claude(&folder.0).iter().filter_map(of_claude).map(|told| (told.id, told.state)).collect();
        assert_eq!(told, [(format!("s{}", std::process::id()), State::Question)]);
    }

    #[test]
    fn claude_with_a_server_left_running_is_not_busy() {
        let folder = crate::logs::tests::Folder::new();
        let state = |status: &str, noted: Value| {
            folder.write("sessions/5.json", &[noted]);
            of_claude(&with_note(json!({"pid": 5, "sessionId": "s", "status": status}), &folder.0)).unwrap().state
        };
        let noted = |status: &str| json!({"pid": 5, "sessionId": "s", "status": status});
        assert_eq!([state("busy", noted("shell")), state("busy", noted("busy"))], [State::Idle, State::Working]);
        // The note may be older than what the command says, or about a session before this one.
        assert_eq!(state("waiting", noted("shell")), State::Blocked);
        assert_eq!(state("busy", json!({"pid": 5, "sessionId": "another", "status": "shell"})), State::Working);
    }

    #[test]
    fn what_claude_says() {
        let state = |more: Value| {
            let mut entry = json!({"pid": 5, "sessionId": "s", "cwd": "/w/shop", "name": "shop-5f"});
            entry.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            of_claude(&entry).map(|told| told.state)
        };
        for (entry, expected) in [
            (json!({"status": "busy"}), Some(State::Working)),
            (json!({"status": "idle"}), Some(State::Idle)),
            (json!({"status": "waiting", "waitingFor": "permission prompt"}), Some(State::Permission)),
            (json!({"status": "waiting", "waitingFor": "input needed"}), Some(State::Question)),
            (json!({"status": "waiting", "waitingFor": "something new"}), Some(State::Blocked)),
            (json!({"status": "idle", "state": "working"}), Some(State::Between)),
            (json!({"status": "idle", "state": "done"}), Some(State::Idle)),
            (json!({"status": "shell"}), Some(State::Idle)),
            (json!({"status": "shell", "state": "working"}), Some(State::Between)),
            (json!({"pid": null, "state": "blocked"}), Some(State::Blocked)),
            (json!({"pid": null, "state": "blocked", "sessionId": null, "id": "7f3a"}), Some(State::Blocked)),
            (json!({"pid": null, "state": "working"}), Some(State::Between)),
            (json!({"pid": null, "state": "done"}), None),
            (json!({"pid": null, "state": "failed"}), None),
            (json!({"status": "dreaming"}), Some(State::Unknown)),
            (json!({}), Some(State::Unknown)),
        ] {
            assert_eq!(state(entry.clone()), expected, "{entry}");
        }
        let name = |name: &str| of_claude(&json!({"sessionId": "s", "name": name, "status": "idle"})).unwrap().name;
        assert_eq!((name("shop-5f"), name("fix the cart")), (String::new(), "fix the cart".into()));
        assert_eq!(of_claude(&json!({"pid": 5, "status": "busy"})), None);
        assert_eq!(of_claude(&json!(5)), None);
    }

    #[test]
    fn what_codex_says() {
        let state = |status: Value| {
            of_codex(&json!({"id": "t", "preview": "Pay", "cwd": "/w", "path": "/l.jsonl", "status": status})).map(|t| t.state)
        };
        for (status, expected) in [
            (json!({"type": "active", "activeFlags": []}), Some(State::Working)),
            (json!({"type": "active", "activeFlags": ["waitingOnApproval"]}), Some(State::Permission)),
            (json!({"type": "active", "activeFlags": ["waitingOnUserInput"]}), Some(State::Question)),
            (json!({"type": "active", "activeFlags": ["waitingOnTheMoon"]}), Some(State::Unknown)),
            (json!({"type": "idle"}), Some(State::Idle)),
            (json!({"type": "systemError"}), Some(State::Failed)),
            (json!({"type": "notLoaded"}), None),
            (json!({"type": "new"}), Some(State::Unknown)),
        ] {
            assert_eq!(state(status.clone()), expected, "{status}");
        }
        for other in [json!({"preview": ""}), json!({"ephemeral": true}), json!({"parentThreadId": "p"})] {
            let mut thread = json!({"id": "t", "preview": "Pay", "status": {"type": "idle"}});
            thread.as_object_mut().unwrap().extend(other.as_object().unwrap().clone());
            assert_eq!(of_codex(&thread), None, "{other}");
        }
    }

    /// A server that answers each call with the next of these, in frames as given.
    fn server(name: &str, answers: Vec<Vec<u8>>) -> PathBuf {
        let folder = Path::new("/tmp").join(format!("whodo-{name}-{}", std::process::id())); // a socket's path has to be short
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("app-server-control")).unwrap();
        let listener = UnixListener::bind(folder.join("app-server-control/app-server-control.sock")).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = [0; 1];
            let mut seen = vec![];
            while !seen.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut head).unwrap();
                seen.push(head[0]);
            }
            stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap();
            for answer in answers {
                stream.write_all(&answer).unwrap();
            }
            std::thread::sleep(Duration::from_millis(300));
        });
        folder
    }

    fn text(content: &Value) -> Vec<u8> {
        let content = content.to_string();
        let mut out = vec![0x81, 126];
        out.extend((content.len() as u16).to_be_bytes());
        out.extend(content.as_bytes());
        out
    }

    #[test]
    fn the_server_of_codex_is_asked() {
        let thread = json!({"id": 3, "result": {"thread": {"id": "t", "status": {"type": "idle"}}}}).to_string();
        let (one, two) = thread.as_bytes().split_at(20);
        let parts = [&[0x01, one.len() as u8][..], one, &[0x89, 0], &[0x80, two.len() as u8], two].concat(); // a ping between two halves
        let answers = vec![
            text(&json!({"method": "news", "params": {}})),
            text(&json!({"id": 1, "result": {}})),
            text(&json!({"id": 2, "result": {"data": ["t"]}})),
            parts,
        ];
        let folder = server("codex", answers);
        assert_eq!(ask_codex(&folder).unwrap(), [json!({"id": "t", "status": {"type": "idle"}})]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn an_unknown_server_tells_nothing() {
        let list = |result: Value| vec![text(&json!({"id": 1, "result": {}})), text(&json!({"id": 2, "result": result}))];
        let cases = [
            vec![],
            vec![b"\x88\x00".to_vec()],
            vec![text(&json!({"id": 1, "error": {"code": 1}}))],
            list(json!({"threads": []})),
            [list(json!({"data": ["t"]})), vec![text(&json!({"id": 3, "result": {"thread": {"id": "t"}}}))]].concat(),
            vec![vec![0x81, 127, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]],
            vec![[&[0x01, 1, b'x'][..], &[0x80, 127, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]].concat()],
            [list(json!({"data": ["t"]})), vec![text(&json!({"id": 3, "result": [1]}))]].concat(),
            [
                list(json!({"data": ["t"]})),
                vec![text(&json!({"id": 3, "error": {"code": 1}})), text(&json!({"id": 4, "result": {"data": ["t"]}}))],
            ]
            .concat(),
        ];
        for (i, answers) in cases.into_iter().enumerate() {
            let folder = server(&format!("odd{i}"), answers);
            assert_eq!(ask_codex(&folder), None, "{i}");
            let _ = std::fs::remove_dir_all(folder);
        }
        assert_eq!(ask_codex(Path::new("/no/such/folder")), Some(vec![]));
    }

    #[test]
    fn a_session_that_closes_meanwhile_is_no_fault() {
        let folder = server(
            "gone",
            vec![
                text(&json!({"id": 1, "result": {}})),
                text(&json!({"id": 2, "result": {"data": ["t"]}})),
                text(&json!({"id": 3, "error": {"code": 1}})),
                text(&json!({"id": 4, "result": {"data": []}})),
            ],
        );
        assert_eq!(ask_codex(&folder), Some(vec![]));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn an_answer_gets_old() {
        let mut source = Source::new(Kind::Codex, None, Path::new("/no/such/folder"));
        assert!(!source.is_mute());
        let soon = || Instant::now() + Duration::from_secs(5);
        source.ask(true, |_| Box::new(|| None));
        source.listen(soon());
        assert!(source.is_mute() && source.sessions().is_empty());
        source.asked = None;
        source.ask(true, |_| Box::new(|| Some(vec![json!({"id": "t", "preview": "Pay", "status": {"type": "idle"}})])));
        source.listen(soon());
        assert_eq!((source.is_mute(), source.sessions()[0].state), (false, State::Idle));
        source.heard = Some(clock::mono() - OLD - 1.0);
        assert_eq!((source.is_mute(), source.sessions()[0].state), (true, State::Unknown));
    }
}
