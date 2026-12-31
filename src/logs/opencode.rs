//! Sessions of OpenCode. There is no log to follow: its server tells the latest messages, see `crate::opencode`.

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::session::{Command, Kind, Session, asked_in, files_of, keep, plan_of, reply_in, words_of};
use crate::clock;
use crate::direct::OLD;
use crate::json::{self, is_some, list, str_of};
use crate::lang::tx;
use crate::model::Request;
use crate::opencode::NEWS;
use crate::tf;
use crate::words::State;

/// A session with those that it has started.
pub struct Told {
    pub session: Session,
    pub state: State,
    /// One of its subagents is in this state.
    pub child: bool,
    /// Whether somebody has looked at its result, if that is known.
    pub seen: Option<bool>,
    /// A command runs on its server for a session that is not told.
    pub others: bool,
    /// What it asks the user for. Those with an id can be answered.
    pub requests: Vec<Request>,
    /// The first of these in few words.
    pub asks: String,
    /// The names of its subagents at work, and how many it has had.
    pub subagents: Vec<String>,
    pub all_subagents: usize,
    /// The ids of all of them, with its own.
    pub ids: Vec<String>,
    /// The commands that run for it, and the processes of those in the background.
    pub commands: Vec<String>,
    pub processes: Vec<i32>,
}

/// Its tools by omp's names, which `words::action` knows; others keep their own.
fn tool(name: &str) -> &str {
    match name {
        "shell" => "bash",
        "patch" => "edit",
        "websearch" => "web_search",
        "question" => "ask",
        "subagent" => "task",
        "todowrite" => "todo",
        "execute" => "eval",
        other => other,
    }
}

/// What a call is about.
fn detail(input: &Value) -> String {
    let keys = ["command", "pattern", "path", "query", "url", "description", "code", "id"];
    let asked = || list(&input["questions"]).map(|q| str_of(q, "question")).collect::<Vec<_>>().join(" ");
    let files = || files_of_patch(input).join(", ");
    let known = keys.iter().map(|key| str_of(input, key)).find(|text| !text.is_empty()).map(str::to_owned);
    known.or_else(|| Some(asked()).filter(|text| !text.is_empty())).unwrap_or_else(files)
}

fn files_of_patch(input: &Value) -> Vec<String> {
    files_of(&json!({"input": input["patchText"], "path": input["path"]}))
}

/// Milliseconds as the logs of the others write a time.
fn stamp(ms: &Value) -> Option<String> {
    ms.as_f64().map(|ms| clock::stamp_of((ms / 1000.0) as i64))
}

/// Until it has a name it is called `New session - 2026-12-30T22:02:14.115Z`.
fn name_of(info: &Value) -> &str {
    let title = str_of(info, "title");
    let made = ["New session - ", "Child session - "].iter().find_map(|made| title.strip_prefix(made));
    if made.is_some_and(clock::is_stamp) { "" } else { title }
}

fn add(s: &mut Session, m: &Value) {
    let time = &m["time"];
    let at = |s: &mut Session, ms: &Value| s.when = stamp(ms).max(s.when.take());
    at(s, &time["created"]);
    match str_of(m, "type") {
        "user" => {
            s.running.clear();
            s.commands.clear();
            s.turn(false);
            s.error.clear();
            s.told(words_of(&m["text"]));
        }
        "assistant" => {
            s.error.clear(); // it may have been started again by what a subagent reported
            for part in list(&m["content"]).filter(|part| part["type"] == "tool") {
                call(s, part);
            }
            at(s, &time["completed"]);
            let used = &m["tokens"];
            let used = [&used["input"], &used["output"], &used["reasoning"], &used["cache"]["read"], &used["cache"]["write"]];
            let used = used.iter().filter_map(|count| count.as_i64()).fold(0i64, i64::saturating_add);
            if used != 0 {
                s.context = used;
            }
            keep(&mut s.model, str_of(&m["model"], "id"));
            keep(&mut s.provider, str_of(&m["model"], "providerID"));
            if let Some(level) = m["model"]["variant"].as_str() {
                s.thinking = Some(level).filter(|level| *level != "default").unwrap_or_default().into();
            }
            keep(&mut s.note, reply_in(&m["content"]));
            // Why it tries once more, for as long as it does.
            keep(&mut s.note, str_of(&m["retry"]["error"], "message"));
            s.turn(false);
            s.asks = asked_in(&m["content"]);
        }
        "idle" => {
            let asks = std::mem::take(&mut s.asks);
            s.running.clear();
            s.commands.clear();
            s.error.clear();
            s.turn(true);
            match str_of(m, "outcome") {
                "failed" => s.error = Some(str_of(&m["error"], "message")).filter(|why| !why.is_empty()).unwrap_or("?").into(),
                "succeeded" => s.asks = asks,
                _ => {}
            }
        }
        _ => {}
    }
}

