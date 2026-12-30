//! OpenCode's server: its windows and its app on one computer all talk to the same one, which runs the sessions and goes on
//! without a window. It is asked only what changes nothing there: some questions would start the tools of a project. Nor is
//! one ever started here.
//!
//! Before version 2 each window was on its own, as it still is with `--standalone`; nobody else can ask these.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use indexmap::{IndexMap, IndexSet};
use serde_json::{Value, json};

use crate::act::Outcome;
use crate::clock;
use crate::http::Talk;
use crate::json::{self, is_some, list, str_of};
use crate::paths::{Folders, entries};

/// How long all answers together may take.
const PATIENCE: Duration = Duration::from_secs(5);
/// How many of its latest messages tell what a session does, and how many are new at most since the last look at it.
const LATEST: usize = 40;
const NEW: usize = 4;
/// Milliseconds after which a result that nobody has looked at is no news any more.
const NEWS: f64 = 24.0 * 3600.0 * 1000.0;

/// Where the server listens, as it has written it down for its windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub pid: i32,
    port: u16,
    key: String,
}

/// `folder`: where OpenCode keeps its states.
pub fn service(folder: &Path) -> Option<Service> {
    let note = json::parse(&fs::read(folder.join("service.json")).ok()?)?;
    let (host, port) = str_of(&note, "url").strip_prefix("http://")?.trim_end_matches('/').rsplit_once(':')?;
    // The key goes to nobody but this computer.
    let is_here = ["127.0.0.1", "localhost", "0.0.0.0"].contains(&host);
    let pid = i32::try_from(note["pid"].as_i64()?).ok().filter(|pid| is_here && *pid > 0)?;
    Some(Service { pid, port: port.parse().ok()?, key: base64(format!("opencode:{}", str_of(&note, "password")).as_bytes()) })
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let all = three.iter().fold(0u32, |all, byte| all << 8 | u32::from(*byte)) << (8 * (3 - three.len()));
        for i in 0..4 {
            let sign = SIGNS[(all >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= three.len() { sign as char } else { '=' });
        }
    }
    out
}

/// Which sessions whodo wants to know about, besides those at work.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wish {
    pub windows: Vec<Window>,
    /// Its app is open: that shows the results which nobody has looked at yet.
    pub app: bool,
    /// Those that Paseo knows.
    pub named: Vec<String>,
}

/// One that is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub folder: String,
    /// In Unix milliseconds.
    pub since: f64,
    /// Whether it may show several sessions.
    pub tabs: bool,
}

/// The sessions with an open tab: folder -> their ids. Without a folder they are those of every window.
fn tabs(folder: &Path) -> (HashMap<String, Vec<String>>, Vec<String>) {
    let ids = |tabs: &Value| list(&tabs["tabs"]).map(|tab| str_of(tab, "sessionID").to_owned()).collect::<Vec<_>>();
    let (mut own, mut all) = (HashMap::new(), vec![]);
    // One file for each channel that OpenCode was released on.
    for channel in entries(folder) {
        let Some(file) = fs::read(channel.join("tui/tabs.json")).ok().and_then(|text| json::parse(&text)) else { continue };
        for (cwd, tabs) in file["cwd"].as_object().into_iter().flatten() {
            own.entry(cwd.clone()).or_insert_with(Vec::new).extend(ids(tabs));
        }
        all.extend(ids(&file["global"]));
    }
    (own, all)
}

struct Server {
    talk: Talk,
    end: Instant,
    /// The sessions that are known so far, the latest first.
    all: IndexMap<String, Value>,
    /// Those that its list leaves out.
    apart: HashSet<String>,
}

impl Server {
    fn open(service: &Service) -> io::Result<Server> {
        let talk = Talk::at_port(service.port, &service.key, PATIENCE)?;
        Ok(Server { talk, end: Instant::now() + PATIENCE, all: IndexMap::new(), apart: HashSet::new() })
    }

    /// What it answers, or nothing if there is no such thing.
    fn get(&mut self, path: &str) -> io::Result<Option<Value>> {
        Ok(self.talk.answer(path, self.end)?.map(|mut said| said.get_mut("data").map(Value::take).unwrap_or_default()))
    }

