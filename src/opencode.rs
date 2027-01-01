//! OpenCode's server: its windows and its app on one computer all talk to the same one, which runs the sessions and goes on
//! without a window. It is asked only what changes nothing there: some questions would start the tools of a project. Nor is
//! one ever started here.
//!
//! Before version 2 each window was on its own, as it still is with `--standalone`; nobody else can ask these.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use indexmap::{IndexMap, IndexSet};
use serde_json::{Value, json};

use crate::act::Outcome;
use crate::collector::{NEWS, bundle};
use crate::direct::OLD;
use crate::http::{Talk, is_late, is_yes, odd};
use crate::json::{self, is_some, list, str_of};
use crate::logs::is_from_user;
use crate::paths::{Folders, entries};
use crate::words::program_name;
use crate::{clock, sys};

/// How long all answers together may take, and each of them once it is known which sessions there are.
const PATIENCE: Duration = Duration::from_secs(5);
const EACH: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 1500 }); // tests do not wait that long
/// How many of its latest messages tell what a session does, and how many are new at most since the last look at it.
const LATEST: usize = 40;
const NEW: usize = 4;
/// Bytes that are too many for messages that are asked for all the time, and for how many milliseconds only the last one is then.
const HEAVY: usize = if cfg!(test) { 64 << 10 } else { 4 << 20 };
const LIGHTER: f64 = 5.0 * 60.0 * 1000.0;
/// Bytes that are enough for one look; what is left has to wait for the next one.
const ENOUGH: usize = 64 << 20;
/// Milliseconds after which a window in front would have told that somebody has seen a result.
const AT_ONCE: f64 = 1000.0;

/// What a process of OpenCode is there for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// It shows several sessions in a terminal, or a single one.
    Window {
        several: bool,
    },
    Server,
    /// What the commands of its sessions run in, so that they outlive the server.
    Keeper,
    App,
}

pub fn part_of(args: &str) -> Option<Part> {
    if !args.contains("opencode") && !args.contains("OpenCode") {
        return None;
    }
    // What only answers or changes something, and is gone soon.
    const OTHERS: &str = " acp agent api auth completion db debug export github help import login logout machine mcp models pair plugin pr \
                          providers reload service session stats uninstall update upgrade web --help --version -h -v ";
    let args = args.replace("/Library/Application Support/", "/Library/Application-Support/");
    if args.contains(".app/Contents/MacOS/") && bundle(&args).is_some_and(|(name, own)| own && name.starts_with("OpenCode")) {
        return Some(Part::App);
    }
    let order = args.split(' ').nth(1).unwrap_or("");
    match program_name(&args).trim_end_matches(".exe") {
        "opencode-desktop" => Some(Part::App),
        "opencode-pty" => Some(Part::Keeper),
        "opencode" | "opencode2" | "opencode-cli" | "opencode-native" => match order {
            "serve" => Some(Part::Server),
            "mini" | "run" => Some(Part::Window { several: false }),
            order if !order.is_empty() && OTHERS.contains(&format!(" {order} ")) => None,
            _ => Some(Part::Window { several: true }),
        },
        _ => None,
    }
}

/// The session that a window was opened with, if it was told one and does not go on with a copy of it.
pub fn session_in(args: &str) -> Option<&str> {
    if args.contains(" --fork") {
        return None;
    }
    let mut words = args.split(' ');
    let named = words.by_ref().find_map(|word| match word {
        "-s" | "--session" => Some(None),
        word => word.strip_prefix("--session=").map(Some),
    })?;
    named.or_else(|| words.next())
}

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
    pub pid: i32,
    pub folder: String,
    /// In Unix milliseconds.
    pub since: f64,
    /// Whether it may show several sessions.
    pub several: bool,
    /// Its terminal shows all agents by itself: then it has tabs only if the user wants them.
    pub herd: bool,
    /// The one that it was opened with, if it was told so.
    pub session: Option<String>,
}

/// Which sessions have a tab.
struct Tabs {
    /// Folder of a window -> their ids; or the same ones in all windows.
    own: HashMap<String, Vec<String>>,
    all: Vec<String>,
    /// What the user wants, if he said so.
    are_on: Option<bool>,
}

impl Tabs {
    /// `states`: where OpenCode keeps them; `settings`: where the user turns them off, or shares them among all windows. What was
    /// written down under another setting is not on any screen.
    fn read(states: &Path, settings: &Path) -> Tabs {
        let read = |path: &Path| fs::read_to_string(path).ok().and_then(|text| json::parse_settings(&text)).unwrap_or_default();
        let set = &read(&settings.join("cli.json"))["tabs"];
        let are_on = match str_of(set, "mode") {
            "on" => Some(true),
            "off" => Some(false),
            "" => set["enabled"].as_bool(),
            _ => None,
        };
        let mut tabs = Tabs { own: HashMap::new(), all: vec![], are_on };
        let ids = |tabs: &Value| list(&tabs["tabs"]).map(|tab| str_of(tab, "sessionID").to_owned()).collect::<Vec<_>>();
        // One file for each channel that OpenCode was released on.
        for channel in entries(states).iter().filter(|_| are_on != Some(false)) {
            let file = read(&channel.join("tui/tabs.json"));
            if set["scope"] == "global" {
                tabs.all.extend(ids(&file["global"]));
                continue;
            }
            for (folder, some) in file["cwd"].as_object().into_iter().flatten() {
                tabs.own.entry(folder.clone()).or_default().extend(ids(some));
            }
        }
        tabs
    }

    /// Those in this window, if it has any.
    fn of(&self, window: &Window) -> Option<Vec<String>> {
        let has_tabs = window.several && self.are_on.unwrap_or(!window.herd);
        has_tabs.then(|| self.own.get(&window.folder).unwrap_or(&self.all).clone())
    }
}

struct Server<'a> {
    service: &'a Service,
    talk: Talk,
    /// Since when it is asked, in Unix milliseconds, and until when.
    begun: f64,
    end: Instant,
    /// How long one answer may take, and how many bytes the last one had, and all together.
    pace: Duration,
    length: usize,
    total: usize,
    /// Whether one of them took too long.
    late: bool,
    /// The sessions at work.
    active: IndexSet<String>,
    /// Session -> what goes on for it in the background, whether its turn is over or not, and may ask for something: a script, or
    /// a picture that is made.
    jobs: Vec<(String, String)>,
    /// The sessions that have left a command there.
    commands: HashSet<String>,
    /// All that are known so far, the latest first.
    all: IndexMap<String, Value>,
}