fn call(s: &mut Session, part: &Value) {
    let (id, state, time) = (json::text(&part["id"]), &part["state"], &part["time"]);
    let (name, input) = (tool(str_of(part, "name")), &state["input"]);
    let ran = stamp(if is_some(&time["ran"]) { &time["ran"] } else { &time["created"] });
    s.when = ran.clone().max(s.when.take());
    let step = Session::step_of(ran.clone(), name, &detail(input));
    s.step(step.clone());
    s.keep_paths(str_of(input, "command"));
    s.keep_path(str_of(input, "path"));
    if name == "bash" {
        s.begins(&id, str_of(input, "command"));
    }
    let status = str_of(state, "status");
    if !matches!(status, "completed" | "error") {
        if name == "bash" && !str_of(input, "command").is_empty() {
            let command = Command { text: str_of(input, "command").into(), input: input.to_string(), at: ran };
            s.commands.insert(id.clone(), command);
        }
        s.running.insert(id, step);
        return;
    }
    s.when = stamp(&time["completed"]).max(s.when.take());
    s.ran(&id, is_some(&state["metadata"]["shellID"]));
    // The user's own no is no failure.
    let refused = matches!(str_of(&state["error"], "type"), "aborted" | "permission.rejected");
    if !refused {
        s.attempt(status == "error");
    }
    if status == "completed" && matches!(name, "edit" | "write") {
        files_of_patch(input).iter().for_each(|path| s.edited(path));
    }
}

/// The tools of OpenCode itself with all that they take. It drops whatever else a model writes, so nobody may count on that; only
/// the description that the shell once took changes nothing. Not the one that runs a program: what that does, it knows alone.
const TAKES: [(&str, &[&str]); 8] = [
    ("shell", &["command", "workdir", "timeout", "background", "persistent", "description"]),
    ("write", &["path", "content"]),
    ("edit", &["path", "oldString", "newString", "replaceAll"]),
    ("patch", &["patchText"]),
    ("read", &["path", "offset", "limit"]),
    ("glob", &["path", "pattern", "hidden", "limit"]),
    ("grep", &["path", "pattern", "include", "literal", "caseSensitive", "limit"]),
    ("subagent", &["agent", "description", "prompt", "model", "sessionID"]),
];

/// Whether a call says all that the tool then does; None if nobody knows that.
fn takes(tool: &str, input: &Value) -> Option<bool> {
    let (_, known) = TAKES.iter().find(|(name, _)| *name == tool)?;
    Some(input.as_object().is_some_and(|input| input.keys().all(|key| known.contains(&key.as_str()))))
}

/// Whether a command has this part, from one sign of the shell to the next. A plugin may have changed the command since: to one
/// with other parts, or from `npm publish --dry-run` to `npm publish`.
fn has_part(command: &str, part: &str) -> bool {
    const BEFORE: [char; 10] = ['\r', '\n', ';', '&', '|', '(', ')', '{', '}', '`'];
    const AFTER: [char; 8] = ['\r', '\n', ';', '&', '|', ')', '`', '#'];
    const WORDS: [&str; 11] = ["if", "then", "elif", "else", "fi", "while", "until", "do", "done", "esac", "!"];
    let on_one_line = |text: &str| text.replace("\\\r\n", " ").replace("\\\n", " ");
    let (command, part) = (on_one_line(command), on_one_line(part));
    command.match_indices(&part).any(|(at, _)| {
        let before = command[..at].trim_end_matches([' ', '\t']);
        let after = command[at + part.len()..].trim_start_matches([' ', '\t']);
        let word = before.rsplit(|c: char| c.is_whitespace() || BEFORE.contains(&c)).next().unwrap_or("");
        let begins = before.is_empty() || before.ends_with(BEFORE) || WORDS.contains(&word);
        begins && (after.is_empty() || after.starts_with(AFTER))
    })
}

/// What a tool was called with. What has several lines comes last and stands in from the edge, so that none of them passes for
/// something else.
fn called(input: &Value) -> String {
    let Some(input) = input.as_object() else { return json::text(input) };
    // A tool may take "false" for something else than false.
    let is_like = |text: &str| json::parse(text.as_bytes()).is_some();
    let (mut lines, mut texts) = (vec![], vec![]);
    for (key, value) in input {
        let is_plain = key.chars().all(|c| c.is_ascii_alphanumeric() || "_-.$".contains(c));
        let key = if is_plain { key.clone() } else { json!(key).to_string() };
        match value.as_str() {
            Some(text) if text.contains(['\n', '\r']) => {
                texts.push(format!("{key}:\n  {}", text.strip_suffix('\n').unwrap_or(text).replace('\n', "\n  ")));
            }
            Some(text) if !is_like(text) => lines.push(format!("{key}: {text}")),
            _ => lines.push(format!("{key}: {value}")),
        }
    }
    lines.append(&mut texts);
    lines.join("\n")
}

