//! Sessions of OpenCode. There is no log to follow: its server tells the latest messages, see `crate::opencode`.

use serde_json::{Value, json};

use super::session::{Command, Kind, Session, asked_in, files_of, keep, plan_of, reply_in, words_of};
use crate::clock;
use crate::json::{self, is_some, list, str_of};
use crate::model::Request;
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

/// What a request is about, and whether that is surely all of it. `messages`: those of the session that asks.
fn asked_for(ask: &Value, messages: &Value) -> (String, bool) {
    let source = &ask["source"];
    let mut calls = list(messages).filter(|m| m["id"] == source["messageID"]).flat_map(|m| list(&m["content"]));
    let call = calls.rfind(|part| part["id"] == source["id"] && is_some(&source["id"])).unwrap_or(&Value::Null);
    let (tool, input, more) = (str_of(call, "name"), &call["state"]["input"], &ask["metadata"]);
    // What a program asks for that the agent has written, that program knows and nobody else.
    let is_told = !matches!(tool, "" | "execute");
    let about = list(&ask["resources"]).filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
    // A command with whatever else it was called with. Its parts, which the request names, are not all of it.
    let command = || {
        let more =
            input.as_object().into_iter().flatten().filter(|(key, _)| !["command", "description", "timeout"].contains(&key.as_str()));
        let more: Vec<String> = more.map(|(key, value)| format!("{key}: {}", json::text(value))).collect();
        let more = if more.is_empty() { String::new() } else { format!("\n({})", more.join(", ")) };
        let known = tool == "shell" && is_some(&input["command"]);
        known.then(|| (str_of(input, "command").to_owned() + &more, true))
    };
    let (text, known) = match str_of(ask, "action") {
        "shell" => command().unwrap_or((about, false)),
        // It would reach beyond its folder: where, and with what.
        "external_directory" => {
            let (what, known) = command().unwrap_or_else(|| (detail(input), is_told));
            (format!("{about}\n{what}"), known && !what.is_empty())
        }
        "edit" => {
            let files = || list(&more["files"]).map(|file| (str_of(file, "file"), str_of(file, "patch")));
            let known = files().count() >= list(&ask["resources"]).count().max(1) && files().all(|(_, patch)| !patch.is_empty());
            // The lines before the first change name the file once more.
            let body = |patch: &str| patch.find("@@").map_or(patch, |at| &patch[at..]).trim_end().to_owned();
            let all: Vec<String> = files().map(|(file, patch)| format!("{file}\n{}", body(patch))).collect();
            if known { (all.join("\n\n"), true) } else { (about, false) }
        }
        "read" | "glob" | "grep" | "websearch" | "skill" => {
            let known = !about.is_empty() && about != "*";
            (about, known)
        }
        // Any other is known by what comes with it, or by what the tool was called with.
        _ => {
            let with = [&more["input"], more, input].into_iter().find(|with| !with.is_null()).unwrap_or(input);
            let known = !with.is_null() && (is_told || !more.is_null());
            let with = if known { serde_json::to_string_pretty(with).unwrap_or_default() } else { String::new() };
            (format!("{}\n{with}", if about == "*" { "" } else { &about }).trim().to_owned(), known)
        }
    };
    // Whoever set the rule may have written something to it.
    let why = str_of(ask, "message");
    (if why.is_empty() { text } else { format!("{why}\n{text}") }, known)
}

/// A request in few words: of an edit only what it changes, and how much.
fn brief(d: &Value, ask: &Request) -> String {
    let mut all = std::iter::once(d).chain(list(&d["children"])).flat_map(|d| list(&d["permissions"]));
    let same = |p: &&Value| p["action"] == "edit" && ask.id.rsplit('/').next() == p["id"].as_str();
    let Some(edit) = all.find(same).filter(|_| ask.complete) else { return ask.text.clone() };
    let files = list(&edit["metadata"]["files"]);
    let files = files.map(|f| format!("{} (+{} −{})", str_of(f, "file"), json::text(&f["additions"]), json::text(&f["deletions"])));
    files.collect::<Vec<_>>().join(", ")
}

/// What a session waits for: first what can be answered with yes or no, then its questions.
fn requests_of(d: &Value) -> Vec<Request> {
    let ask = |id: String, tool: &str, (text, complete): (String, bool)| Request {
        id,
        tool: tool.into(),
        text,
        complete,
        checking: false,
        input: String::new(),
    };
    let permissions = list(&d["permissions"]).map(|p| {
        let id = format!("{}/{}", str_of(p, "sessionID"), str_of(p, "id"));
        ask(id, str_of(p, "action"), asked_for(p, &d["messages"]))
    });
    let forms = list(&d["forms"]).map(|form| {
        let field = |field: &Value| Some(str_of(field, "description")).filter(|text| !text.is_empty()).map(str::to_owned);
        let asked: Vec<String> = list(&form["fields"]).filter_map(field).collect();
        let asked = if asked.is_empty() { str_of(form, "title").to_owned() } else { asked.join(" ") };
        ask(String::new(), "ask", (asked, false))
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

    let children = || list(&d["children"]);
    let works = |d: &&Value| d["active"] == true;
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
    let working: Vec<&Value> = children().filter(works).collect();
    let time = |key: &str| info["time"][key].as_f64().unwrap_or(0.0);
    let new = time("idle") > time("viewed");
    // Its tab may stay open for weeks: once somebody has looked at it, an hour later it calls nobody any more.
    if !new && clock::now() * 1000.0 - time("idle") > 3_600_000.0 {
        keep(&mut s.note, std::mem::take(&mut s.error));
    }
    let state = match requests.first().map(|ask| !ask.id.is_empty()) {
        Some(true) => State::Permission,
        Some(false) => State::Question,
        None if works(&d) => State::Working,
        None if !working.is_empty() => State::Between,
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