    /// The same where a no means that it is not ready yet.
    fn must(&mut self, path: &str) -> io::Result<Value> {
        self.get(path)?.ok_or_else(crate::http::odd)
    }

    fn active(&mut self) -> io::Result<IndexSet<String>> {
        let active = self.must("/api/session/active")?;
        active.as_object().map(|all| all.keys().cloned().collect()).ok_or_else(crate::http::odd)
    }

    /// Get to know those that a list tells.
    fn list(&mut self, wish: &str) -> io::Result<()> {
        let mut listed = self.must(&format!("/api/session?limit=100&{wish}"))?;
        for info in listed.as_array_mut().ok_or_else(crate::http::odd)?.iter_mut().map(Value::take) {
            self.all.entry(str_of(&info, "id").into()).or_insert(info);
        }
        Ok(())
    }

    /// Whether there is a session with this id; then it is known now.
    fn knows(&mut self, id: &str) -> io::Result<bool> {
        // One that was deleted does not come back, and the server notes down each question that it cannot answer.
        static GONE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
        if !self.all.contains_key(id) {
            let is_gone = || GONE.lock().unwrap().contains(id);
            let asked = if is_id(id) && !is_gone() { self.get(&format!("/api/session/{id}"))? } else { None };
            let Some(info) = asked.filter(|info| info["id"] == id) else {
                GONE.lock().unwrap().insert(id.into());
                return Ok(false);
            };
            self.apart.insert(id.into());
            self.all.insert(id.into(), info);
        }
        Ok(true)
    }

    /// The session that has started this one. One that was opened beside another looks like a copy that no list tells.
    fn above(&self, id: &str) -> Option<String> {
        let info = self.all.get(id)?;
        let copied = || self.apart.contains(id).then(|| str_of(&info["fork"], "sessionID"));
        Some(str_of(info, "parentID")).filter(|id| !id.is_empty()).or_else(copied).filter(|id| !id.is_empty()).map(str::to_owned)
    }

    /// The first one above it that is known, or itself.
    fn top(&self, id: &str) -> String {
        let above = |id: &String| self.above(id).filter(|above| self.all.contains_key(above));
        std::iter::successors(Some(id.to_owned()), above).take(16).last().unwrap_or_default()
    }

    /// The first one of all.
    fn first(&mut self, id: &str) -> io::Result<String> {
        let mut top = self.top(id);
        while let Some(above) = self.above(&top).filter(|above| !self.all.contains_key(above)) {
            if !self.knows(&above)? {
                break; // it was deleted
            }
            top = self.top(&above);
        }
        Ok(top)
    }

    /// Its latest messages, the oldest first.
    fn messages(&mut self, id: &str, count: usize) -> io::Result<Vec<Value>> {
        let mut all = self.get(&format!("/api/session/{id}/message?order=desc&limit={count}"))?.unwrap_or_default();
        let mut all = all.as_array_mut().map(std::mem::take).unwrap_or_default();
        all.reverse();
        all.iter_mut().for_each(trim);
        Ok(all)
    }

    /// The same with those that are known already.
    fn go_on(&mut self, id: &str, known: &Value) -> io::Result<Vec<Value>> {
        let mut all = known.as_array().cloned().unwrap_or_default();
        if !all.is_empty() {
            let new = self.messages(id, NEW)?;
            if let Some(at) = new.first().and_then(|first| all.iter().position(|m| m["id"] == first["id"])) {
                all.truncate(at);
                all.extend(new);
                all.drain(..all.len().saturating_sub(LATEST));
                return Ok(all);
            }
        }
        self.messages(id, LATEST)
    }

    /// What the user wrote first or last.
    fn wrote(&mut self, id: &str, order: &str) -> io::Result<Value> {
        let said = self.get(&format!("/api/session/{id}/message?type=user&limit=1&order={order}"))?.unwrap_or_default();
        Ok(list(&said).next().map(|m| m["text"].clone()).unwrap_or_default()) // it may have none yet
    }

    /// What it waits for the user to allow and to answer.
    fn asks(&mut self, id: &str) -> io::Result<(Value, Value)> {
        let mut of = |what: &str| Ok::<_, io::Error>(self.get(&format!("/api/session/{id}/{what}"))?.unwrap_or(json!([])));
        Ok((of("permission")?, of("form")?))
    }