/// Where a request would reach outside of the folder of its session.
fn beyond(ask: &Value) -> String {
    let place = |path: &str| match path.strip_suffix("/*").unwrap_or(path) {
        "" => "/".to_owned(),
        "*" => tx("anywhere").to_owned(),
        path => path.to_owned(),
    };
    let places: Vec<String> = list(&ask["resources"]).filter_map(Value::as_str).map(place).collect();
    tf!("Outside its folder: %s", &places.join(", "))
}

/// What a request is about, and whether that is surely all of it, with the tool that it is for. `messages`: those of the session
/// that asks, in this `folder`.
fn asked_for(ask: &Value, messages: &Value, folder: &str) -> (String, bool, String) {
    let (action, source) = (str_of(ask, "action"), &ask["source"]);
    let mut calls = list(messages).filter(|m| m["id"] == source["messageID"]).flat_map(|m| list(&m["content"]));
    let call = calls.rfind(|part| part["id"] == source["id"] && is_some(&source["id"])).unwrap_or(&Value::Null);
    let (tool, input, more) = (str_of(call, "name"), &call["state"]["input"], &ask["metadata"]);
    let resources = || list(&ask["resources"]).filter_map(Value::as_str);
    let about = resources().collect::<Vec<_>>().join("\n");
    // It would let a program run by itself later on, and often says only that it reads something.
    if more["unattended"] == true {
        return (format!("{action}\n{}", called(more)), false, action.into());
    }
    let own = takes(tool, input);
    // Another tool may do more with a file than to look at it: send it to another computer, or publish it.
    if action == "read" && own.is_none() && !tool.is_empty() {
        return (format!("{about}\n{tool}\n{}", called(input)), false, action.into());
    }
    let is_told = own == Some(true);
    // A command with whatever else it was called with.
    let command = || {
        let more =
            input.as_object().into_iter().flatten().filter(|(key, _)| !["command", "description", "timeout"].contains(&key.as_str()));
        let text = |value: &Value| Some(json::text(value)).filter(|text| !text.contains('\n')).unwrap_or_else(|| value.to_string());
        let more: Vec<String> = more.map(|(key, value)| format!("{key}: {}", text(value))).collect();
        let more = if more.is_empty() { String::new() } else { format!("\n({})", more.join(", ")) };
        (tool == "shell" && is_some(&input["command"])).then(|| str_of(input, "command").to_owned() + &more)
    };
    let (text, known) = match action {
        "shell" => match command() {
            // The request names the parts of what is run.
            Some(text) => match resources().all(|part| has_part(str_of(input, "command"), part)) {
                true => (text, is_told),
                false => (format!("{about}\n{text}"), false),
            },
            None => (about, false),
        },
        // It asks for the place alone. With what it goes there is asked for by itself, or the user has allowed that for good.
        "external_directory" => match command().or_else(|| is_told.then(|| called(input))) {
            Some(text) => (format!("{}\n{text}", beyond(ask)), is_told),
            None => (beyond(ask), false),
        },
        "edit" => changes(list(&more["files"]), &resources().collect::<Vec<_>>(), folder).unwrap_or((about, false)),
        // These say it themselves.
        "read" => {
            let known = own.is_some() && !about.is_empty() && !about.contains('*');
            (about, known)
        }
        "websearch" | "skill" => {
            let known = !about.is_empty() && about != "*";
            (about, known)
        }
        _ => {
            // What a server of tools gets is with its request; with one of OpenCode's own this may be only the beginning.
            let sent = Some(&more["input"]).filter(|sent| sent.is_object() && !action.starts_with("opencode_"));
            let whole = if is_told { Some(input) } else { sent };
            let with = called(whole.unwrap_or(more));
            // It often names only what the call says as well.
            let says_more = |about: &&str| *about != "*" && !with.contains(about);
            let with = Some(with.as_str()).filter(|with| !with.is_empty());
            let lines: Vec<&str> = [action].into_iter().chain(resources().filter(says_more)).chain(with).collect();
            (lines.join("\n"), whole.is_some())
        }
    };
    // Whoever set the rule may have written something to it.
    let why = str_of(ask, "message");
    let tool = if action == "external_directory" { tool } else { action };
    (if why.is_empty() { text } else { format!("{why}\n{text}") }, known, tool.into())
}

