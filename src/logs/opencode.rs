//! Sessions of OpenCode. There is no log to follow: its server tells the latest messages, see `crate::opencode`.

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::session::{Command, Kind, Session, asked_in, files_of, keep, plan_of, reply_in, words_of};
use crate::clock;
use crate::direct::OLD;
use crate::json::{self, is_some, list, str_of};
use crate::lang::tx;
use crate::model::Request;
use crate::tf;
use crate::words::State;

/// A session with those that it has started.
pub struct Told {
    pub session: Session,
    pub state: State,
    /// One of its subagents is in this state.
    pub child: bool,
    /// Nobody has looked at its result yet.
    pub new: bool,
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
            s.error.clear(); // it may have been started again by what a subagent reported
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

/// What a tool was called with. What has several lines comes last and stands in from the edge, so that none of them passes for
/// something else.
fn called(input: &Value) -> String {
    let Some(input) = input.as_object() else { return json::text(input) };
    let (mut lines, mut texts) = (vec![], vec![]);
    for (key, value) in input {
        let is_plain = key.chars().all(|c| c.is_ascii_alphanumeric() || "_-.$".contains(c));
        let (key, value) = (if is_plain { key.clone() } else { json!(key).to_string() }, json::text(value));
        match value.contains(['\n', '\r']) {
            true => texts.push(format!("{key}:\n  {}", value.trim_end().replace('\n', "\n  "))),
            false => lines.push(format!("{key}: {value}")),
        }
    }
    lines.append(&mut texts);
    lines.join("\n")
}

/// Where a request would reach beyond the folder of its session.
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
    let source = &ask["source"];
    let mut calls = list(messages).filter(|m| m["id"] == source["messageID"]).flat_map(|m| list(&m["content"]));
    let call = calls.rfind(|part| part["id"] == source["id"] && is_some(&source["id"])).unwrap_or(&Value::Null);
    let (tool, input, more) = (str_of(call, "name"), &call["state"]["input"], &ask["metadata"]);
    // What a program asks for that the agent has written, that program knows and nobody else.
    let is_told = !matches!(tool, "" | "execute");
    let resources = || list(&ask["resources"]).filter_map(Value::as_str);
    let about = resources().collect::<Vec<_>>().join("\n");
    // A command with whatever else it was called with.
    let command = || {
        let more =
            input.as_object().into_iter().flatten().filter(|(key, _)| !["command", "description", "timeout"].contains(&key.as_str()));
        let more: Vec<String> = more.map(|(key, value)| format!("{key}: {}", json::text(value))).collect();
        let more = if more.is_empty() { String::new() } else { format!("\n({})", more.join(", ")) };
        (tool == "shell" && is_some(&input["command"])).then(|| str_of(input, "command").to_owned() + &more)
    };
    let (text, known) = match str_of(ask, "action") {
        "shell" => match command() {
            // The request names the parts of what is run. If one is not in the call, a plugin has changed the command since.
            Some(text) => match resources().all(|part| str_of(input, "command").contains(part)) {
                true => (text, true),
                false => (format!("{about}\n{text}"), false),
            },
            None => (about, false),
        },
        // Where, and with what: an edit may follow without another question.
        "external_directory" => match command().or_else(|| is_told.then(|| called(input))) {
            Some(text) => (format!("{}\n{text}", beyond(ask)), true),
            None => (beyond(ask), false),
        },
        "edit" => changes(list(&more["files"]), &resources().collect::<Vec<_>>(), folder).unwrap_or((about, false)),
        // These say it themselves.
        "read" | "websearch" | "skill" => {
            let known = !about.is_empty() && about != "*";
            (about, known)
        }
        action => {
            // What OpenCode adds to a request for its own programs may be only the beginning.
            let told = &more["input"];
            let whole = if is_told { Some(input) } else { (!action.starts_with("opencode_")).then_some(told) };
            let whole = whole.filter(|with| !with.is_null());
            let with = called(whole.unwrap_or(more));
            // It often names only what the call says as well.
            let says_more = |about: &&str| *about != "*" && !with.contains(about);
            let lines: Vec<&str> = resources().filter(says_more).chain(Some(with.as_str()).filter(|with| !with.is_empty())).collect();
            (lines.join("\n"), whole.is_some())
        }
    };
    // Whoever set the rule may have written something to it.
    let why = str_of(ask, "message");
    let tool = if str_of(ask, "action") == "external_directory" { tool } else { str_of(ask, "action") };
    (if why.is_empty() { text } else { format!("{why}\n{text}") }, known, tool.into())
}

