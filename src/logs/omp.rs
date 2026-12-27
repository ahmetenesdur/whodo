//! Logs of omp.

use memchr::memmem::find;
use serde_json::Value;

use super::session::{Command, Session, files_of, keep, plan_of, words_of};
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

/// A title without the picture omp may put before it, which only special typefaces have.
fn plain(title: &str) -> &str {
    title.trim_start_matches(|c| matches!(c, ' ' | '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..))
}

fn about(s: &mut Session, d: &Value) {
    match str_of(d, "type") {
        "title" | "title_change" => keep(&mut s.title, plain(str_of(d, "title"))),
        "session" => s.cwd = str_of(d, "cwd").into(),
        "model_change" => keep(&mut s.model, str_of(d, "model")),
        "thinking_level_change" => s.thinking = str_of(d, "thinkingLevel").into(),
        _ => {}
    }
}

pub fn add(s: &mut Session, d: &Value) {
    if let Some(at) = stamp(d, "timestamp") {
        s.when = Some(at.into());
    }
    about(s, d);
    let data = &d["data"];
    let call = text(&data["toolCallId"]);
    match str_of(d, "customType") {
        "tool_execution_start" => {
            let args = &data["args"];
            let detail = ["i", "title", "command", "path"].iter().map(|key| &args[*key]).find(|v| is_some(v)).map(text).unwrap_or_default();
            let step = Session::step_of(stamp(d, "timestamp").map(str::to_owned), str_of(data, "toolName"), &detail);
            s.step(step.clone());
            s.running.insert(call, step);
        }
        "tool_approval_requested" => {
            s.approvals.insert(call);
        }
        "tool_approval_resolved" => {
            s.approvals.shift_remove(&call);
        }
        "async-notify" => s.turn_over = false,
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
                if msg["toolName"] == "todo" {
                    s.plan = plan_of(list(&msg["details"]["phases"]).flat_map(|phase| list(&phase["tasks"])));
                }
            }
            s.running.shift_remove(&call);
            s.commands.shift_remove(&call);
            s.approvals.shift_remove(&call);
            s.turn_over = false;
        }
        "user" => {
            s.told(words_of(&msg["content"]));
            s.turn_over = false;
            s.error.clear();
        }
        "assistant" => {
            s.running.clear();
            s.approvals.clear();
            let calls = || list(&msg["content"]).filter(|c| c["type"] == "toolCall" && c["arguments"].is_object());
            s.commands = calls()
                .filter(|c| is_some(&c["arguments"]["command"]))
                .map(|c| (text(&c["id"]), Command { text: text(&c["arguments"]["command"]), at: s.when.clone() }))
                .collect();
            s.touching = calls()
                .filter(|c| matches!(str_of(c, "name"), "edit" | "write" | "ast_edit"))
                .map(|c| (text(&c["id"]), files_of(&c["arguments"])))
                .collect();
            let why = str_of(msg, "stopReason");
            s.turn_over = matches!(why, "stop" | "aborted");
            s.error.clear();
            if why == "error" {
                let said = text(&msg["errorMessage"]);
                s.error = first(&joined(if said.is_empty() { "?" } else { &said }), 300).into();
            }
            s.context = msg["usage"]["totalTokens"].as_i64().filter(|n| *n != 0).unwrap_or(s.context);
            keep(&mut s.model, str_of(msg, "model"));
            keep(&mut s.note, words_of(&msg["content"]));
        }
        _ => {}
    }
}
