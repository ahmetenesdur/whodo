//! Logs of Claude Code.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use memchr::memmem::find;
use regex::Regex;
use serde_json::Value;

use super::session::{Command, Session, asked_in, files_of, is_from_user, keep, reply_in, words_of};
use crate::clock;
use crate::json::{is_some, list, parse, stamp, str_of, text};
use crate::paths::{entries, settings};
use crate::text::first;

/// Claude Code's tools by omp's names, which `words::action` knows; others keep their own.
pub fn tool(name: &str) -> &str {
    match name {
        "Bash" => "bash",
        "Edit" | "MultiEdit" | "NotebookEdit" => "edit",
        "Write" => "write",
        "Read" => "read",
        "Grep" => "grep",
        "Glob" => "glob",
        "Task" | "Agent" => "task",
        "WebSearch" | "WebFetch" => "web_search",
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => "todo",
        "AskUserQuestion" | "ExitPlanMode" => "ask",
        other => other,
    }
}

/// A tool's result, which is a text or a list of them.
fn words_or_text(content: &Value) -> &str {
    content.as_str().unwrap_or_else(|| list(content).next().map_or("", |c| str_of(c, "text")))
}

/// What Claude Code notes of its own commands, like /login, and of those that the user runs in its shell: no message to the model.
/// A command that prompts it begins with `<command-message>`.
fn is_note(content: &Value) -> bool {
    let words = words_or_text(content).trim_start();
    static NOTE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("^<(?:command-name|(?:local-command|bash)-(?:caveat|input|stdout|stderr))>").unwrap());
    NOTE.is_match(words)
}

/// What it asks the user, or how its plan begins.
fn question(args: &Value) -> Option<String> {
    let asked = list(&args["questions"]).map(|q| str_of(q, "question")).chain([str_of(args, "plan")]);
    let asked: Vec<&str> = asked.filter(|text| !text.is_empty()).collect();
    (!asked.is_empty()).then(|| asked.join(" "))
}

/// Its to-do list, which it keeps beside its logs: a file for each task in a folder with the name of the session, or of the team
/// that the session may have. One that several sessions share has another name, which no log tells.
pub fn tasks(s: &mut Session, log: &Path) {
    let Some((home, id)) = log.ancestors().nth(3).zip(log.file_stem().and_then(|id| id.to_str())) else { return };
    let folders = [id.to_owned(), format!("session-{}", first(id, 8))].map(|name| home.join("tasks").join(name));
    let changed_at = |folder: PathBuf| Some((fs::metadata(&folder).ok()?.modified().ok()?, folder)); // it writes every file anew
    let (changed, folder) = folders.into_iter().find_map(changed_at).unzip();
    if changed == s.listed {
        return;
    }
    // Right after a change there may be another one that is not seen by the time.
    let is_settled = |at: &SystemTime| at.elapsed().map_or(true, |age| age.as_secs() >= 2);
    s.listed = changed.map(|at| if is_settled(&at) { at } else { UNIX_EPOCH });
    let number = |path: &PathBuf| path.file_name()?.to_str()?.strip_suffix(".json")?.parse::<u64>().ok();
    let all = folder.map_or(vec![], entries);
    let mut files: Vec<(u64, PathBuf)> = all.into_iter().filter_map(|path| Some((number(&path)?, path))).collect();
    files.sort_unstable_by_key(|(number, _)| *number);
    files.truncate(1000);
    let tasks: Vec<Value> = files.into_iter().filter_map(|(_, path)| parse(settings(path)?.as_bytes())).collect();
    s.plans(tasks.iter().filter(|task| !is_some(&task["metadata"]["_internal"]))); // those stand for the members of a team
    let wrote = s.wrote.as_deref().map_or(0, clock::moment);
    s.on_list = changed.and_then(|at| at.duration_since(UNIX_EPOCH).ok()).is_some_and(|at| at.as_secs() as i64 >= wrote);
}

