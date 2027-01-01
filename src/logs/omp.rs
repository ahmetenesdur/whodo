//! Logs of omp.

use std::sync::LazyLock;

use memchr::memmem::find;
use regex::Regex;
use serde_json::Value;

use super::session::{Command, Session, asked_in, besides, files_of, keep, reply_in, words_of};
use crate::json::{is_some, list, parse, stamp, str_of, text};
use crate::text::{first, joined};

/// The user's words, if this line has the first ones.
pub fn opening(s: &mut Session, line: &[u8]) -> Option<String> {
    if find(line, br#""role":"user""#).is_some() {
        return Some(words_of(&parse(line)?["message"]["content"]));
    }
    if line.len() < 4000 {
        about(s, &parse(line)?);
    }
    None
}

/// A session whose log does not exist yet: omp writes it with the model's first answer. `at`: when the user wrote this.
pub fn begun(words: &str, at: i64) -> Session {
    let mut s = Session::new(super::Kind::Omp);
    s.when = Some(crate::clock::stamp_of(at));
    s.told(super::plain(words));
    s.turn(false);
    s
}

/// What it asks, from a form in HTML or from questions as earlier versions had them.
fn question(args: &Value) -> Option<String> {
    let html = str_of(args, "html");
    if html.is_empty() {
        let asked: Vec<&str> = list(&args["questions"]).map(|q| str_of(q, "question")).chain([str_of(args, "question")]).collect();
        return Some(asked.join(" ").trim().to_owned()).filter(|text| !text.is_empty());
    }
    // The words above the first thing to choose or fill in.
    static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<(?:label|input|select|textarea|booldeck)\b.*").unwrap());
    static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->|<[^>]*>").unwrap());
    let words = |html: &str| {
        let codes = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&nbsp;", " "), ("&amp;", "&")];
        let plain = MARK.replace_all(html, " ").into_owned();
        joined(&codes.iter().fold(plain, |plain, (code, sign)| plain.replace(code, sign)))
    };
    let above = words(&FIELD.replace(html, ""));
    Some(if above.is_empty() { words(html) } else { above }).filter(|text| !text.is_empty())
}