    /// Whether nothing has happened in a session since something was told about it.
    fn is_same(&self, id: &str, active: &IndexSet<String>, known: &Value) -> bool {
        let same = |key: &str| self.all[id]["time"][key] == known["info"]["time"][key];
        !active.contains(id) && known["active"] == false && ["updated", "idle"].into_iter().all(same)
    }

    /// What a session says now, without what it was asked first and what it has started.
    fn one(&mut self, id: &str, active: &IndexSet<String>) -> io::Result<Value> {
        let works = active.contains(id);
        let (permissions, forms) = if works { self.asks(id)? } else { Default::default() };
        Ok(json!({"info": self.all[id], "active": works, "permissions": permissions, "forms": forms}))
    }

    /// All about one that nobody has started, with its `family`. `known`: what was told about it the last time.
    fn whole(&mut self, id: &str, family: &[String], active: &IndexSet<String>, known: &Value) -> io::Result<Value> {
        let mut about = self.one(id, active)?;
        for key in ["messages", "first", "asked", "todos"] {
            about[key] = known[key].clone();
        }
        if !self.is_same(id, active, known) {
            let messages = self.go_on(id, &known["messages"])?;
            // Of a long turn the beginning, and of a list what is not told any more, is kept from before.
            let asked = messages.iter().rfind(|m| m["type"] == "user").map(|m| m["text"].clone());
            let todos = messages.iter().rev().flat_map(|m| list(&m["content"]).rev()).filter(|part| part["name"] == "todowrite");
            let todos = todos.map(|part| &part["state"]["input"]["todos"]).find(|todos| is_some(todos));
            if let Some(todos) = todos {
                about["todos"] = todos.clone();
            }
            if let Some(asked) = asked {
                about["asked"] = asked;
            } else if !is_some(&about["asked"]) {
                about["asked"] = self.wrote(id, "desc")?;
            }
            if !is_some(&about["first"]) {
                about["first"] = self.wrote(id, "asc")?;
            }
            about["messages"] = messages.into();
        }
        let mut children = vec![];
        for id in family {
            let mut child = self.one(id, active)?;
            if active.contains(id) {
                child["messages"] = self.messages(id, NEW)?.into();
            }
            children.push(child);
        }
        about["children"] = children.into();
        Ok(about)
    }
}

/// An id can be a part of an address.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) && !id.starts_with('.')
}

/// Leave out what is long and not needed: what a tool has said, what was written to a file, and pictures.
fn trim(message: &mut Value) {
    const KEPT: [&str; 11] = ["id", "type", "time", "text", "content", "model", "tokens", "error", "retry", "outcome", "metadata"];
    let Some(about) = message.as_object_mut() else { return };
    about.retain(|key, _| KEPT.contains(&key.as_str()));
    for part in message["content"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        if part.get("type").is_some_and(|kind| kind == "reasoning") {
            part.remove("text");
        }
        let Some(state) = part.get_mut("state").and_then(Value::as_object_mut) else { continue };
        state.remove("content");
        if matches!(state.get("status").and_then(Value::as_str), Some("completed" | "error")) {
            for (part, keys) in [("metadata", &["files", "diff"][..]), ("input", &["content", "oldString", "newString"])] {
                let part = state.get_mut(part).and_then(Value::as_object_mut);
                part.into_iter().for_each(|part| keys.iter().for_each(|key| drop(part.remove(*key))));
            }
        }
    }
}

/// Ask the server about its sessions: those at work, those with a tab in an open window, and those whose result nobody has
/// looked at yet. `folder`: where OpenCode keeps its states; `known`: what this has told before.
pub fn ask(service: &Service, folder: &Path, wish: &Wish, known: &[Value]) -> Option<Vec<Value>> {
    sessions(service, folder, wish, known).ok()
}