/// Where a path leads, without a look at the disk.
fn full(folder: &str, path: &str) -> PathBuf {
    let mut full = PathBuf::new();
    for part in Path::new(folder).join(path).components() {
        match part {
            Component::ParentDir => drop(full.pop()),
            part => full.push(part),
        }
    }
    full
}

/// The name of a file that is changed, with what becomes of it; empty if nobody tells. `moved`: it comes from another place.
struct Title {
    text: String,
    moved: bool,
}

fn title(file: &Value, folder: &str) -> Title {
    let name = str_of(file, "file");
    // The patch names the file as it was called before, and often with its whole path.
    let from = str_of(file, "patch").lines().find_map(|line| line.strip_prefix("--- ")).unwrap_or("");
    let moved = !from.is_empty() && full(folder, from) != full(folder, name);
    let text = match str_of(file, "status") {
        _ if from.is_empty() => String::new(),
        _ if moved => format!("{} → {name}", from.strip_prefix(folder).and_then(|from| from.strip_prefix('/')).unwrap_or(from)),
        "added" => format!("{name} ({})", tx("new")),
        "deleted" => format!("{name} ({})", tx("deleted")),
        _ => name.to_owned(),
    };
    Title { text, moved }
}

/// The changes to files, each with its name and what becomes of it, and whether that is all; nothing if they are not told.
fn changes<'a>(files: impl Iterator<Item = &'a Value>, targets: &[&str], folder: &str) -> Option<(String, bool)> {
    let (mut all, mut named, mut known) = (vec![], vec![], true);
    for file in files {
        let (title, patch) = (title(file, folder), str_of(file, "patch"));
        if title.text.is_empty() {
            return None;
        }
        // Nobody tells what one that is moved takes the place of.
        known &= !title.moved;
        named.push(full(folder, str_of(file, "file")));
        // The lines before the first change name the file once more.
        let body = patch.find("\n@@").map_or("", |at| &patch[at..]);
        all.push(title.text + body.trim_end_matches('\n'));
    }
    if known && !targets.iter().all(|target| named.contains(&full(folder, target))) {
        all.insert(0, targets.join("\n"));
        known = false;
    }
    (!named.is_empty()).then(|| (all.join("\n\n"), known))
}

/// A request in few words: where it goes and with what, and of an edit only what becomes of each file.
fn brief(d: &Value, ask: &Request) -> String {
    let mut all = std::iter::once(d).chain(list(&d["children"])).flat_map(|d| list(&d["permissions"]));
    let same = |p: &&Value| ask.id.rsplit('/').next() == p["id"].as_str();
    let change = |file: &Value| {
        let (name, title) = (str_of(file, "file"), title(file, str_of(&d["info"]["location"], "directory")).text);
        let is_plain = title.is_empty() || title == name;
        if is_plain { format!("{name} (+{} −{})", json::text(&file["additions"]), json::text(&file["deletions"])) } else { title }
    };
    match all.find(same).map(|p| (str_of(p, "action"), p)) {
        Some(("external_directory", p)) => {
            let place = beyond(p);
            let command = ask.text.split_once(&place).map_or("", |(_, command)| command.trim());
            let what = if ask.tool == "shell" { command } else { &ask.tool };
            if what.is_empty() { place } else { format!("{place} · {what}") }
        }
        Some(("edit", p)) if is_some(&p["metadata"]["files"]) => list(&p["metadata"]["files"]).map(change).collect::<Vec<_>>().join(", "),
        _ => ask.text.clone(),
    }
}

/// What a session waits for: first what can be answered with yes or no, then its questions.
fn requests_of(d: &Value) -> Vec<Request> {
    // Nobody reads more than that, and it may have to go through a connection.
    const MOST: usize = 1 << 20;
    let ask = |id: String, (text, complete, tool): (String, bool, String)| {
        let is_short = text.len() <= MOST;
        let text = if is_short { text } else { text.chars().take(MOST / 4).collect() };
        Request { id, tool, text, complete: complete && is_short, checking: false, input: String::new() }
    };
    let permissions = list(&d["permissions"]).map(|p| {
        let id = format!("{}/{}", str_of(p, "sessionID"), str_of(p, "id"));
        ask(id, asked_for(p, &d["messages"], str_of(&d["info"]["location"], "directory")))
    });
    let forms = list(&d["forms"]).map(|form| {
        let field = |field: &Value| Some(str_of(field, "description")).filter(|text| !text.is_empty()).map(str::to_owned);
        let asked: Vec<String> = list(&form["fields"]).filter_map(field).collect();
        let asked = if asked.is_empty() { str_of(form, "title").to_owned() } else { asked.join(" ") };
        ask(String::new(), (asked, false, "ask".into()))
    });
    permissions.chain(forms).collect()
}