impl Server<'_> {
    fn open(service: &Service) -> io::Result<Server<'_>> {
        let (talk, end) = (Talk::at_port(service.port, &service.key, PATIENCE)?, Instant::now() + PATIENCE);
        let (active, jobs, commands, all) = (IndexSet::new(), vec![], HashSet::new(), IndexMap::new());
        let begun = clock::now() * 1000.0;
        Ok(Server { service, talk, begun, end, pace: PATIENCE, length: 0, total: 0, late: false, active, jobs, commands, all })
    }

    /// What it answers, or the status with which it refuses to; 0 if that is too much, as with many pictures, and 408 if it takes
    /// too long.
    fn get(&mut self, path: &str) -> io::Result<Result<Value, u16>> {
        if Instant::now() >= self.end {
            return Err(ErrorKind::TimedOut.into());
        }
        let end = self.end.min(Instant::now() + self.pace);
        match self.talk.ask(path).and_then(|()| self.talk.heard(end)) {
            Ok((status, said)) if is_yes(status) => {
                self.length = said.len();
                self.total += self.length;
                if self.total > ENOUGH {
                    self.end = Instant::now();
                }
                let mut said = json::parse(&said).ok_or_else(odd)?;
                Ok(Ok(said.get_mut("data").map(Value::take).unwrap_or_default()))
            }
            Ok((status, _)) => Ok(Err(status)),
            Err(e) if is_late(&e) && Instant::now() >= self.end => Err(e),
            Err(e) => {
                self.talk = Talk::at_port(self.service.port, &self.service.key, PATIENCE)?;
                self.late |= is_late(&e);
                Ok(Err(if is_late(&e) { 408 } else { 0 }))
            }
        }
    }

    /// The same of a session, which may have been deleted in the meantime: then it is nothing.
    fn of(&mut self, id: &str, what: &str) -> io::Result<Value> {
        match self.get(&format!("/api/session/{id}/{what}"))? {
            Ok(said) => Ok(said),
            Err(404) => Ok(Value::Null),
            Err(_) => Err(odd()),
        }
    }

    /// Find out who is at work.
    fn look(&mut self) -> io::Result<()> {
        let active = self.get("/api/session/active")?.map_err(|_| odd())?;
        self.active = active.as_object().ok_or_else(odd)?.keys().cloned().collect();
        // An experiment of OpenCode: a server that knows nothing of it is not asked again.
        static WITHOUT: AtomicI32 = AtomicI32::new(0);
        (self.jobs, self.commands) = (vec![], HashSet::new());
        if WITHOUT.load(Ordering::Relaxed) != self.service.pid {
            match self.get("/api/experimental/job?status=running")? {
                Ok(jobs) => {
                    for job in list(&jobs) {
                        let (of, id) = (str_of(job, "sessionID").to_owned(), str_of(job, "id").to_owned());
                        match str_of(job, "kind") {
                            "shell" => drop(self.commands.insert(of)),
                            _ if is_id(&of) && is_id(&id) => self.jobs.push((of, id)),
                            _ => {}
                        }
                    }
                }
                Err(0 | 408 | 500..) => return Err(odd()),
                Err(_) => WITHOUT.store(self.service.pid, Ordering::Relaxed),
            }
        }
        Ok(())
    }

    /// Whether a session is at work, or something goes on for it.
    fn goes_on(&self, id: &str) -> bool {
        self.active.contains(id) || self.jobs.iter().any(|(of, _)| of == id)
    }

    /// Get to know those that a list tells.
    fn list(&mut self, wish: &str) -> io::Result<()> {
        let listed = self.get(&format!("/api/session?limit=100&{wish}"))?.map_err(|_| odd())?;
        for info in list(&listed).filter(|info| is_id(str_of(info, "id"))) {
            self.all.insert(str_of(info, "id").into(), info.clone());
        }
        Ok(())
    }

    /// Get to know all that a session has started, and what these have. One that is as it was before has started nothing since.
    fn started(&mut self, id: &str, known: &Value) -> io::Result<()> {
        let mut open = vec![id.to_owned()];
        while let Some(id) = open.pop() {
            self.list(&format!("parentID={id}"))?;
            let same = |info: &Value| {
                list(&known["children"]).any(|child| child["info"]["id"] == info["id"] && child["info"]["time"] == info["time"])
            };
            open.extend(self.all.iter().filter(|(_, info)| info["parentID"] == id && !same(info)).map(|(id, _)| id.clone()));
        }
        Ok(())
    }

    /// Whether there is a session with this id; then it is known now.
    fn knows(&mut self, id: &str) -> io::Result<bool> {
        // One that was deleted seldom comes back, and the server notes down each question that it cannot answer.
        static GONE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
        if self.all.contains_key(id) {
            return Ok(true);
        }
        if !is_id(id) || !self.active.contains(id) && GONE.lock().unwrap().contains(id) {
            return Ok(false);
        }
        let mut info = match self.get(&format!("/api/session/{id}"))? {
            Ok(info) => info,
            Err(404) => {
                GONE.lock().unwrap().insert(id.into());
                return Ok(false);
            }
            Err(_) => return Err(odd()),
        };
        // A question that was asked aside is a copy, which no list tells, and has its answer in the tab of the first one.
        if is_some(&info["fork"]) {
            match self.get(&format!("/api/experimental/session/{id}/side/metadata"))? {
                Ok(side) if is_some(&side["mainSessionID"]) => info["parentID"] = side["mainSessionID"].clone(),
                Ok(_) | Err(404) => {}
                Err(_) => return Err(odd()), // it may be either
            }
        }
        self.all.insert(id.into(), info);
        Ok(true)
    }

    /// The session that has started this one.
    fn above(&self, id: &str) -> Option<String> {
        Some(str_of(self.all.get(id)?, "parentID")).filter(|id| !id.is_empty()).map(str::to_owned)
    }

    /// The first one above it that is known, or itself.
    fn top(&self, id: &str) -> String {
        let above = |id: &String| self.above(id).filter(|above| self.all.contains_key(above));
        std::iter::successors(Some(id.to_owned()), above).take(16).last().unwrap_or_default()
    }

    /// The first one of all above a session, or itself; None if there is no such session.
    fn first(&mut self, id: &str) -> io::Result<Option<String>> {
        if !self.knows(id)? {
            return Ok(None);
        }
        let mut top = self.top(id);
        while let Some(above) = self.above(&top).filter(|above| !self.all.contains_key(above)) {
            if !self.knows(&above)? {
                break; // it was deleted
            }
            top = self.top(&above);
        }
        Ok(Some(top))
    }

    /// What a window without tabs shows: the one that it was opened with, or most likely the latest there since then. In one for
    /// several sessions the user may have gone from one to the other.
    fn shown_in(&mut self, window: &Window) -> Vec<String> {
        let named = window.session.iter().filter(|id| matches!(self.knows(id), Ok(true)));
        let mut shown: Vec<String> = named.cloned().collect();
        if shown.is_empty() || window.several {
            let is_there = |info: &&Value| info["location"]["directory"] == window.folder && !is_some(&info["parentID"]);
            let all = self.all.values().filter(is_there).filter(|info| time(info, "updated") >= window.since);
            let latest = all.max_by(|a, b| time(a, "updated").total_cmp(&time(b, "updated")));
            shown.extend(latest.map(|info| str_of(info, "id").to_owned()));
            shown.dedup();
        }
        shown
    }

    /// So many of its latest messages, the oldest first. None if that is too much: the pictures in them come along.
    fn messages(&mut self, id: &str, count: usize) -> io::Result<Option<Vec<Value>>> {
        let mut all = match self.get(&format!("/api/session/{id}/message?order=desc&limit={count}"))? {
            Ok(Value::Array(all)) => all,
            Ok(_) | Err(404) => vec![],
            Err(0 | 408) => return Ok(None),
            Err(_) => return Err(odd()),
        };
        all.reverse();
        all.iter_mut().for_each(trim);
        Ok(Some(all))
    }

    /// The latest one alone, and once its turn is over also what it has said at last.
    fn last(&mut self, id: &str) -> io::Result<Vec<Value>> {
        let last = self.messages(id, 1)?.unwrap_or_default();
        let is_over = last.first().is_some_and(|m| m["type"] == "idle");
        let more = if is_over { self.messages(id, 2)? } else { None };
        Ok(more.unwrap_or(last))
    }

    /// Its latest messages, with those that are `known` already.
    fn go_on(&mut self, id: &str, known: &Value, about: &mut Value) -> io::Result<Vec<Value>> {
        let (before, now) = (known["messages"].as_array().map_or(&[][..], Vec::as_slice), clock::now() * 1000.0);
        if known["heavy"].as_f64().is_some_and(|since| now - since < LIGHTER) {
            return Ok(joined(before, self.last(id)?));
        }
        about["heavy"] = Value::Null;
        if !before.is_empty() {
            let new = self.messages(id, NEW)?;
            if new.is_none() || self.length > HEAVY {
                about["heavy"] = now.into();
            }
            match new {
                Some(new) if new.first().is_some_and(|first| before.iter().any(|m| m["id"] == first["id"])) => {
                    return Ok(joined(before, new));
                }
                None => return Ok(joined(before, self.last(id)?)),
                _ => {} // more has happened since, or some of it was taken back
            }
        }
        for count in [LATEST, NEW] {
            if let Some(all) = self.messages(id, count)? {
                return Ok(all);
            }
        }
        let last = self.last(id)?;
        Ok(if last.is_empty() { before.to_vec() } else { last })
    }

    /// The first or last message of the user. He may have sent nothing but pictures.
    fn wrote(&mut self, id: &str, order: &str) -> io::Result<Value> {
        match self.get(&format!("/api/session/{id}/message?type=user&limit=1&order={order}"))? {
            Ok(said) => Ok(list(&said).next().map(|m| json!({"id": m["id"], "text": m["text"]})).unwrap_or_default()),
            Err(0 | 404) => Ok(json!({"text": ""})),
            Err(408) => Ok(Value::Null),
            Err(_) => Err(odd()),
        }
    }

    /// Whether nothing has happened in a session since all was told about it.
    fn is_same(&self, id: &str, known: &Value) -> bool {
        let same = |key: &str| self.all[id]["time"][key] == known["info"]["time"][key];
        let is_all = known["active"] == false && known["unsure"].is_null() && known["late"] == false;
        is_all && !self.active.contains(id) && ["updated", "idle"].into_iter().all(same)
    }

    /// What a session is and what it waits for: the user has to allow something, or to answer. What it has left in the background
    /// may ask too, when its own turn is over. `about`: what was known about it before. What nobody can tell now stays as it was
    /// for a moment; then it may have been answered. Whether all was told.
    fn one(&mut self, id: &str, about: &mut Value) -> bool {
        let (active, now) = (self.active.contains(id), clock::now() * 1000.0);
        about["info"] = self.all[id].clone();
        about["active"] = active.into();
        about["job"] = (self.goes_on(id) && !active).into();
        let mut is_told = true;
        for (key, what) in [("permissions", "permission"), ("forms", "form")] {
            if let Ok(said) = self.of(id, what) {
                (about[key], about["deaf"][key]) = (said, Value::Null);
                continue;
            }
            is_told = false;
            let since = about["deaf"][key].as_f64().unwrap_or(now);
            about["deaf"][key] = since.into();
            if now - since > OLD * 1000.0 {
                about[key] = json!([]);
            }
        }
        is_told
    }

    /// The same of one that nobody has started, with those that it has started.
    fn waits(&mut self, id: &str, known: &Value, about: &mut Value) -> bool {
        let is_known = matches!(self.knows(id), Ok(true));
        let infos = std::iter::once(known).chain(list(&known["children"])).map(|d| &d["info"]);
        for info in infos.filter(|info| info.is_object()) {
            self.all.entry(str_of(info, "id").into()).or_insert_with(|| info.clone());
        }
        if !self.all.contains_key(id) {
            return false;
        }
        let mut is_told = self.one(id, about) && is_known;
        // A result that lay there for a while and is not new any more was seen for sure. One that was seen at once may be in a
        // terminal that does not tell whether it is in front, like most of tmux.
        let (idle, viewed) = (time(&about["info"], "idle"), time(&about["info"], "viewed"));
        if is_known && idle > viewed && self.begun - idle > AT_ONCE {
            about["lay"] = idle.into();
        }
        let mut children = vec![];
        for id in self.family(id, true) {
            let before = list(&known["children"]).find(|child| child["info"]["id"] == id);
            let mut child = before.cloned().unwrap_or_else(|| json!({}));
            is_told &= self.one(&id, &mut child);
            children.push(child);
        }
        about["children"] = self.with_done(id, children);
        is_told
    }

    /// The rest about it: what was said, and what those that it has started have cost.
    fn tell_all(&mut self, id: &str, known: &Value, about: &mut Value) -> io::Result<()> {
        self.late = false;
        if !self.is_same(id, known) {
            self.started(id, known)?;
            self.tell_messages(id, known, about)?;
        }
        let mut children: Vec<Value> =
            list(&about["children"]).filter(|child| self.goes_on(str_of(&child["info"], "id"))).cloned().collect();
        for child in &mut children {
            if let Some(latest) = self.messages(str_of(&child["info"], "id"), NEW)? {
                child["messages"] = latest.into();
            }
        }
        about["children"] = self.with_done(id, children);
        about["late"] = self.late.into(); // then it is asked for once more, even if nothing happens there
        Ok(())
    }

    /// Those that a session has started, and what they have: either whoever is at work, or everybody else.
    fn family(&self, id: &str, at_work: bool) -> Vec<String> {
        let is_one = |one: &&String| *one != id && self.goes_on(one) == at_work && self.top(one) == id;
        self.all.keys().filter(is_one).cloned().collect()
    }

    fn with_done(&self, id: &str, mut at_work: Vec<Value>) -> Value {
        at_work.extend(self.family(id, false).iter().map(|id| json!({"info": self.all[id], "active": false})));
        at_work.into()
    }

    /// What was said in it. Of a long turn the beginning, and of its plan what is not told any more, is known from before.
    fn tell_messages(&mut self, id: &str, known: &Value, about: &mut Value) -> io::Result<()> {
        let mut messages = self.go_on(id, known, about)?;
        // What the user took back stays there until he writes on, and what came before that is all that counts.
        let undone = self.all[id]["revert"]["messageID"].clone();
        let is_undone = is_some(&undone);
        if is_undone {
            messages.truncate(messages.iter().position(|m| m["id"] == undone).unwrap_or(0));
        }
        let asked = messages.iter().rfind(|m| m["type"] == "user").map(|m| m["text"].clone());
        about["asked"] = match asked {
            Some(asked) => asked,
            None if is_undone => Value::Null,
            None if known["asked"].is_null() => self.wrote(id, "desc")?["text"].clone(),
            None => known["asked"].clone(),
        };
        let first = if known["first"].is_null() { self.wrote(id, "asc")? } else { known["first"].clone() };
        about["first"] = if is_undone && first["id"] == undone { Value::Null } else { first };
        // Its plan, and whether it has done something about it since the user wrote to it.
        let is_plan = |part: &&Value| part["name"] == "todowrite" && part["state"]["status"] == "completed";
        let plan_in = |m: &Value| Some(list(&m["content"]).rfind(is_plan)?["state"]["input"]["todos"].clone());
        let plan = messages.iter().enumerate().rev().find_map(|(i, m)| Some((i, plan_in(m)?)));
        let wrote = messages.iter().rposition(|m| m["type"] == "user" && is_from_user(&m["text"]));
        about["wrote"] = wrote.map_or_else(|| known["wrote"].clone(), |at| messages[at]["time"]["created"].clone());
        let goes_on = messages.iter().any(|m| list(&known["messages"]).any(|before| before["id"] == m["id"]));
        (about["todos"], about["listed"]) = match plan {
            Some((i, todos)) => (todos, wrote.is_none_or(|wrote| wrote < i).into()),
            None if goes_on && !is_undone => (known["todos"].clone(), (wrote.is_none() && known["listed"] == true).into()),
            None => (Value::Null, false.into()), // what was said in between may have changed it
        };
        about["messages"] = messages.into();
        Ok(())
    }
}