/// The changes to files, each with its name and what becomes of it, and whether that is all; nothing if they are not told.
fn changes<'a>(files: impl Iterator<Item = &'a Value>, targets: &[&str], folder: &str) -> Option<(String, bool)> {
    // Where a path leads, without a look at the disk.
    let full = |path: &str| {
        let mut full = PathBuf::new();
        for part in Path::new(folder).join(path).components() {
            match part {
                Component::ParentDir => drop(full.pop()),
                part => full.push(part),
            }
        }
        full
    };
    let (mut all, mut named, mut known) = (vec![], vec![], true);
    for file in files {
        let (name, patch, status) = (str_of(file, "file"), str_of(file, "patch"), str_of(file, "status"));
        // That names the file as it was called before, and often with its whole path.
        let from = patch.lines().find_map(|line| line.strip_prefix("--- "))?;
        let is_moved = full(from) != full(name);
        let from = from.strip_prefix(folder).and_then(|from| from.strip_prefix('/')).unwrap_or(from);
        // Nobody tells what it is written over there.
        known &= !is_moved;
        named.push(full(name));
        let title = match status {
            _ if is_moved => format!("{from} → {name}"),
            "added" => format!("{name} ({})", tx("new")),
            "deleted" => format!("{name} ({})", tx("deleted")),
            _ => name.to_owned(),
        };
        // The lines before the first change name the file once more.
        let body = patch.find("\n@@").map_or("", |at| &patch[at..]);
        all.push(title + body.trim_end());
    }
    if known && !targets.iter().all(|target| named.contains(&full(target))) {
        all.insert(0, targets.join("\n"));
        known = false;
    }
    (!named.is_empty()).then(|| (all.join("\n\n"), known))
}

/// A request in few words: of an edit only what it changes, and how much.
fn brief(d: &Value, ask: &Request) -> String {
    let mut all = std::iter::once(d).chain(list(&d["children"])).flat_map(|d| list(&d["permissions"]));
    let same = |p: &&Value| ask.id.rsplit('/').next() == p["id"].as_str();
    let change = |f: &Value| format!("{} (+{} −{})", str_of(f, "file"), json::text(&f["additions"]), json::text(&f["deletions"]));
    match all.find(same).map(|p| (str_of(p, "action"), p)) {
        Some(("external_directory", p)) => beyond(p),
        Some(("edit", p)) if is_some(&p["metadata"]["files"]) => list(&p["metadata"]["files"]).map(change).collect::<Vec<_>>().join(", "),
        _ => ask.text.clone(),
    }
}

/// What a session waits for: first what can be answered with yes or no, then its questions.
fn requests_of(d: &Value) -> Vec<Request> {
    let ask = |id: String, (text, complete, tool): (String, bool, String)| Request {
        id,
        tool,
        text,
        complete,
        checking: false,
        input: String::new(),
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
    s.task = words_of(&d["first"]);
    s.asked = words_of(&d["asked"]);
    list(&d["messages"]).for_each(|m| add(&mut s, m));
    keep(&mut s.model, str_of(&info["model"], "id"));
    keep(&mut s.provider, str_of(&info["model"], "providerID"));
    s.plan = plan_of(list(&d["todos"]));
    // A rule of its own; those of the settings are not told.
    s.may_ask = list(&info["permissions"]).any(|rule| rule["effect"] == "ask").then_some(true);

    let children = || list(&d["children"]);
    let goes_on = |d: &&Value| d["active"] == true || d["script"] == true;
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
    let new = time("idle") > time("viewed");
    // Its tab may stay open for weeks: once somebody has looked at it, an hour later it calls nobody any more.
    if !new && clock::now() * 1000.0 - time("idle") > 3_600_000.0 {
        keep(&mut s.note, std::mem::take(&mut s.error));
    }
    let state = match requests.first().map(|ask| !ask.id.is_empty()) {
        _ if d["unsure"].as_f64().is_some_and(|since| clock::now() - since / 1000.0 > OLD) => State::Unknown,
        Some(true) => State::Permission,
        Some(false) => State::Question,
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
        new,
        asks: requests.first().map(|ask| brief(d, ask)).unwrap_or_default(),
        requests,
        subagents: working.iter().map(name).collect(),
        all_subagents: children().count(),
        ids,
        commands,
        processes,
    }
}