pub fn opening(s: &mut Session, line: &[u8]) -> Option<String> {
    find(line, br#""type":"user""#)?;
    let d = parse(line)?;
    keep(&mut s.cwd, str_of(&d, "cwd"));
    let content = &d["message"]["content"];
    (!is_some(&d["isMeta"]) && !is_some(&d["isSidechain"]) && !is_note(content)).then(|| words_of(content))
}

/// Whether Claude Code may stop to ask for a permission in this mode. In some a model decides instead, or nobody does.
pub fn asks(mode: &str) -> Option<bool> {
    match mode {
        "default" | "manual" | "acceptEdits" | "plan" => Some(true),
        "auto" | "bypassPermissions" | "dontAsk" => Some(false),
        _ => None,
    }
}

pub fn add(s: &mut Session, d: &Value) {
    if is_some(&d["isSidechain"]) {
        return;
    }
    if let Some(at) = stamp(d, "timestamp") {
        s.when = Some(at.into());
        s.wrote.get_or_insert_with(|| at.into()); // or before that, if he stands above what is read of the log
    }
    keep(&mut s.cwd, str_of(d, "cwd"));
    keep(&mut s.title, str_of(d, "aiTitle"));
    keep(&mut s.title, str_of(d, "customTitle"));
    if let Some(mode) = d["permissionMode"].as_str() {
        s.may_ask = asks(mode);
    }
    s.usd = d["totalCostUSD"].as_f64().filter(|usd| *usd != 0.0).or(s.usd);
    let msg = &d["message"];
    let parts = |kind: &'static str| list(&msg["content"]).filter(move |c| c["type"] == kind);
    match str_of(d, "type") {
        // Written while it is at work. What has ended in the background stands there too.
        "attachment" if d["attachment"]["commandMode"] == "prompt" => {
            let prompt = &d["attachment"]["prompt"];
            s.told(words_of(prompt), is_from_user(prompt));
        }
        "user" => {
            if is_note(&msg["content"]) {
                return;
            }
            let mut results = false;
            for c in parts("tool_result") {
                results = true;
                let call = text(&c["tool_use_id"]);
                let failed = is_some(&c["is_error"]);
                // The user's own no is no failure, and nothing was done.
                if failed && words_or_text(&c["content"]).starts_with("The user doesn't want to") {
                    s.naming.shift_remove(&call);
                } else {
                    s.attempt(failed);
                }
                if !failed {
                    s.changed(&call);
                    // The list as older versions keep it, and newer ones if they are told to. No other tool has one.
                    let is_list = s.running.get(&call).is_none_or(|(_, tool, _)| tool == "todo");
                    if let Some(todos) = d["toolUseResult"]["newTodos"].as_array().filter(|_| is_list) {
                        s.plans(todos);
                    }
                }
                s.is_over(&call, !failed);
                s.commands.shift_remove(&call);
                s.ran(&call, is_some(&d["toolUseResult"]["backgroundTaskId"]));
            }
            let words = words_of(&msg["content"]);
            if words.starts_with("[Request interrupted") {
                s.running.clear();
                s.turn(true);
                s.broken_off();
            } else if results {
                s.turn(false);
                s.told(String::new(), false);
            } else if !words.is_empty() && !is_some(&d["isMeta"]) {
                // A new turn: what the last one left without a result, as when the computer went off, is over.
                s.running.clear();
                s.commands.clear();
                s.touching.clear();
                s.turn(false);
                s.error.clear();
                // That a command in the background has ended, and what is kept of a long talk, it tells itself.
                let origin = str_of(&d["origin"], "kind");
                let is_note = is_some(&d["isCompactSummary"]) || origin == "task-notification";
                let by_user = !is_note && matches!(origin, "" | "human") && is_from_user(&msg["content"]);
                s.told(if is_note { String::new() } else { words }, by_user);
            }
        }
        "assistant" => {
            for c in parts("tool_use") {
                let (args, tool, call) = (&c["input"], tool(str_of(c, "name")), text(&c["id"]));
                let keys = ["command", "file_path", "notebook_path", "pattern", "query", "url", "description"];
                let detail = keys.iter().map(|key| &args[*key]).find(|v| is_some(v)).map(text).unwrap_or_default();
                let detail = if tool == "ask" { question(args).unwrap_or(detail) } else { detail };
                let step = Session::step_of(s.when.clone(), tool, &detail);
                s.keep_paths(str_of(args, "command"));
                ["file_path", "notebook_path", "path"].iter().for_each(|key| s.keep_path(str_of(args, key)));
                s.step(step.clone());
                s.running.insert(call.clone(), step);
                match tool {
                    // Only one that is known in full: with anything else in it, like a sandbox turned off or no end, the command alone
                    // would not tell what is asked for.
                    "bash" => {
                        s.begins(&call, str_of(args, "command"));
                        const KNOWN: [&str; 3] = ["command", "description", "timeout"];
                        let known = args.as_object().is_some_and(|args| args.keys().all(|key| KNOWN.contains(&key.as_str())));
                        let command = Some(str_of(args, "command")).filter(|command| known && !command.is_empty());
                        let command = command.map(|text| Command {
                            text: text.into(),
                            input: args.to_string(),
                            at: s.when.clone(),
                            ..Command::default()
                        });
                        s.commands.extend(command.map(|command| (call, command)));
                    }
                    "edit" | "write" => {
                        s.touching.insert(call, files_of(args));
                    }
                    _ => {}
                }
            }
            let keys = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"];
            let used = keys.iter().filter_map(|key| msg["usage"][*key].as_i64()).fold(0i64, i64::saturating_add);
            if used != 0 {
                s.context = used;
            }
            // It could not get an answer: a login that failed, a limit that is used up, a network that is gone.
            s.error = if is_some(&d["isApiErrorMessage"]) { words_of(&msg["content"]) } else { String::new() };
            keep(&mut s.model, str_of(msg, "model"));
            keep(&mut s.note, reply_in(&msg["content"]));
            s.turn(matches!(str_of(msg, "stop_reason"), "end_turn" | "stop_sequence"));
            if s.turn_over && s.error.is_empty() {
                s.ends_with(asked_in(&msg["content"]));
            }
        }
        _ => {}
    }
}