fn sessions(service: &Service, folder: &Path, wish: &Wish, known: &[Value]) -> io::Result<Vec<Value>> {
    let mut server = Server::open(service)?;
    let active = server.active()?;
    server.list("archived=false")?;
    let time = |info: &Value, key: &str| info["time"][key].as_f64().unwrap_or(0.0);
    let (own, all) = tabs(folder);
    let mut wanted: IndexSet<String> = wish.named.iter().cloned().collect();
    for window in &wish.windows {
        match own.get(&window.folder) {
            Some(tabs) if window.tabs => wanted.extend(tabs.iter().cloned()),
            None if window.tabs && !all.is_empty() => wanted.extend(all.iter().cloned()),
            // It shows a single one, most likely the latest there since it was opened.
            _ => {
                let there = |info: &&Value| info["location"]["directory"] == window.folder && !is_some(&info["parentID"]);
                let latest = server.all.values().filter(there).max_by(|a, b| time(a, "updated").total_cmp(&time(b, "updated")));
                wanted.extend(latest.filter(|info| time(info, "updated") >= window.since).map(|info| str_of(info, "id").to_owned()));
            }
        }
    }
    let (tabs, now): (HashSet<&str>, f64) = (own.values().flatten().chain(&all).map(String::as_str).collect(), clock::now() * 1000.0);
    for (id, info) in server.all.iter().filter(|(_, info)| !is_some(&info["parentID"])) {
        let is_news = time(info, "idle") > time(info, "viewed").max(now - NEWS);
        if is_news && (wish.app || tabs.contains(id.as_str())) {
            wanted.insert(id.clone());
        }
    }
    let mut roots = IndexSet::new();
    for id in active.iter().chain(&wanted) {
        if server.knows(id)? {
            let first = server.first(id)?;
            let archived = is_some(&server.all[&first]["time"]["archived"]);
            if active.contains(id) || first == *id && !archived {
                roots.insert(first);
            }
        }
    }
    let nothing = Value::Null;
    let of = |id: &str| known.iter().find(|d| d["info"]["id"] == id).unwrap_or(&nothing);
    for id in &roots {
        if server.is_same(id, &active, of(id)) {
            for child in list(&of(id)["children"]).map(|child| &child["info"]) {
                server.all.entry(str_of(child, "id").into()).or_insert_with(|| child.clone());
            }
        } else {
            server.list(&format!("parentID={id}"))?;
        }
    }
    let mut families: HashMap<String, Vec<String>> = HashMap::new();
    for id in server.all.keys() {
        let top = server.top(id);
        if top != *id {
            families.entry(top).or_default().push(id.clone());
        }
    }
    let whole = |id: &String| {
        let mut about = server.whole(id, families.get(id).map_or(&[], Vec::as_slice), &active, of(id))?;
        let folders = own.iter().filter(|(_, tabs)| tabs.contains(id)).map(|(folder, _)| folder);
        let everywhere = wish.windows.iter().filter(|_| all.contains(id)).map(|window| &window.folder);
        about["tabs"] = folders.chain(everywhere).cloned().collect();
        Ok(about)
    };
    roots.iter().map(whole).collect()
}

/// Carry out an order: `allow` or `deny` with a request, `steer` or `queue` with a session and `--prompt=…`, `stop` with a
/// session.
pub fn act(args: &[String]) -> Outcome {
    carry_out(&Folders::own().opencode, args)
}

fn carry_out(folder: &Path, args: &[String]) -> Outcome {
    let Some(mut server) = service(folder).and_then(|service| Server::open(&service).ok()) else { return Outcome::Failed };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        [verb @ ("allow" | "deny"), request] => {
            let Some((id, request)) = request.split_once('/').filter(|(id, request)| is_id(id) && is_id(request)) else {
                return Outcome::Failed;
            };
            let decision = if verb == "allow" { "once" } else { "reject" };
            server.tell(&format!("/api/session/{id}/permission/{request}/reply"), &json!({"decision": decision}))
        }
        [how @ ("steer" | "queue"), id, text] if is_id(id) => {
            let text = text.strip_prefix("--prompt=").unwrap_or_default();
            server.tell(&format!("/api/session/{id}/prompt"), &json!({"text": text, "delivery": how}))
        }
        ["stop", id] if is_id(id) => server.stop(id),
        _ => return Outcome::Failed,
    };
    match done {
        Ok(true) => Outcome::Done,
        Ok(false) => Outcome::Failed,
        Err(_) => Outcome::Unknown, // it was told, but nobody knows what came of it
    }
}

impl Server {
    fn tell(&mut self, path: &str, what: &Value) -> io::Result<bool> {
        self.talk.tell(path, what, self.end).map(|(yes, _)| yes)
    }