/// What `crate::opencode::ask` has told about one session.
pub fn told(d: &Value) -> Told {
    let info = &d["info"];
    let mut s = Session::new(Kind::OpenCode);
    s.cwd = str_of(&info["location"], "directory").into();
    s.title = name_of(info).into();
    s.task = words_of(&d["first"]["text"]);
    s.asked = words_of(&d["asked"]);
    list(&d["messages"]).for_each(|m| add(&mut s, m));
    keep(&mut s.model, str_of(&info["model"], "id"));
    keep(&mut s.provider, str_of(&info["model"], "providerID"));
    s.plan = plan_of(list(&d["todos"]));
    // A rule of its own; those of the settings are not told.
    s.may_ask = list(&info["permissions"]).any(|rule| rule["effect"] == "ask").then_some(true);

    let children = || list(&d["children"]);
    let goes_on = |d: &&Value| d["active"] == true || d["job"] == true;
    // A plan costs nothing for each answer; then it says how many it has given.
    let cost = |d: &Value| d["info"]["cost"].as_f64().unwrap_or(0.0);
    let usd: f64 = std::iter::once(d).chain(children()).map(cost).fold(0.0, |all, usd| all + usd);
    s.usd = Some(usd).filter(|usd| *usd > 0.0);
    // Its names of those that sell one.
    s.provider = match (s.provider.as_str(), s.usd) {
        ("openai", None) => "openai-codex".into(),
        ("anthropic" | "claude-agent", None) => "anthropic".into(),
        ("openai" | "anthropic" | "claude-agent", _) => String::new(), // paid for each answer
        (other, _) => other.into(),
    };

    let own = requests_of(d);
    let theirs: Vec<Request> = children().flat_map(requests_of).collect();
    let child = own.is_empty() && !theirs.is_empty();
    let mut requests: Vec<Request> = own.into_iter().chain(theirs).collect();
    requests.sort_by_key(|ask| ask.id.is_empty());
    let working: Vec<&Value> = children().filter(goes_on).collect();
    let time = |key: &str| info["time"][key].as_f64().unwrap_or(0.0);
    let seen = match time("idle") {
        idle if idle > time("viewed") => Some(false),
        idle => (d["lay"] == idle).then_some(true),
    };
    // Its tab may stay open for weeks: an hour after it has failed, or a day if nobody knows whether that was seen, it calls nobody
    // any more.
    let enough = seen.map_or(NEWS, |seen| if seen { 3_600_000.0 } else { f64::INFINITY });
    if clock::now() * 1000.0 - time("idle") > enough {
        keep(&mut s.note, std::mem::take(&mut s.error));
    }
    let state = match requests.first().map(|ask| !ask.id.is_empty()) {
        Some(true) => State::Permission,
        Some(false) => State::Question,
        None if d["unsure"].as_f64().is_some_and(|since| clock::now() - since / 1000.0 > OLD) => State::Unknown,
        None if d["active"] == true => State::Working,
        None if goes_on(&d) || !working.is_empty() => State::Between,
        None if !s.error.is_empty() => State::Failed,
        None => State::Idle,
    };
    let mut commands: Vec<String> = s.commands.values().map(|command| command.text.clone()).collect();
    let all_calls = std::iter::once(d).chain(children()).flat_map(|d| list(&d["messages"])).flat_map(|m| list(&m["content"]));
    let processes = all_calls.filter_map(|part| i32::try_from(part["state"]["metadata"]["pid"].as_i64()?).ok()).collect();
    for m in working.iter().flat_map(|d| list(&d["messages"])) {
        let runs = list(&m["content"]).filter(|part| part["name"] == "shell" && part["state"]["status"] == "running");
        commands.extend(runs.map(|part| str_of(&part["state"]["input"], "command").to_owned()));
    }
    let name = |d: &&Value| {
        let title = name_of(&d["info"]);
        if title.is_empty() { str_of(&d["info"], "agent") } else { title }.to_owned()
    };
    let ids = std::iter::once(d).chain(children()).map(|d| str_of(&d["info"], "id").to_owned()).collect();
    Told {
        session: s,
        state,
        child,
        seen,
        others: d["others"] == true,
        asks: requests.first().map(|ask| brief(d, ask)).unwrap_or_default(),
        requests,
        subagents: working.iter().map(name).collect(),
        all_subagents: children().count(),
        ids,
        commands,
        processes,
    }
}
