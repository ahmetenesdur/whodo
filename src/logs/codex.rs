//! Logs of Codex. Newer ones list what was done as items, older ones only the calls themselves.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use super::TAIL;
use super::session::{Command, Session, edited_in, is_from_user, keep, last_question, outline, plain};
use crate::docker::named;
use crate::json::{is_some, list, parse, stamp, str_of, text};
use crate::model::{Account, Provider, Window};
use crate::run::quoted;

pub fn opening(s: &mut Session, line: &[u8]) -> Option<String> {
    let d = parse(line).filter(|_| (line.len() as u64) < TAIL)?;
    let p = &d["payload"];
    if d["type"] == "session_meta" {
        s.cwd = str_of(p, "cwd").into();
        s.child = p["source"].is_object() || is_some(&p["parent_thread_id"]);
        s.parent = str_of(p, "parent_thread_id").into();
    }
    let item = if p["type"] == "item_completed" { &p["item"] } else { p };
    (item["type"] == "UserMessage" || item["role"] == "user").then(|| words(item))
}

fn words(item: &Value) -> String {
    static INSERTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:<(?:[a-z]+_\w+|skill|image|permissions)\b|# AGENTS\.md)").unwrap());
    let texts = list(&item["content"]).map(|c| str_of(c, "text"));
    let Some((raw, said)) = texts.map(|raw| (raw, plain(raw))).rfind(|(_, said)| !said.is_empty()) else {
        // Only pictures.
        let pictures = list(&item["content"]).any(|c| item["type"] == "UserMessage" || c["type"] == "input_image");
        return if pictures { "[image]".into() } else { String::new() };
    };
    // What Codex tells itself in the user's name.
    if INSERTED.is_match(raw.trim_start()) { String::new() } else { said }
}

fn reply(item: &Value) -> String {
    list(&item["content"]).map(|c| outline(str_of(c, "text"))).rfind(|said| !said.is_empty()).unwrap_or_default()
}

pub fn add(s: &mut Session, d: &Value) {
    if let Some(at) = stamp(d, "timestamp") {
        s.when = Some(at.into());
    }
    let p = &d["payload"];
    if d["type"] == "turn_context" {
        keep(&mut s.model, str_of(p, "model"));
        s.asks_user = str_of(p, "approvals_reviewer") == "user";
        s.never_asks = str_of(p, "approval_policy") == "never";
        s.may_ask = match str_of(p, "approvals_reviewer") {
            _ if s.never_asks => Some(false),
            "" | "user" => Some(true), // before there was a reviewer, it was the user
            "auto_review" | "guardian_subagent" => Some(false),
            _ => None,
        };
        return;
    }
    match str_of(p, "type") {
        "task_started" => {
            s.running.clear();
            s.touching.clear();
            s.escalated.clear();
            s.gated.clear();
            s.error.clear();
            s.plans([]); // it makes one for each turn, if at all
            s.asks_user = false; // until this turn says who is asked
            s.turn(false);
        }
        "task_complete" | "turn_aborted" => {
            s.running.clear();
            s.escalated.clear();
            s.gated.clear();
            s.turn(true);
            if str_of(p, "type") == "turn_aborted" && p["reason"] != "budget_limited" {
                s.broken_off();
            }
            s.error = plain(str_of(&p["error"], "message"));
            keep(&mut s.note, outline(str_of(p, "last_agent_message")));
            if s.error.is_empty() {
                s.ends_with(last_question(str_of(p, "last_agent_message")));
            }
        }
        "token_count" => {
            let used = p["info"]["last_token_usage"]["total_tokens"].as_i64();
            s.context = used.filter(|n| *n != 0).unwrap_or(s.context);
            limits(s, &p["rate_limits"]);
        }
        "item_completed" => item(s, &p["item"]),
        "function_call" | "custom_tool_call" | "local_shell_call" => call(s, p),
        "function_call_output" | "custom_tool_call_output" => {
            static WELL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""exit_code\\?":\s*0\b|\bSuccess\b"#).unwrap());
            let id = text(&p["call_id"]);
            let well = !s.itemized && WELL.is_match(&text(&p["output"])); // later logs list what was done as items
            s.is_over(&id, text(&p["output"]).contains("\"answers\"")); // in most modes it can ask nothing
            s.commands.shift_remove(&id);
            if s.itemized || text(&p["output"]).contains("rejected by user") {
                s.naming.shift_remove(&id); // its item tells whether it ran at all; before there were items, this does
            } else {
                s.ran(&id, false);
            }
            s.escalated.shift_remove(&id);
            s.gated.shift_remove(&id);
            if let Some(plan) = s.planning.shift_remove(&id) {
                // A script says first whether all of it went well.
                let said = p["output"].as_str().or_else(|| list(&p["output"]).next()?["text"].as_str()).unwrap_or_default();
                if ["Plan updated", "Script completed"].iter().any(|well| said.starts_with(well)) {
                    s.plans(list(&plan));
                }
            }
            if well {
                s.changed(&id);
            }
            s.touching.shift_remove(&id);
        }
        "message" if !s.itemized && p["role"] == "user" => {
            let words = words(p); // none where it only says where it runs
            let by_user = !words.is_empty() && is_from_user(&p["content"]);
            s.told(words, by_user);
        }
        "message" if !s.itemized && p["role"] == "assistant" => keep(&mut s.note, reply(p)),
        _ => {}
    }
}