    /// Stop a session and all that it has started. These go on by themselves once its own turn is over, and each tells it when it
    /// ends, which starts it again.
    fn stop(&mut self, id: &str) -> io::Result<bool> {
        let interrupt = |id: &str| format!("/api/session/{id}/interrupt");
        let mut done = self.tell(&interrupt(id), &json!({}))?;
        let mut heard = 0;
        for child in self.active()? {
            if child != id && self.knows(&child)? && self.first(&child)? == id {
                done &= self.tell(&interrupt(&child), &json!({}))?;
                heard = 15;
            }
        }
        for _ in 0..heard {
            std::thread::sleep(Duration::from_millis(100));
            if self.active()?.contains(id) {
                return self.tell(&interrupt(id), &json!({}));
            }
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    use super::*;
    use crate::logs::tests::Folder;

    /// What the made-up server knows, and what it was asked.
    #[derive(Default)]
    struct Facts {
        active: Vec<String>,
        sessions: Vec<Value>,
        messages: HashMap<String, Vec<Value>>,
        permissions: HashMap<String, Value>,
        asked: Vec<String>,
        /// Its key; without it nothing is answered.
        key: String,
        /// A child that ends starts its parent again.
        wakes: Option<String>,
    }

    type Fake = Arc<Mutex<Facts>>;

    fn ago(seconds: f64) -> f64 {
        ((clock::now() - seconds) * 1000.0).round()
    }

    /// One that ended so many seconds ago, and was looked at or not.
    fn session(id: &str, folder: &str, idle: f64, viewed: bool) -> Value {
        let time = json!({"created": ago(9000.0), "updated": ago(idle), "idle": ago(idle), "viewed": viewed.then(|| ago(idle))});
        json!({"id": id, "title": id, "location": {"directory": folder}, "time": time})
    }

    impl Facts {
        fn answer(&mut self, verb: &str, path: &str, body: &str) -> (u16, Value) {
            let (path, query) = path.split_once('?').unwrap_or((path, ""));
            let of = |name: &str| query.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('='));
            let parts: Vec<&str> = path.split('/').collect();
            match (verb, &parts[..]) {
                ("GET", ["", "api", "session", "active"]) => (
                    200,
                    json!({"data": self.active.iter().map(|id| (id.clone(), json!({"type": "running"}))).collect::<serde_json::Map<_, _>>()}),
                ),
                ("GET", ["", "api", "session"]) => {
                    let fits = |s: &&Value| match of("parentID") {
                        Some(id) => s["parentID"] == id,
                        None => !is_some(&s["time"]["archived"]) && !is_some(&s["side"]),
                    };
                    (200, json!({"data": self.sessions.iter().filter(fits).collect::<Vec<_>>()}))
                }
                ("GET", ["", "api", "session", id]) => match self.sessions.iter().find(|s| s["id"] == *id) {
                    Some(info) => (200, json!({"data": info})),
                    None => (404, json!({"message": "Session not found"})),
                },
                ("GET", ["", "api", "session", id, "message"]) => {
                    let mut all = self.messages.get(*id).cloned().unwrap_or_default();
                    all.retain(|m| of("type").is_none_or(|kind| m["type"] == kind));
                    if of("order") == Some("desc") {
                        all.reverse();
                    }
                    all.truncate(of("limit").unwrap().parse().unwrap());
                    (200, json!({"data": all}))
                }
                ("GET", ["", "api", "session", id, what]) => {
                    (200, json!({"data": self.permissions.get(*id).filter(|_| *what == "permission").unwrap_or(&json!([]))}))
                }
                ("POST", ["", "api", "session", id, "interrupt"]) => {
                    let was = self.active.len();
                    self.active.retain(|active| active != id);
                    self.active.extend(self.wakes.take_if(|_| was > self.active.len()));
                    (200, json!({"interrupted": was > self.active.len()}))
                }
                ("POST", ["", "api", "session", _, "permission", "per_gone", "reply"]) => (404, json!({"message": "not found"})),
                ("POST", ["", "api", "session", _, "permission", _, "reply"]) => (204, Value::Null),
                ("POST", ["", "api", "session", _, "prompt"]) if body.contains("silence") => (0, Value::Null),
                ("POST", ["", "api", "session", _, "prompt"]) => (200, json!({"data": {}})),
                _ => (404, Value::Null),
            }
        }
    }

    fn serve(mut from: TcpStream, facts: &Fake) {
        let (mut said, mut some) = (vec![], [0; 5000]);
        while let Ok(n @ 1..) = from.read(&mut some) {
            said.extend_from_slice(&some[..n]);
            let text = String::from_utf8_lossy(&said).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
            let length = head.split("\r\n").find_map(|line| line.strip_prefix("Content-Length: ")?.parse().ok()).unwrap_or(0);
            if body.len() < length {
                continue;
            }
            said.clear();
            let (verb, path) = head.split_once(' ').map(|(verb, rest)| (verb, rest.split(' ').next().unwrap())).unwrap();
            let mut facts = facts.lock().unwrap();
            facts.asked.push(format!("{verb} {path} {body}").trim().to_owned());
            let (status, answer) = match head.contains(&format!("\r\nAuthorization: Basic {}\r\n", facts.key)) {
                true => facts.answer(verb, path, body),
                false => (401, Value::Null),
            };
            let answer = match status {
                0 => return, // it is gone before it says anything
                204 => "HTTP/1.1 204 No Content\r\n\r\n".to_owned(),
                _ => format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{answer}", answer.to_string().len()),
            };
            from.write_all(answer.as_bytes()).unwrap();
        }
    }

    struct Home {
        folder: Folder,
        facts: Fake,
    }

    fn home(sessions: Vec<Value>) -> Home {
        let (folder, server) = (Folder::new(), TcpListener::bind("127.0.0.1:0").unwrap());
        let url = format!("http://127.0.0.1:{}", server.local_addr().unwrap().port());
        folder.write("service.json", &[json!({"url": url, "pid": 7, "password": "geheim"})]);
        let facts: Fake = Arc::new(Mutex::new(Facts { sessions, key: "b3BlbmNvZGU6Z2VoZWlt".into(), ..Facts::default() }));
        let there = facts.clone();
        std::thread::spawn(move || server.incoming().flatten().for_each(|from| serve(from, &there)));
        Home { folder, facts }
    }

    impl Home {
        fn facts(&self) -> std::sync::MutexGuard<'_, Facts> {
            self.facts.lock().unwrap()
        }

        fn tabs(&self, tabs: Value) {
            let of = |ids: &Value| json!({"tabs": list(ids).map(|id| json!({"sessionID": id})).collect::<Vec<_>>()});
            let cwd: serde_json::Map<_, _> =
                tabs.as_object().unwrap().iter().filter(|(cwd, _)| *cwd != "*").map(|(cwd, ids)| (cwd.clone(), of(ids))).collect();
            self.folder.write("latest/tui/tabs.json", &[json!({"global": of(&tabs["*"]), "cwd": cwd})]);
        }

        fn ask(&self, wish: Wish, known: &[Value]) -> Vec<Value> {
            self.facts().asked.clear();
            ask(&service(&self.folder.0).unwrap(), &self.folder.0, &wish, known).unwrap()
        }

        fn ids(&self, wish: Wish) -> Vec<String> {
            let mut ids: Vec<String> = self.ask(wish, &[]).iter().map(|d| str_of(&d["info"], "id").to_owned()).collect();
            ids.sort();
            ids
        }

        fn act(&self, words: &str) -> (Outcome, Vec<String>) {
            self.facts().asked.clear();
            let words: Vec<String> = words.split('|').map(str::to_owned).collect();
            let outcome = carry_out(&self.folder.0, &words);
            let mut asked = std::mem::take(&mut self.facts().asked);
            asked.retain(|asked| asked.starts_with("POST"));
            (outcome, asked)
        }
    }