fn time(info: &Value, key: &str) -> f64 {
    info["time"][key].as_f64().unwrap_or(0.0)
}

/// The latest messages of those that were there and those that are `new`; one that is among both is there once. The first after a
/// `gap` is marked: more may have been said before it.
fn joined(before: &[Value], mut new: Vec<Value>) -> Vec<Value> {
    let known = new.first().and_then(|first| before.iter().position(|m| m["id"] == first["id"]));
    if let Some(first) = new.first_mut()
        && known.map_or(!before.is_empty(), |at| before[at]["gap"] == true)
    {
        first["gap"] = true.into();
    }
    let at = known.unwrap_or(before.len());
    let kept = (at + new.len()).saturating_sub(LATEST).min(at);
    before[kept..at].iter().cloned().chain(new).collect()
}

/// One that can be a part of an address, as OpenCode makes them; the user may name his sessions himself.
fn is_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

/// Leave out what is long and not needed: what a tool has said, what was written to a file, and pictures.
fn trim(message: &mut Value) {
    const KEPT: [&str; 10] = ["id", "type", "time", "text", "content", "model", "tokens", "error", "retry", "outcome"];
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
/// looked at yet. `states` and `settings`: where OpenCode keeps these; `known`: what this has told before.
pub fn ask(service: &Service, (states, settings): (&Path, &Path), wish: &Wish, known: &[Value]) -> Option<Vec<Value>> {
    sessions(service, &Tabs::read(states, settings), wish, known).ok()
}

fn sessions(service: &Service, tabs: &Tabs, wish: &Wish, known: &[Value]) -> io::Result<Vec<Value>> {
    let mut server = Server::open(service)?;
    server.look()?;
    server.list("archived=false&parentID=null")?;
    server.pace = EACH;
    let mut wanted: IndexSet<String> = wish.named.iter().cloned().collect();
    // Session -> the windows that show it.
    let mut windows: HashMap<String, Vec<i32>> = HashMap::new();
    for window in &wish.windows {
        let shown = tabs.of(window).unwrap_or_else(|| server.shown_in(window));
        shown.iter().for_each(|id| windows.entry(id.clone()).or_default().push(window.pid));
        wanted.extend(shown);
    }
    let (have_tab, now): (HashSet<&String>, f64) = (tabs.own.values().flatten().chain(&tabs.all).collect(), clock::now() * 1000.0);
    for (id, info) in server.all.iter().filter(|(_, info)| !is_some(&info["parentID"])) {
        if time(info, "idle") > time(info, "viewed").max(now - NEWS * 1000.0) && (wish.app || have_tab.contains(id)) {
            wanted.insert(id.clone());
        }
    }
    let mut roots = IndexSet::new();
    let with_jobs: Vec<String> = server.jobs.iter().map(|(of, _)| of.clone()).collect();
    for id in server.active.clone().iter().chain(&with_jobs).chain(&wanted) {
        match server.first(id) {
            Ok(Some(first)) => {
                let archived = is_some(&server.all[&first]["time"]["archived"]);
                if server.goes_on(id) || first == *id && !archived {
                    roots.insert(first);
                }
            }
            // Nobody can tell now what it is, so it stays what it was.
            Err(_) if known.iter().any(|d| d["info"]["id"] == **id) => drop(roots.insert(id.clone())),
            _ => {} // it was deleted, or nothing is known about it yet
        }
    }
    let nothing = json!({});
    let mut told = vec![];
    // Who needs the user comes first, and the rest while there is time.
    for id in &roots {
        let known = known.iter().find(|d| d["info"]["id"] == *id).unwrap_or(&nothing);
        let mut about = known.clone();
        let is_told = server.waits(id, known, &mut about);
        about["windows"] = windows.get(id).cloned().unwrap_or_default().into();
        told.push((id, known, about, is_told));
    }
    told.retain(|(id, ..)| server.all.contains_key(*id));
    for (id, known, about, is_told) in &mut told {
        // One that it cannot tell about hides no other, and what was known about it holds for a while.
        let is_all = server.tell_all(id, known, about).is_ok() && *is_told;
        let since = known["unsure"].as_f64().unwrap_or(if known["info"].is_object() { now } else { 0.0 });
        about["unsure"] = if is_all { Value::Null } else { since.into() };
    }
    let mut told: Vec<Value> = told.into_iter().map(|(_, _, about, _)| about).collect();
    // Whether a command runs there for a session that is none of these.
    let is_told = |of: &String| told.iter().any(|d| std::iter::once(d).chain(list(&d["children"])).any(|d| d["info"]["id"] == *of));
    let others = !server.commands.iter().all(is_told);
    told.iter_mut().for_each(|about| about["others"] = others.into());
    Ok(told)
}

/// Carry out an order: `allow` or `deny` with a request, `steer` or `queue` with a session and `--prompt=…`, `stop` with a
/// session.
pub fn act(args: &[String]) -> Outcome {
    // A server that was killed leaves its note behind, and somebody else may listen there now.
    let is_there = |pid: i32| sys::is_own(pid) && part_of(&sys::arguments(pid).join(" ")) == Some(Part::Server);
    let service = service(&Folders::own().opencode).filter(|service| is_there(service.pid));
    service.map_or(Outcome::Failed, |service| carry_out(&service, args))
}

fn carry_out(service: &Service, args: &[String]) -> Outcome {
    let Ok(mut server) = Server::open(service) else { return Outcome::Failed };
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

impl Server<'_> {
    fn tell(&mut self, path: &str, what: &Value) -> io::Result<bool> {
        self.talk.tell(path, what, self.end)
    }

    /// Stop a session and all that it has started, until none of them is at work. Its subagents and jobs go on by themselves once its
    /// own turn is over, and each tells it when it ends, which starts it again.
    fn stop(&mut self, id: &str) -> io::Result<bool> {
        const MOMENT: Duration = Duration::from_millis(100);
        if !self.knows(id)? {
            return Ok(false);
        }
        let (mut quiet, end) = (0, Instant::now() + 30 * MOMENT);
        while quiet < 4 && Instant::now() < end {
            self.look()?;
            quiet += 1;
            let turns = self.active.iter().map(|of| (of.clone(), format!("/api/session/{of}/interrupt")));
            let cancel = |job: &String| format!("/api/experimental/job/{job}/cancel?quiet=true");
            let jobs = self.jobs.iter().map(|(of, job)| (of.clone(), cancel(job)));
            for (of, how) in jobs.chain(turns).collect::<Vec<_>>() {
                if self.first(&of)?.is_some_and(|first| first == id) {
                    self.tell(&how, &json!({}))?;
                    quiet = 0;
                }
            }
            std::thread::sleep(MOMENT);
        }
        Ok(quiet > 0)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    use super::*;
    use crate::logs::tests::Folder;
    use crate::words::State;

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
        /// They were told to stop, and are still at it.
        ending: Vec<String>,
        /// A child that ends starts its parent again.
        wakes: Option<String>,
        /// What was left in the background: its session, its id and what it is.
        jobs: Vec<(&'static str, &'static str, &'static str)>,
        /// What it cannot tell now, and how it says so; with 0 it only hangs up, and with 1 it says nothing.
        broken: Option<(&'static str, u16)>,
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
            if let Some((_, status)) = self.broken.filter(|(what, _)| format!("{path}?{query}").contains(what)) {
                return (status, Value::Null);
            }
            match (verb, &parts[..]) {
                ("GET", ["", "api", "session", "active"]) => {
                    let ending = std::mem::take(&mut self.ending);
                    let all = self.active.iter().chain(&ending).map(|id| (id.clone(), json!({"type": "running"})));
                    let all = json!({"data": all.collect::<serde_json::Map<_, _>>()});
                    if ending.iter().any(|id| Some(id) != self.wakes.as_ref()) {
                        self.active.extend(self.wakes.take());
                    }
                    (200, all)
                }
                ("GET", ["", "api", "session"]) => {
                    let fits = |s: &&Value| match of("parentID") {
                        Some("null") => !is_some(&s["parentID"]) && !is_some(&s["time"]["archived"]) && !is_some(&s["side"]),
                        id => Some(str_of(s, "parentID")) == id,
                    };
                    (200, json!({"data": self.sessions.iter().filter(fits).collect::<Vec<_>>()}))
                }
                ("GET", ["", "api", "session", id]) => match self.sessions.iter().find(|s| s["id"] == *id) {
                    Some(info) => (200, json!({"data": info})),
                    None => (404, json!({"message": "Session not found"})),
                },
                ("GET", ["", "api", "experimental", "job"]) => {
                    let one = |(of, id, kind): &(&str, &str, &str)| json!({"kind": kind, "id": id, "sessionID": of, "status": "running"});
                    (200, json!({"data": self.jobs.iter().map(one).collect::<Vec<_>>()}))
                }
                ("POST", ["", "api", "experimental", "job", id, "cancel"]) => {
                    self.jobs.retain(|(_, job, _)| job != id);
                    (204, Value::Null)
                }
                ("GET", ["", "api", "experimental", "session", id, "side", "metadata"]) => {
                    let main = &self.sessions.iter().find(|s| s["id"] == *id).unwrap()["aside"];
                    (200, json!({"data": is_some(main).then(|| json!({"mainSessionID": main}))}))
                }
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
                    self.ending.extend(self.active.extract_if(.., |active| active == id));
                    (200, json!({"interrupted": !self.ending.is_empty()}))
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
            drop(facts);
            let answer = match status {
                0 => return, // it is gone before it says anything
                1 => continue,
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

        fn set(&self, tabs: Value) {
            self.folder.write("settings/cli.json", &[json!({"tabs": tabs})]);
        }

        fn may_ask(&self, wish: &Wish, known: &[Value]) -> Option<Vec<Value>> {
            self.facts().asked.clear();
            ask(&service(&self.folder.0).unwrap(), (&self.folder.0, &self.folder.0.join("settings")), wish, known)
        }

        fn ask(&self, wish: Wish, known: &[Value]) -> Vec<Value> {
            self.may_ask(&wish, known).unwrap()
        }

        /// Which sessions it tells, each with the windows that show it.
        fn shown(&self, wish: Wish) -> Vec<(String, Vec<i64>)> {
            let windows = |d: &Value| list(&d["windows"]).filter_map(Value::as_i64).collect();
            let mut all: Vec<_> = self.ask(wish, &[]).iter().map(|d| (str_of(&d["info"], "id").to_owned(), windows(d))).collect();
            all.sort();
            all
        }

        fn ids(&self, wish: Wish) -> Vec<String> {
            self.shown(wish).into_iter().map(|(id, _)| id).collect()
        }

        /// How often it was asked for such a thing in the last look.
        fn count(&self, what: &str) -> usize {
            self.facts().asked.iter().filter(|asked| format!("{asked} ").contains(what)).count()
        }

        fn act(&self, words: &str) -> (Outcome, Vec<String>) {
            self.facts().asked.clear();
            let words: Vec<String> = words.split('|').map(str::to_owned).collect();
            let outcome = carry_out(&service(&self.folder.0).unwrap(), &words);
            let mut asked = std::mem::take(&mut self.facts().asked);
            asked.retain(|asked| asked.starts_with("POST"));
            (outcome, asked)
        }
    }

    /// These are open: their folder, for how many seconds, and whether they have tabs. The first one is process 1.
    fn windows(all: &[(&str, f64, bool)]) -> Wish {
        let one = |(pid, (folder, age, tabs)): (i32, &(&str, f64, bool))| Window {
            pid,
            folder: folder.to_string(),
            since: ago(*age),
            several: *tabs,
            herd: false,
            session: None,
        };
        Wish { windows: (1..).zip(all).map(one).collect(), ..Wish::default() }
    }

    #[test]
    fn which_session_a_window_was_opened_with() {
        let all = ["opencode mini -s ses_a", "opencode run --session ses_a Go on", "/x/opencode mini --session=ses_a"];
        assert!(all.iter().all(|args| session_in(args) == Some("ses_a")));
        assert_eq!([session_in("opencode mini"), session_in("opencode mini -s")], [None, None]);
        assert_eq!(session_in("opencode mini -s ses_a --fork"), None); // it shows a copy, with a name of its own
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
            session("ses_old", "/w/blog", 300_000.0, false),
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
            child("ses_aside", json!({"fork": {"sessionID": "ses_run"}, "side": true, "aside": "ses_run"})),
            child("ses_copy", json!({"fork": {"sessionID": "ses_run"}, "side": true})),
            child("ses_away", json!({"time": {"archived": 5, "updated": 5}})),
        ]);
        home.tabs(json!({}));
        home.facts().active = vec!["ses_below".into(), "ses_aside".into()];
        assert_eq!(home.ids(Wish::default()), ["ses_root", "ses_run"]);
        home.facts().active = vec!["ses_copy".into()]; // a copy to go on with stands for itself
        assert_eq!(home.ids(Wish::default()), ["ses_copy"]);
        home.tabs(json!({"/w/shop": ["ses_away"]}));
        home.facts().active.clear();
        assert_eq!(home.ids(windows(&[("/w/shop", 5.0, true)])), [""; 0]);
        // Without its key it says nothing.
        home.facts().key = "other".into();
        assert_eq!(home.may_ask(&Wish::default(), &[]), None);
        home.folder = Folder::new();
        assert_eq!(service(&home.folder.0), None);
    }

    #[test]
    fn which_window_shows_which_session() {
        let one = |id: &str, folder: &str, idle: f64| session(id, folder, idle, true);
        let home = home(vec![one("ses_a", "/w/shop", 50.0), one("ses_b", "/w/shop", 20.0), one("ses_c", "/w/blog", 5000.0)]);
        home.tabs(json!({"/w/shop": ["ses_a"], "/w/blog": ["ses_c", "ses_a"], "*": ["ses_b"]}));
        let told = |all: &[(&str, &[i64])]| all.iter().map(|(id, windows)| (id.to_string(), windows.to_vec())).collect::<Vec<_>>();
        let two = || windows(&[("/w/shop", 100.0, true), ("/w/blog", 100.0, true)]);
        assert_eq!(home.shown(two()), told(&[("ses_a", &[1, 2]), ("ses_c", &[2])]));
        // The user wants the same ones in all windows, or none; what was there before does not count.
        home.set(json!({"scope": "global"}));
        assert_eq!(home.shown(two()), told(&[("ses_b", &[1, 2])]));
        for none in [json!({"mode": "off"}), json!({"enabled": false})] {
            home.set(none);
            assert_eq!(home.shown(two()), told(&[("ses_b", &[1])])); // the latest there, since the window was opened
        }
        home.set(json!({"mode": "on", "enabled": false}));
        assert_eq!(home.shown(two()).len(), 2);
        // Some terminals show all agents by themselves: there it has tabs only if the user wants them.
        let herd = |session: Option<&str>| {
            let mut wish = windows(&[("/w/shop", 30.0, true)]);
            (wish.windows[0].herd, wish.windows[0].session) = (true, session.map(str::to_owned));
            wish
        };
        assert_eq!(home.shown(herd(None)), told(&[("ses_a", &[1])]));
        fs::write(home.folder.0.join("settings/cli.json"), "{\n  // Mine\n  \"tabs\": {\"scope\": \"global\",},\n}").unwrap();
        assert_eq!(home.shown(two()), told(&[("ses_b", &[1, 2])]));
        home.set(json!({}));
        assert_eq!(home.shown(herd(None)), told(&[("ses_b", &[1])]));
        // It was opened with one, and the user may have gone on to another one.
        assert_eq!(home.shown(herd(Some("ses_c"))), told(&[("ses_b", &[1]), ("ses_c", &[1])]));
        // One was told which, though another is the latest there.
        let mut single = windows(&[("/w/shop", 100.0, false)]);
        single.windows[0].session = Some("ses_a".into());
        home.facts().active = vec!["ses_b".into()];
        assert_eq!(home.shown(single), told(&[("ses_a", &[1]), ("ses_b", &[])]));
    }

    #[test]
    fn what_it_cannot_tell_hides_nothing_else() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, true), session("ses_b", "/w/shop", 60.0, true)]);
        home.tabs(json!({"/w/shop": ["ses_a", "ses_b", "ses_far"]}));
        let wish = || windows(&[("/w/shop", 100.0, true)]);
        let ask = json!([{"id": "per_1", "sessionID": "ses_a"}]);
        home.facts().permissions.insert("ses_a".into(), ask.clone());
        home.facts().messages.insert("ses_a".into(), vec![json!({"id": "m1", "type": "user", "text": "Go"})]);
        let first = home.ask(wish(), &[]);
        assert_eq!((&first[0]["permissions"], &first[0]["active"]), (&ask, &json!(false))); // what it left in the background asks too
        for broken in
            [("ses_a/permission", 500), ("ses_a/message", 500), ("parentID=ses_a", 500), ("ses_a/permission", 0), ("ses_a/form", 1)]
        {
            home.facts().broken = Some(broken);
            home.facts().active = vec!["ses_a".into()];
            let then = home.ask(wish(), &first);
            let since = time(&json!({"time": then[0]}), "unsure");
            assert_eq!((since >= ago(5.0), &then[0]["messages"], &then[1]), (true, &first[0]["messages"], &first[1]), "{broken:?}");
            assert_eq!(home.ask(wish(), &then)[0]["unsure"], then[0]["unsure"]); // since the first time
            home.facts().broken = None;
            home.facts().active.clear();
            assert_eq!(home.ask(wish(), &then), first); // it is asked for all of it once more
        }
        home.facts().broken = Some(("ses_a/form", 1));
        assert_eq!(home.ask(wish(), &[])[0]["unsure"], 0.0); // nothing was ever known about it
        // Its latest messages are too much, with their pictures; the last one is not. That is no reason to know nothing.
        home.facts().broken = Some(("ses_a/message?order=desc&limit=4", 0));
        assert_eq!(home.ask(wish(), &[]), first);
        home.facts().broken = Some(("ses_a/message", 0));
        let then = home.ask(wish(), &[]);
        assert_eq!((&then[0]["unsure"], &then[0]["messages"], &then[0]["first"]["text"]), (&Value::Null, &json!([]), &json!("")));
        // What only comes late is asked for once more, even if nothing happens there.
        home.facts().broken = Some(("type=user", 1));
        let then = home.ask(wish(), &[]);
        assert_eq!((&then[0]["unsure"], &then[0]["first"]["text"]), (&Value::Null, &Value::Null));
        home.facts().broken = None;
        assert_eq!(home.ask(wish(), &then)[0]["first"]["text"], "Go");
        // So is what was said at last, which would tell that it failed.
        home.facts().messages.get_mut("ses_a").unwrap().push(json!({"id": "m2", "type": "idle", "outcome": "failed"}));
        home.facts().sessions[0]["time"]["idle"] = ago(5.0).into();
        home.facts().broken = Some(("ses_a/message", 1));
        let then = home.ask(wish(), &first);
        assert_eq!((&then[0]["unsure"], &then[0]["messages"]), (&Value::Null, &first[0]["messages"]));
        home.facts().broken = None;
        assert_eq!(list(&home.ask(wish(), &then)[0]["messages"]).count(), 2);
        home.facts().messages.get_mut("ses_a").unwrap().pop();
        home.facts().broken = Some(("ses_a/message", 0));
        home.facts().active = vec!["ses_a".into()];
        assert_eq!(home.ask(wish(), &first)[0]["messages"], first[0]["messages"]);
        home.facts().active.clear();
        // That one is not gone for good, and there is nothing to tell without these.
        home.facts().sessions.push(session("ses_far", "/w/shop", 60.0, true));
        home.facts().sessions[2]["side"] = true.into();
        home.facts().broken = Some(("/ses_far", 500));
        assert_eq!(home.ids(wish()), ["ses_a", "ses_b"]);
        for broken in ["/active", "/session?"] {
            home.facts().broken = Some((broken, 500));
            assert_eq!(home.may_ask(&wish(), &[]), None);
        }
    }

    fn list_mut(all: &mut Value) -> impl Iterator<Item = &mut Value> {
        all.as_array_mut().unwrap().iter_mut()
    }

    /// One that another one has started.
    fn child(id: &str, of: &str) -> Value {
        let mut info = session(id, "/w/shop", 60.0, true);
        info["parentID"] = of.into();
        info
    }

    #[test]
    fn who_needs_the_user_comes_first() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, true), child("ses_b", "ses_a"), child("ses_c", "ses_a")]);
        let ask = |id: &str, of: &str| json!([{"id": id, "sessionID": of, "action": "read", "resources": [".env"]}]);
        let asks = |d: &Value| {
            let told = crate::logs::opencode::told(d);
            (told.state, told.requests.into_iter().map(|ask| ask.id).collect::<Vec<_>>().join(" "))
        };
        home.facts().active = ["ses_a", "ses_b", "ses_c"].map(String::from).into();
        home.facts().permissions.insert("ses_b".into(), ask("per_1", "ses_b"));
        // Nothing hides it: neither what was said, nor what another one waits for.
        for broken in [("/message", 500), ("ses_a/form", 500), ("ses_b/form", 500), ("ses_c/permission", 500)] {
            home.facts().broken = Some(broken);
            assert_eq!(asks(&home.ask(Wish::default(), &[])[0]), (State::Permission, "ses_b/per_1".into()), "{broken:?}");
        }
        // That one was answered and another one waits, while for a minute already nobody can tell about a third one.
        let mut known = home.ask(Wish::default(), &[]);
        (known[0]["unsure"], known[0]["children"][1]["deaf"]["permissions"]) = (ago(60.0).into(), ago(60.0).into());
        home.facts().permissions = HashMap::from([("ses_b".into(), ask("per_2", "ses_b"))]);
        home.facts().messages.insert("ses_b".into(), vec![json!({"id": "m1", "type": "assistant"})]);
        let known = home.ask(Wish::default(), &known);
        assert_eq!(asks(&known[0]), (State::Permission, "ses_b/per_2".into()));
        // What it was called with stays known, too.
        home.facts().broken = Some(("ses_b/message", 1));
        let known = home.ask(Wish::default(), &known);
        assert_eq!(list(&known[0]["children"][0]["messages"]).count(), 1);
        // Now nobody can tell what it waits for either. That holds for a moment, and then it may have been answered.
        home.facts().broken = Some(("/permission", 500));
        let mut known = home.ask(Wish::default(), &known);
        assert_eq!(asks(&known[0]), (State::Permission, "ses_b/per_2".into()));
        known[0]["unsure"] = ago(60.0).into();
        list_mut(&mut known[0]["children"]).for_each(|child| child["deaf"]["permissions"] = ago(60.0).into());
        assert_eq!(asks(&home.ask(Wish::default(), &known)[0]), (State::Unknown, String::new()));
    }

    #[test]
    fn a_result_that_was_seen_only_after_a_while() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, false), session("ses_b", "/w/shop", 60.0, true)]);
        home.tabs(json!({"/w/shop": ["ses_a", "ses_b"]}));
        let mut known = vec![];
        let mut seen = || {
            known = home.ask(windows(&[("/w/shop", 100.0, true)]), &known);
            known.iter().map(|d| crate::logs::opencode::told(d).seen).collect::<Vec<_>>()
        };
        // Of the second one nobody knows: its terminal may only not tell whether it is in front.
        assert_eq!(seen(), [Some(false), None]);
        let look = || {
            let mut facts = home.facts();
            let idle = facts.sessions[0]["time"]["idle"].clone();
            facts.sessions[0]["time"]["viewed"] = idle;
        };
        look();
        assert_eq!(seen(), [Some(true), None]);
        // What came just now, a window that believes to be in front will have told in a moment.
        home.facts().sessions[0]["time"] = session("", "", 0.1, false)["time"].clone();
        assert_eq!(seen(), [Some(false), None]);
        look();
        assert_eq!(seen(), [None, None]);
    }

    #[test]
    fn what_subagents_have_started_belongs_to_the_first_one() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, false), child("ses_b", "ses_a"), child("ses_c", "ses_b")]);
        home.tabs(json!({"/w/shop": ["ses_a"]}));
        let ids = |d: &Value| list(&d["children"]).map(|d| str_of(&d["info"], "id").to_owned()).collect::<Vec<_>>();
        let first = home.ask(Wish::default(), &[]);
        assert_eq!((ids(&first[0]), home.count("parentID=ses_")), (vec!["ses_b".to_owned(), "ses_c".to_owned()], 3));
        // While the first one works on, nothing new can have come from the others.
        home.facts().active = vec!["ses_a".into()];
        let second = home.ask(Wish::default(), &first);
        assert_eq!((ids(&second[0]), home.count("parentID=ses_")), (ids(&first[0]), 1));
        home.facts().sessions[1]["time"]["idle"] = ago(5.0).into();
        home.facts().sessions.push(child("ses_d", "ses_b"));
        assert_eq!(ids(&home.ask(Wish::default(), &second)[0]), ["ses_b", "ses_c", "ses_d"]);
    }

    #[test]
    fn what_goes_on_in_the_background() {
        let all = ["ses_a", "ses_c", "ses_quiet"].map(|id| session(id, "/w/shop", 60.0, true));
        let home = home(all.into_iter().chain([child("ses_b", "ses_a"), child("ses_d", "ses_a")]).collect());
        // A command that was left behind asks nobody, and goes on when the session is stopped.
        home.facts().jobs =
            vec![("ses_b", "cm_1", "codemode"), ("ses_a", "sh_1", "shell"), ("ses_quiet", "sh_2", "shell"), ("ses_c", "img_1", "image")];
        // Its own turn may be over while something is still to come: then only this tells that who started it is not done.
        home.facts().sessions.push(session("ses_e", "/w/shop", 60.0, true));
        home.facts().jobs.push(("ses_e", "ses_f", "subagent"));
        let ask = json!([{"id": "per_1", "sessionID": "ses_b"}]);
        home.facts().permissions.insert("ses_b".into(), ask.clone());
        // Both turns are over, no window is open, and still the user has to know who asks.
        let told = home.ask(Wish::default(), &[]);
        let mut ids: Vec<&str> = told.iter().map(|d| str_of(&d["info"], "id")).collect();
        ids.sort();
        assert_eq!(ids, ["ses_a", "ses_c", "ses_e"]);
        home.facts().jobs.retain(|(of, ..)| *of != "ses_e");
        let a = told.iter().find(|d| d["info"]["id"] == "ses_a").unwrap();
        let b = list(&a["children"]).find(|d| d["info"]["id"] == "ses_b").unwrap();
        assert_eq!((&a["job"], &b["job"], &b["permissions"], list(&a["children"]).count()), (&json!(false), &json!(true), &ask, 2));
        assert_eq!(home.count("ses_d/permission"), 0); // that one has nothing to ask
        assert_eq!(a["others"], true); // that is the command of `ses_quiet`, which is not told
        home.facts().jobs.retain(|(of, ..)| *of != "ses_quiet");
        assert_eq!(home.ask(Wish::default(), &[])[0]["others"], false); // the other one is its own
        // They are stopped, too, but no other one's.
        let (outcome, asked) = home.act("stop|ses_a");
        assert_eq!((outcome, asked), (Outcome::Done, vec!["POST /api/experimental/job/cm_1/cancel?quiet=true {}".to_owned()]));
        assert_eq!(home.facts().jobs.len(), 2);
        // A server that knows nothing of these would write down each question about them.
        home.folder.write(
            "service.json",
            &[json!({"url": format!("http://127.0.0.1:{}", service(&home.folder.0).unwrap().port), "pid": 8, "password": "geheim"})],
        );
        home.facts().active = vec!["ses_quiet".into()];
        assert_eq!(home.ask(Wish::default(), &[]).iter().find(|d| d["info"]["id"] == "ses_quiet").unwrap()["others"], true); // of `ses_a`
        home.facts().broken = Some(("/experimental/job", 404));
        assert_eq!((home.ids(Wish::default()), home.count("/job")), (vec!["ses_quiet".to_owned()], 1));
        assert_eq!((home.ids(Wish::default()), home.count("/job")), (vec!["ses_quiet".to_owned()], 0));
    }

    #[test]
    fn many_pictures_are_not_asked_for_all_the_time() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, true)]);
        let says = |id: usize, bytes: usize| json!({"id": format!("m{id}"), "type": "user", "text": format!("t{id}"), "files": ["x".repeat(bytes)]});
        home.facts().active = vec!["ses_a".into()];
        home.facts().messages.insert("ses_a".into(), (0..10).map(|id| says(id, 0)).collect());
        let ids = |d: &Value| list(&d["messages"]).map(|m| str_of(m, "id").to_owned()).collect::<Vec<_>>().join(" ");
        let first = home.ask(Wish::default(), &[]);
        home.facts().messages.get_mut("ses_a").unwrap().push(says(10, HEAVY));
        let second = home.ask(Wish::default(), &first);
        assert_eq!((ids(&second[0]).ends_with("m9 m10"), home.count("limit=4 "), home.count("limit=1 ")), (true, 1, 0));
        // From now on only the last one, and what was known stays.
        home.facts().messages.get_mut("ses_a").unwrap().extend([says(11, 0), says(12, 0)]);
        let third = home.ask(Wish::default(), &second);
        assert_eq!((ids(&third[0]), home.count("limit=4 "), home.count("limit=1 ")), (ids(&second[0]) + " m12", 0, 1));
        // Its turn is over: what it has said at last comes along.
        home.facts().messages.get_mut("ses_a").unwrap().extend([says(13, 0), json!({"id": "m14", "type": "idle"})]);
        let mut fourth = home.ask(Wish::default(), &third);
        assert_eq!(ids(&fourth[0]), ids(&third[0]) + " m13 m14");
        // After a while the latest are light again.
        fourth[0]["heavy"] = ago(400.0).into();
        home.facts().messages.get_mut("ses_a").unwrap().extend((15..19).map(|id| says(id, 0)));
        let fifth = home.ask(Wish::default(), &fourth);
        assert_eq!((&fifth[0]["heavy"], ids(&fifth[0]).ends_with("m9 m10 m11 m12 m13 m14 m15 m16 m17 m18")), (&Value::Null, true));
    }

    #[test]
    fn what_was_undone_and_what_is_planned() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, true)]);
        let says = |id: &str, text: &str| json!({"id": id, "type": "user", "text": text});
        let plan = |id: &str, status: &str, todos: Value| json!({"id": id, "type": "assistant", "content": [{"name": "todowrite", "state": {"status": status, "input": {"todos": todos}}}]});
        let mut all =
            vec![says("m1", "Go"), plan("m2", "completed", json!(["one"])), plan("m3", "error", json!(["two"])), says("m4", "Oh")];
        home.facts().messages.insert("ses_a".into(), all.clone());
        home.facts().active = vec!["ses_a".into()];
        let told = |known: &[Value]| {
            let mut all = home.ask(Wish::default(), known);
            let d = all.remove(0);
            let ids: Vec<String> = list(&d["messages"]).map(|m| str_of(m, "id").to_owned()).collect();
            (ids.join(" "), d["asked"].clone(), json!([d["todos"], d["listed"]]), d)
        };
        let (ids, asked, todos, d) = told(&[]);
        assert_eq!((ids.as_str(), &asked, &todos), ("m1 m2 m3 m4", &json!("Oh"), &json!([["one"], false])));
        home.facts().sessions[0]["revert"] = json!({"messageID": "m3"});
        let (ids, asked, todos, d) = told(&[d]);
        assert_eq!((ids.as_str(), &asked, &todos), ("m1 m2", &json!("Go"), &json!([["one"], true])));
        // The plan itself.
        home.facts().sessions[0]["revert"] = json!({"messageID": "m2"});
        let (ids, asked, todos, d) = told(&[d]);
        assert_eq!((ids.as_str(), &asked, &todos), ("m1", &json!("Go"), &json!([null, false])));
        // The very first thing, too.
        home.facts().sessions[0]["revert"] = json!({"messageID": "m1"});
        let (ids, asked, todos, d) = told(&[d]);
        assert_eq!((ids.as_str(), &asked, &todos, &d["first"]), ("", &Value::Null, &json!([null, false]), &Value::Null));
        // All of it is done.
        all.push(plan("m5", "completed", json!([])));
        home.facts().messages.insert("ses_a".into(), all);
        home.facts().sessions[0]["revert"] = Value::Null;
        let (_, asked, todos, d) = told(&[d]);
        assert_eq!((&asked, &todos, &d["first"]["text"]), (&json!("Oh"), &json!([[], true]), &json!("Go")));
        // Of a turn so long that its beginning is not told any more: then the first task is still there.
        let steps = (6..60).map(|id| json!({"id": format!("m{id}"), "type": "assistant"}));
        home.facts().messages.get_mut("ses_a").unwrap().extend(steps);
        home.facts().sessions[0]["revert"] = json!({"messageID": "m4"});
        for known in [&[][..], &[d]] {
            let (ids, asked, _, d) = told(known);
            assert_eq!((ids.as_str(), &asked, &d["first"]["text"]), ("", &Value::Null, &json!("Go")));
        }
    }

    #[test]
    fn a_plan_from_before_a_gap_may_be_an_old_one() {
        let home = home(vec![session("ses_a", "/w/shop", 60.0, true)]);
        home.facts().active = vec!["ses_a".into()];
        let plan = json!({"id": "m0", "type": "assistant", "content": [{"name": "todowrite", "state": {"status": "completed", "input": {"todos": ["one"]}}}]});
        home.facts().messages.insert("ses_a".into(), vec![plan]);
        let mut known = home.ask(Wish::default(), &[]);
        // In a long turn the plan goes on to count, also where it is no longer among the latest messages. What another agent writes
        // does not make it an old one, what the user writes does, and then the same plan once more does not.
        let (agent, one) = ("Done.\n\n<paseo-message kind=\"agent-message\" message-id=\"m\"/>", json!(["one"]));
        for (until, by, todos, listed) in [
            (30, None, &one, true),
            (60, None, &one, true),
            (80, Some(agent), &one, true),
            (95, Some("What time is it?"), &one, false),
            (125, None, &one, false),
            (300, None, &Value::Null, false),
        ] {
            let from = home.facts().messages["ses_a"].len();
            let steps = (from..until).map(|id| json!({"id": format!("m{id}"), "type": "assistant"}));
            let asks = by.map(|text| json!({"id": format!("u{until}"), "type": "user", "text": text, "time": {"created": until}}));
            home.facts().messages.get_mut("ses_a").unwrap().extend(steps.chain(asks));
            known = home.ask(Wish::default(), &known);
            assert_eq!((&known[0]["todos"], &known[0]["listed"]), (todos, &json!(listed)), "{until}");
            assert_eq!(known[0]["wrote"], if until < 95 { Value::Null } else { json!(95) }, "{until}"); // also once that is long ago
        }
    }

    #[test]
    fn what_was_said_in_between_is_not_known() {
        let says = |ids: std::ops::Range<i32>| ids.map(|id| json!({"id": format!("m{id}")})).collect::<Vec<_>>();
        let gaps = |all: &[Value]| all.iter().filter(|m| m["gap"] == true).map(|m| str_of(m, "id").to_owned()).collect::<Vec<_>>();
        let first = joined(&[], says(1..4));
        let next = joined(&first, says(3..6));
        assert_eq!((next.len(), gaps(&first).len(), gaps(&next).len()), (5, 0, 0));
        // Two more may have come before these, and that is known also later.
        let later = joined(&next, says(8..10));
        assert_eq!((later.len(), gaps(&later)), (7, vec!["m8".to_owned()]));
        assert_eq!(gaps(&joined(&later, says(8..11))), ["m8"]);
        assert_eq!(gaps(&joined(&later, says(9..12))), ["m8"]);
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
        assert_eq!((&first[0]["first"], &first[0]["asked"]), (&json!({"id": "m0", "text": "t0"}), &json!("t0")));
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
        assert_eq!(home.act("deny|ses_a.2/per_1"), told("ses_a.2/permission/per_1/reply", json!({"decision": "reject"})));
        assert_eq!(home.act("allow|ses_a/per_gone").0, Outcome::Failed);
        assert_eq!(home.act("queue|ses_a|--prompt=/x \"çığ\""), told("ses_a/prompt", json!({"text": "/x \"çığ\"", "delivery": "queue"})));
        assert_eq!(home.act("steer|ses_a|--prompt=silence").0, Outcome::Unknown); // it may have heard that
        for odd in [
            "allow|ses_a",
            "allow|ses_a/../x",
            "stop|ses_deleted",
            "stop|..",
            "stop|ses_a/x",
            "stop",
            "delete|ses_a",
            "steer|ses_a?x|--prompt=x",
        ] {
            assert_eq!(home.act(odd), (Outcome::Failed, vec![]), "{odd}");
        }
        // Its subagents go on without it, and what they report starts it again. A copy of it is another one's work.
        let mut copy = session("ses_copy", "/w/shop", 60.0, true);
        copy["fork"] = json!({"sessionID": "ses_a"});
        home.facts().sessions.push(copy);
        home.facts().active = ["ses_a", "ses_b", "ses_c", "ses_copy", "ses_other"].map(str::to_owned).to_vec();
        home.facts().wakes = Some("ses_a".into());
        let (outcome, asked) = home.act("stop|ses_a");
        let mut stopped: Vec<&str> = asked.iter().map(|asked| asked.split('/').nth(3).unwrap()).collect();
        stopped.sort();
        stopped.dedup();
        assert_eq!((outcome, stopped), (Outcome::Done, vec!["ses_a", "ses_b", "ses_c"]));
        let facts = home.facts();
        assert_eq!((&facts.active, &facts.wakes), (&vec!["ses_copy".to_owned(), "ses_other".into()], &None));
    }
}