fn limits(s: &mut Session, limits: &Value) {
    let window = |w: &Value| {
        let minutes = w["window_minutes"].as_i64().filter(|m| (1..1_000_000_000).contains(m))?;
        Some(Window {
            key: 60 * minutes,
            tier: String::new(),
            used: w["used_percent"].as_f64()?,
            resets: w["resets_at"].as_f64().unwrap_or(0.0),
        })
    };
    let windows: Vec<Window> = ["primary", "secondary"].iter().filter_map(|key| window(&limits[*key])).collect();
    if !windows.is_empty() && (limits["limit_id"].is_null() || limits["limit_id"] == "codex") {
        s.limits_at.clone_from(&s.when);
        s.limits = vec![Provider {
            name: "Codex".into(),
            accounts: vec![Account { name: String::new(), plan: text(&limits["plan_type"]), windows }],
        }];
    }
}

fn call(s: &mut Session, p: &Value) {
    static COMMAND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""?\b(?:cmd|command)"?\s*:\s*(?:\[[^\]]*,\s*)?"((?:[^"\\]|\\.)*)""#).unwrap());
    static WRITES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\bchars["']?\s*:\s*(?:"[^"]|'[^']|`[^`]|\w)"#).unwrap());
    let whole = [&p["input"], &p["arguments"]].into_iter().find(|v| is_some(v)).map(text).unwrap_or_default();
    let name = Some(str_of(p, "name")).filter(|n| !n.is_empty()).unwrap_or("shell");
    let id = text(&p["call_id"]);
    let has = |sign: &str| name.contains(sign) || whole.contains(sign);
    let mut detail = String::new();
    // Newer models call every tool from a script.
    let plan = if name == "update_plan" {
        parse(whole.as_bytes()).and_then(|mut args| Some(args.get_mut("plan")?.take()))
    } else {
        planned(&whole)
    };
    let has_plan = plan.is_some();
    s.planning.extend(plan.map(|plan| (id.clone(), plan)));
    let tool = if name == "update_plan" {
        "todo" // first of all, for its steps may have anything in them
    } else if let Some(found) = COMMAND.captures(&whole) {
        detail = parse(format!("\"{}\"", &found[1]).as_bytes()).map_or_else(|| found[1].to_owned(), |v| text(&v));
        // Plain JSON holds one whole command; what a script runs is only known in part.
        if is_some(&p["arguments"]) {
            let Some(args) = parse(whole.as_bytes()) else { return };
            let command = [&args["command"], &args["cmd"]].into_iter().find(|v| is_some(v));
            if let Some(command) = command {
                detail = match command.as_array() {
                    Some(words) => words.iter().map(|w| quoted(&text(w))).collect::<Vec<_>>().join(" "),
                    None => text(command),
                };
                s.begins(&id, &detail);
                s.commands.insert(id.clone(), Command { text: detail.clone(), at: s.when.clone(), ..Command::default() });
            }
        }
        static FOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\bworkdir"?\s*:\s*"((?:[^"\\]|\\.)*)""#).unwrap());
        FOLDER.captures_iter(&whole).for_each(|found| s.keep_path(&found[1]));
        s.keep_paths(&detail);
        "bash"
    } else if whole.contains("*** Begin Patch") {
        let mut files = edited_in(&whole.replace("\\n", "\n"));
        files.retain(|path| !path.contains("://"));
        detail = files.join(" ");
        s.touching.insert(id.clone(), files);
        "edit"
    } else if has("request_user_input") && !has("_async") {
        "ask"
    } else if name.contains("web") || whole.contains("web__") {
        "web_search"
    } else if has("write_stdin") && !has("exec_command") && !WRITES.is_match(&whole) {
        "wait" // it only looks whether a command that goes on has said more
    } else if has_plan {
        "todo"
    } else if matches!(name, "exec" | "shell" | "exec_command" | "write_stdin") {
        "bash"
    } else {
        name
    };
    static ESCALATED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\bsandbox_permissions["']?\s*:\s*["']require_escalated["']"#).unwrap());
    // A script with more in it may be past the command by now.
    static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\btools\.\w+\s*\(").unwrap());
    if s.asks_user && ESCALATED.is_match(&whole) && CALL.find_iter(&whole).count() <= 1 {
        s.escalated.insert(id.clone());
    }
    if str_of(p, "namespace").starts_with("mcp__") || name == "request_permissions" {
        s.gated.insert(id.clone());
        if name == "request_permissions" && s.asks_user {
            s.escalated.insert(id.clone());
        }
    }
    let step = Session::step_of(s.when.clone(), tool, &detail);
    s.running.insert(id, step.clone());
    if !s.itemized {
        s.step(step);
    }
}

/// The plan that a script gives to `update_plan` last, if it stands there word by word.
fn planned(script: &str) -> Option<Value> {
    static STEP: LazyLock<Regex> = LazyLock::new(|| {
        let text = r#"(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|`((?:[^`\\]|\\.)*)`)"#;
        Regex::new(&format!(r#"\bstep["']?\s*:\s*{text}|\bstatus["']?\s*:\s*["'`](pending|in_progress|completed)\b"#)).unwrap()
    });
    let (_, plan) = script.rsplit_once("tools.update_plan(")?;
    let (mut names, mut states) = (vec![], vec![]);
    for found in STEP.captures_iter(plan) {
        match found.get(4) {
            Some(state) => states.push(state.as_str()),
            None => names.extend((1..4).find_map(|i| found.get(i)).map(|name| name.as_str())),
        }
    }
    let steps = || names.iter().zip(&states).map(|(step, status)| json!({"step": step, "status": status})).collect();
    (names.len() == states.len()).then(steps)
}

fn item(s: &mut Session, item: &Value) {
    s.itemized = true;
    let step = |s: &mut Session, tool: &str, detail: &str| s.step(Session::step_of(s.when.clone(), tool, detail));
    match str_of(item, "type") {
        "UserMessage" => s.told(words(item), is_from_user(&item["content"])),
        "AgentMessage" => keep(&mut s.note, reply(item)),
        "CommandExecution" => {
            let words = item["command"].as_array();
            let told: Vec<&str> = words.into_iter().flatten().filter_map(Value::as_str).collect();
            for (i, word) in told.iter().enumerate() {
                // `sh -c` is given a whole command, others a path, whatever is in it.
                let run = |before: &[&str]| before.last().is_some_and(|word| word.starts_with('-') && word.ends_with('c'));
                let script = run(&told[..i]) && told[..i].iter().any(|word| word.ends_with("sh"));
                if word.starts_with('/') && !script { s.keep_path(word) } else { s.keep_paths(word) }
            }
            s.keep_paths(str_of(item, "command"));
            s.keep_path(str_of(item, "cwd"));
            // One that the user did not allow has no code.
            if item["exit_code"].is_number() && told.iter().chain([&str_of(item, "command")]).any(|word| word.contains("docker")) {
                let command: Vec<_> = told.iter().map(|word| quoted(word)).collect();
                let command = if told.is_empty() { str_of(item, "command").into() } else { command.join(" ") };
                // An item is written once it has ended.
                let began = s.now() - item["duration"]["secs"].as_f64().unwrap_or(0.0);
                s.gave(named(&command), began, false);
            }
            step(s, "bash", &text(words.and_then(|words| words.last()).unwrap_or(&item["command"])));
            s.attempt(is_some(&item["exit_code"]));
        }
        "FileChange" => {
            let files: Vec<String> = item["changes"].as_object().map(|c| c.keys().cloned().collect()).unwrap_or_default();
            step(s, "edit", &files.join(" "));
            files.iter().for_each(|path| s.edited(path));
        }
        "McpToolCall" => step(s, str_of(item, "tool"), ""),
        "Extension" => {
            let kind = str_of(item, "kind");
            step(s, if kind.contains("web") { "web_search" } else { kind }, &text(&item["query"]));
        }
        _ => {}
    }
}