    fn windows(all: &[(&str, f64, bool)]) -> Wish {
        let one = |(folder, age, tabs): &(&str, f64, bool)| Window { folder: folder.to_string(), since: ago(*age), tabs: *tabs };
        Wish { windows: all.iter().map(one).collect(), ..Wish::default() }
    }

    #[test]
    fn its_key_goes_to_this_computer_only() {
        let folder = Folder::new();
        let at = |url: &str| {
            folder.write("service.json", &[json!({"url": url, "pid": 7, "password": "x"})]);
            service(&folder.0).map(|service| service.port)
        };
        assert_eq!((at("http://127.0.0.1:4096"), at("http://0.0.0.0:4096/")), (Some(4096), Some(4096)));
        for odd in
            ["http://example.com:80", "https://127.0.0.1:1", "http://127.0.0.1", "http://127.0.0.1:99999", "http://me@127.0.0.1:1", ""]
        {
            assert_eq!(at(odd), None, "{odd}");
        }
        assert_eq!([&b"M"[..], b"Ma", b"Man", b"\xff\xfe\xfd\xfc"].map(base64), ["TQ==", "TWE=", "TWFu", "//79/A=="]);
    }

    #[test]
    fn which_sessions_are_told() {
        let mut home = home(vec![
            session("ses_tab", "/w/shop", 5000.0, true),
            session("ses_other", "/w/shop", 10.0, true),
            session("ses_news", "/w/blog", 60.0, false),
            session("ses_old", "/w/blog", 90_000.0, false),
            session("ses_run", "/w/blog", 30.0, false),
        ]);
        home.tabs(json!({"/w/shop": ["ses_tab", "ses_gone"], "/w/blog": ["ses_news", "ses_old"]}));
        // Those in a tab of an open window. Of a closed one only what was not looked at, and not for ever.
        assert_eq!(home.ids(windows(&[("/w/shop", 100.0, true)])), ["ses_news", "ses_tab"]);
        assert!(home.facts().asked.iter().any(|asked| asked.contains("ses_gone")));
        home.ids(windows(&[("/w/shop", 100.0, true)]));
        assert!(!home.facts().asked.iter().any(|asked| asked.contains("ses_gone"))); // once is enough
        assert_eq!(home.ids(Wish::default()), ["ses_news"]);
        // One without tabs shows the latest since it was opened.
        assert_eq!(home.ids(windows(&[("/w/shop", 100.0, false)])), ["ses_news", "ses_other"]);
        assert_eq!(home.ids(windows(&[("/w/shop", 5.0, false)])), ["ses_news"]);
        assert_eq!(home.ids(windows(&[("/w/blog", 5.0, true)])), ["ses_news", "ses_old"]);
        // The app shows whatever is new. What Paseo runs is asked for by name.
        assert_eq!(home.ids(Wish { app: true, ..Wish::default() }), ["ses_news", "ses_run"]);
        assert_eq!(home.ids(Wish { named: vec!["ses_other".into(), "../x".into()], ..Wish::default() }), ["ses_news", "ses_other"]);
        // Tabs may be the same in all windows.
        home.tabs(json!({"*": ["ses_other"]}));
        assert_eq!(home.ids(windows(&[("/w/any", 5.0, true)])), ["ses_other"]);
        // Whoever works is told in any case, by the first one above it. A copy that no list has belongs to where it was made.
        let child = |id: &str, more: Value| {
            let mut info = session(id, "/w/shop", 9.0, false);
            info.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            info
        };
        let below = child("ses_below", json!({"parentID": "ses_child", "side": true}));
        home.facts().sessions.extend([
            child("ses_child", json!({"parentID": "ses_root", "side": true})),
            below,
            child("ses_root", json!({"side": true})),
            child("ses_aside", json!({"fork": {"sessionID": "ses_run"}, "side": true})),
            child("ses_away", json!({"time": {"archived": 5, "updated": 5}})),
        ]);
        home.facts().active = vec!["ses_below".into(), "ses_aside".into()];
        assert_eq!(home.ids(Wish::default()), ["ses_root", "ses_run"]);
        home.tabs(json!({"/w/shop": ["ses_away"]}));
        home.facts().active.clear();
        assert_eq!(home.ids(windows(&[("/w/shop", 5.0, true)])), [""; 0]);
        // Without its key it says nothing.
        home.facts().key = "other".into();
        assert_eq!(ask(&service(&home.folder.0).unwrap(), &home.folder.0, &Wish::default(), &[]), None);
        home.folder = Folder::new();
        assert_eq!(service(&home.folder.0), None);
    }