/// A title without the picture omp may put before it, which only special typefaces have.
fn plain(title: &str) -> &str {
    title.trim_start_matches(|c| matches!(c, ' ' | '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..))
}

fn about(s: &mut Session, d: &Value) {
    match str_of(d, "type") {
        "title" | "title_change" => keep(&mut s.title, plain(str_of(d, "title"))),
        "session" => s.cwd = str_of(d, "cwd").into(),
        "model_change" => keep(&mut s.model, str_of(d, "model")),
        "mode_change" => s.planned &= str_of(d, "mode") == "plan",
        "thinking_level_change" => s.thinking = str_of(d, "thinkingLevel").into(),
        _ => {}
    }
}

/// Whether a line is worth a look for a list, without reading it.
pub fn may_have_list(line: &[u8]) -> bool {
    [&br#""toolName":"todo""#[..], br#""user_todo_edit""#].iter().any(|sign| find(line, sign).is_some())
}

/// The tasks of its to-do list, if this record tells that: what its tool has made of it, or the user with /todo.
pub fn list_of(d: &Value) -> Option<impl Iterator<Item = &Value>> {
    let msg = &d["message"];
    let phases = match str_of(d, "customType") {
        "user_todo_edit" => &d["data"]["phases"],
        _ if msg["role"] == "toolResult" && msg["toolName"] == "todo" && !is_some(&msg["isError"]) => &msg["details"]["phases"],
        _ => return None,
    };
    phases.is_array().then(|| list(phases).flat_map(|phase| list(&phase["tasks"])))
}

/// Its log is a tree: the user may go back and begin another branch, where the list is what it was there.
fn follow(s: &mut Session, d: &Value) {
    let id = |key| u32::from_str_radix(str_of(d, key), 16).ok();
    if let Some(tasks) = list_of(d) {
        s.plans(tasks);
        s.since = id("id").into_iter().collect();
    } else if id("parentId").is_some_and(|before| s.since.contains(&before)) {
        s.since.extend(id("id"));
    } else if !s.since.is_empty() && d["type"] == "message" {
        s.plans([]); // nobody knows it until it is told again
        s.since.clear();
    }
}

pub fn add(s: &mut Session, d: &Value) {
    if let Some(at) = stamp(d, "timestamp") {
        s.when = Some(at.into());
    }
    about(s, d);
    follow(s, d);
    let data = &d["data"];
    let call = text(&data["toolCallId"]);
    match str_of(d, "customType") {
        "tool_execution_start" => {
            let args = &data["args"];
            let detail = ["i", "title", "command", "path"].iter().map(|key| &args[*key]).find(|v| is_some(v)).map(text).unwrap_or_default();
            let tool = str_of(data, "toolName");
            let detail = if tool == "ask" { question(args).unwrap_or_default() } else { detail };
            let step = Session::step_of(stamp(d, "timestamp").map(str::to_owned), tool, &detail);
            s.keep_paths(str_of(args, "command"));
            ["path", "cwd"].iter().for_each(|key| s.keep_path(str_of(args, key)));
            s.step(step.clone());
            s.running.insert(call, step);
        }
        "tool_approval_requested" => {
            s.approvals.insert(call);
            s.may_ask = Some(true);
        }
        "tool_approval_resolved" => {
            s.approvals.shift_remove(&call);
            if data["approved"] == false {
                s.naming.shift_remove(&call);
            }
        }
        "async-notify" | "session-stop-continuation" => s.turn(false),
        "session_exit" => s.closed = data["kind"] == "normal",
        "session_activation" => {
            s.closed = false;
            if !s.turn_over && !s.task.is_empty() && s.error.is_empty() {
                s.cut_off(); // it was opened again, and goes on with nothing by itself
            }
        }
        _ => {}
    }
    let msg = &d["message"];
    match str_of(msg, "role") {
        "toolResult" => {
            let call = text(&msg["toolCallId"]);
            let failed = is_some(&msg["isError"]);
            s.attempt(failed);
            if !failed {
                s.changed(&call);
            }
            s.running.shift_remove(&call);
            s.commands.shift_remove(&call);
            s.ran(&call, msg["details"]["async"]["state"] == "running");
            s.approvals.shift_remove(&call);
            s.planned = words_of(&msg["content"]).starts_with("Plan ready for review");
            s.turn(false);
        }
        // What the user has done with /todo is only noted for the next turn.
        "developer" if msg["attribution"] == "user" && !is_some(&msg["synthetic"]) => {}
        // omp itself tells it to go on, for example with what is left on its list.
        "developer" => s.turn(false),
        "user" => {
            s.told(words_of(&msg["content"]));
            s.turn(false);
            s.error.clear();
            s.planned = false;
        }
        "assistant" => {
            s.running.clear();
            s.approvals.clear();
            let calls = || list(&msg["content"]).filter(|c| c["type"] == "toolCall" && c["arguments"].is_object());
            let command = |args: &Value| Command {
                text: text(&args["command"]),
                more: besides(args, &["command", "i", "title", "timeout"]),
                at: s.when.clone(),
                ..Command::default()
            };
            s.commands =
                calls().filter(|c| is_some(&c["arguments"]["command"])).map(|c| (text(&c["id"]), command(&c["arguments"]))).collect();
            calls().for_each(|c| s.begins(&text(&c["id"]), str_of(&c["arguments"], "command")));
            // What it asks is only here, not where the call begins.
            let asks = calls().filter(|c| c["name"] == "ask");
            s.questions = asks.filter_map(|c| Some((text(&c["id"]), question(&c["arguments"])?))).collect();
            s.touching = calls()
                .filter(|c| matches!(str_of(c, "name"), "edit" | "write" | "ast_edit"))
                .map(|c| (text(&c["id"]), files_of(&c["arguments"])))
                .collect();
            let why = str_of(msg, "stopReason");
            s.turn(matches!(why, "stop" | "aborted"));
            s.stopped = why == "aborted";
            if why == "stop" {
                s.asks = asked_in(&msg["content"]);
            }
            s.planned &= why == "aborted"; // it stops itself to show the plan
            s.error.clear();
            let said = text(&msg["errorMessage"]);
            if why == "error" {
                s.error = first(&joined(if said.is_empty() { "?" } else { &said }), 300).into();
            } else if said.starts_with("Previous OMP process exited") {
                s.cut_off(); // it notes that when the session is opened again
            }
            s.context = msg["usage"]["totalTokens"].as_i64().filter(|n| *n != 0).unwrap_or(s.context);
            keep(&mut s.model, str_of(msg, "model"));
            keep(&mut s.provider, str_of(msg, "provider"));
            keep(&mut s.note, reply_in(&msg["content"]));
        }
        _ => {}
    }
}