    #[test]
    fn what_has_not_changed_is_not_asked_again() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, true)]);
        home.tabs(json!({"/w/shop": ["ses_a"]}));
        let says =
            |id: usize| json!({"id": format!("m{id}"), "type": if id == 0 { "user" } else { "assistant" }, "text": format!("t{id}")});
        home.facts().messages.insert("ses_a".into(), (0..50).map(says).collect());
        let wish = || windows(&[("/w/shop", 100.0, true)]);
        let count = |home: &Home| home.facts().asked.iter().filter(|asked| asked.contains("/message")).count();
        let ids = |d: &Value| list(&d["messages"]).map(|m| str_of(m, "id").to_owned()).collect::<Vec<_>>();
        let first = home.ask(wish(), &[]);
        assert_eq!((ids(&first[0]).len(), count(&home)), (40, 3)); // its latest ones, and the first and last of the user
        assert_eq!((&first[0]["first"], &first[0]["asked"]), (&json!("t0"), &json!("t0")));
        let second = home.ask(wish(), &first);
        assert_eq!((&second, count(&home)), (&first, 0));
        // While it works only the end is asked for.
        home.facts().active = vec!["ses_a".into()];
        home.facts().messages.get_mut("ses_a").unwrap().extend((50..52).map(says));
        let third = home.ask(wish(), &second);
        assert_eq!((ids(&third[0]).len(), ids(&third[0]).last().unwrap().as_str(), count(&home)), (40, "m51", 1));
        assert_eq!(third[0]["asked"], "t0"); // still known, though it is long ago
        // More than that has happened since, or some of it was taken back.
        home.facts().messages.get_mut("ses_a").unwrap().extend((52..70).map(says));
        let fourth = home.ask(wish(), &third);
        assert_eq!((ids(&fourth[0])[0].as_str(), ids(&fourth[0]).last().unwrap().as_str(), count(&home)), ("m30", "m69", 2));
        home.facts().messages.get_mut("ses_a").unwrap().truncate(60);
        assert_eq!(ids(&home.ask(wish(), &fourth)[0]).last().unwrap(), "m59");
    }

    #[test]
    fn orders_reach_it() {
        let mut sessions = vec![session("ses_a", "/w/shop", 60.0, true)];
        sessions.extend(["ses_b", "ses_c"].map(|id| {
            let mut info = session(id, "/w/shop", 60.0, true);
            info["parentID"] = "ses_a".into();
            info
        }));
        let home = home(sessions);
        let told = |path: &str, body: Value| (Outcome::Done, vec![format!("POST /api/session/{path} {body}")]);
        assert_eq!(home.act("allow|ses_a/per_1"), told("ses_a/permission/per_1/reply", json!({"decision": "once"})));
        assert_eq!(home.act("deny|ses_a/per_1"), told("ses_a/permission/per_1/reply", json!({"decision": "reject"})));
        assert_eq!(home.act("allow|ses_a/per_gone").0, Outcome::Failed);
        assert_eq!(home.act("queue|ses_a|--prompt=/x \"çığ\""), told("ses_a/prompt", json!({"text": "/x \"çığ\"", "delivery": "queue"})));
        assert_eq!(home.act("steer|ses_a|--prompt=silence").0, Outcome::Unknown); // it may have heard that
        for odd in ["allow|ses_a", "allow|ses_a/../x", "stop|ses_a/x", "stop", "delete|ses_a", "steer|ses_a?x|--prompt=x"] {
            assert_eq!(home.act(odd), (Outcome::Failed, vec![]), "{odd}");
        }
        // Its subagents go on without it, and what they report starts it again.
        home.facts().active = vec!["ses_b".into(), "ses_c".into(), "ses_other".into()];
        home.facts().wakes = Some("ses_a".into());
        let (outcome, asked) = home.act("stop|ses_a");
        let stopped: Vec<&str> = asked.iter().map(|asked| asked.split('/').nth(3).unwrap()).collect();
        assert_eq!((outcome, stopped), (Outcome::Done, vec!["ses_a", "ses_b", "ses_c", "ses_a"]));
        assert_eq!(home.facts().active, ["ses_other"]);
        fs::remove_file(home.folder.0.join("service.json")).unwrap();
        assert_eq!(home.act("stop|ses_a").0, Outcome::Failed);
    }
}
