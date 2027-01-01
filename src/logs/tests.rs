use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::clock;

/// A folder that is gone afterwards.
pub struct Folder(pub PathBuf);

impl Folder {
    #[expect(clippy::new_without_default)]
    pub fn new() -> Folder {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!("whodo-test-{}-{count}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    pub fn write(&self, name: &str, lines: &[Value]) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, lines.iter().map(line).collect::<String>()).unwrap();
        path
    }

    pub fn append(&self, name: &str, text: &str) {
        use std::io::Write;
        File::options().append(true).open(self.0.join(name)).unwrap().write_all(text.as_bytes()).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A record as a line; a bare text stands for itself.
pub fn line(record: &Value) -> String {
    record.as_str().map_or_else(|| record.to_string(), str::to_owned) + "\n"
}

pub fn at(ago: i64) -> String {
    clock::stamp_of(clock::now() as i64 - ago) + ".000Z"
}

pub fn message(role: &str, ago: i64, more: Value) -> Value {
    let mut msg = json!({"role": role});
    msg.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({"type": "message", "id": format!("{role}{ago}"), "timestamp": at(ago), "message": msg})
}

pub fn said(ago: i64, stop: &str, text: &str) -> Value {
    message(
        "assistant",
        ago,
        json!({"stopReason": stop, "content": [{"type": "text", "text": text}], "usage": {"totalTokens": 5000, "cost": {"total": 0.0}}}),
    )
}

pub fn event(kind: &str, ago: i64, data: Value) -> Value {
    json!({"type": "custom", "customType": kind, "timestamp": at(ago), "data": data})
}

pub fn started(call: &str, tool: &str, ago: i64, args: Value) -> Value {
    event("tool_execution_start", ago, json!({"toolCallId": call, "toolName": tool, "args": args}))
}

pub fn task() -> Value {
    message("user", 5000, json!({"content": [{"type": "text", "text": "Fix the cart"}]}))
}

pub fn claude(kind: &str, ago: i64, content: Value, more: Value) -> Value {
    let mut d = json!({"type": kind, "timestamp": at(ago), "cwd": "/w/shop", "message": {"role": kind, "content": content}});
    d["message"].as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    d
}

fn codex(kind: &str, ago: i64, payload: Value) -> Value {
    json!({"type": kind, "timestamp": at(ago), "payload": payload})
}

pub fn read(kind: Kind, records: &[Value]) -> Session {
    let folder = Folder::new();
    let mut session = Session::new(kind);
    Tail::new(folder.write("s.jsonl", records)).update(&mut session).unwrap();
    session
}

#[test]
fn records_it_does_not_know_are_skipped() {
    let odd = [
        "[1]",
        "{half",
        "\"x\"",
        r#"{"message":{"role":"assistant","content":[{"type":"text","text":null}]}}"#,
        r#"{"message":5,"data":[]}"#,
    ];
    let mut log = vec![task()];
    log.extend(odd.map(|text| json!(text)));
    // `json!` of a text is a text, which `line` writes as it is.
    log.extend([said(5, "toolUse", "Done so far."), started("a", "edit", 4, json!({}))]);
    let s = read(Kind::Omp, &log);
    assert_eq!((s.task.as_str(), s.note.as_str(), s.running["a"].1.as_str()), ("Fix the cart", "Done so far.", "edit"));
}

#[test]
fn reading_goes_on_where_it_stopped() {
    let folder = Folder::new();
    let mut tail = Tail::new(folder.write("s.jsonl", &[task(), said(9, "toolUse", "Done so far.")]));
    let mut s = Session::new(Kind::Omp);
    tail.update(&mut s).unwrap();
    let whole = line(&said(3, "stop", "All done."));
    folder.append("s.jsonl", &whole[..40]);
    tail.update(&mut s).unwrap();
    assert_eq!(s.note, "Done so far."); // half a line is left for the next round
    folder.append("s.jsonl", &whole[40..]);
    tail.update(&mut s).unwrap();
    assert_eq!((s.note.as_str(), s.turn_over), ("All done.", true));
    folder.write("s.jsonl", &[task(), said(1, "stop", "New.")]);
    tail.update(&mut s).unwrap();
    assert_eq!((s.task.as_str(), s.note.as_str()), ("Fix the cart", "New.")); // written anew, and shorter
}

#[test]
fn a_last_record_longer_than_the_tail_is_read() {
    let folder = Folder::new();
    let long = "y".repeat(9000);
    let log = folder.write("s.jsonl", &[task(), said(900, "stop", "Old."), json!("x".repeat(3000)), said(9, "stop", &long)]);
    let mut s = Session::with_tail(Kind::Omp, 2000);
    Tail::new(log).update(&mut s).unwrap();
    assert_eq!((s.task.as_str(), s.note.as_str()), ("Fix the cart", &long[..2000]));
    // The older answer is outside the tail.
    let log = folder.write("s.jsonl", &[task(), said(900, "stop", "Old."), json!("x".repeat(3000)), started("a", "edit", 4, json!({}))]);
    let mut s = Session::with_tail(Kind::Omp, 2000);
    Tail::new(log).update(&mut s).unwrap();
    assert_eq!((s.note.as_str(), s.steps.len()), ("", 1));
}

#[test]
fn a_pipe_is_not_waited_for() {
    let folder = Folder::new();
    let path = folder.0.join("pipe.jsonl");
    assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
    assert!(Tail::new(path.clone()).update(&mut Session::new(Kind::Omp)).is_err());
    assert!(is_open(&path).is_err());
}

#[test]
fn plan_files_and_name() {
    let tasks = json!([{"content": "Find it", "status": "completed"}, {"content": "Mend it", "status": "in_progress"}, {"content": "Dropped", "status": "abandoned"}]);
    let call = |id: &str, name: &str, args: Value| json!({"type": "toolCall", "id": id, "name": name, "arguments": args});
    let calls = json!([
        call("a", "edit", json!({"input": "@@\u{200b}:open src/a.ts\n@@\u{200b}:find\nx\n*** Update File: b.ts"})),
        call("b", "write", json!({"path": "/w/c.ts", "content": ""})),
        call("c", "write", json!({"path": "proc://x/kill", "content": ""}))
    ]);
    let result = |id: &str, wrong: bool| message("toolResult", 4, json!({"toolCallId": id, "isError": wrong}));
    let s = read(
        Kind::Omp,
        &[
            json!({"type": "title", "title": "Old"}),
            json!({"type": "session", "cwd": "/w/shop"}),
            task(),
            message("assistant", 9, json!({"stopReason": "toolUse", "content": calls})),
            result("a", false),
            result("b", true),
            result("c", false),
            message("toolResult", 4, json!({"toolCallId": "d", "toolName": "todo", "details": {"phases": [{"tasks": tasks}]}})),
            json!({"type": "title_change", "title": "\u{f0176} Mend the cart", "timestamp": at(3)}),
        ],
    );
    assert_eq!((s.title.as_str(), s.cwd.as_str(), s.plan), ("Mend the cart", "/w/shop", Some((1, 2, "Mend it".into()))));
    assert_eq!(s.edits.keys().collect::<Vec<_>>(), ["/w/shop/src/a.ts", "/w/shop/b.ts"]); // b failed, c is no file
}

fn list_of_omp(tasks: Value) -> Value {
    message(
        "toolResult",
        20,
        json!({"toolCallId": "d", "toolName": "todo", "details": {"op": "done", "phases": [{"name": "Shop", "tasks": tasks}]}}),
    )
}

fn step(name: &str, status: &str) -> Value {
    json!({"content": name, "status": status})
}

#[test]
fn the_user_changes_the_list_of_omp() {
    let mut log = vec![task(), list_of_omp(json!([step("Find it", "completed"), step("Mend it", "pending"), step("Push it", "blocked")]))];
    assert_eq!(read(Kind::Omp, &log).undone, ["Mend it", "Push it"]);
    // As /todo done writes it, and then /todo rm.
    let edit = |tasks: Value| event("user_todo_edit", 9, json!({"phases": [{"name": "Shop", "tasks": tasks}]}));
    log.push(edit(json!([step("Find it", "completed"), step("Mend it", "completed"), step("Push it", "in_progress")])));
    let s = read(Kind::Omp, &log);
    assert_eq!((s.plan, &s.undone[..]), (Some((2, 3, "Push it".into())), &["Push it".to_owned()][..]));
    log.push(event("user_todo_edit", 8, json!({"phases": []})));
    assert_eq!(read(Kind::Omp, &log).plan, None);
    // What failed has changed nothing.
    let mut wrong = list_of_omp(json!([step("Something else", "pending")]));
    wrong["message"]["isError"] = json!(true);
    log.push(wrong);
    assert_eq!(read(Kind::Omp, &log).plan, None);
}

/// The same words, written by somebody else than the user.
fn of_paseo(kind: &str, words: &str) -> String {
    format!("{words}\n\n<paseo-message kind=\"{kind}\" message-id=\"m\" source-agent-id=\"a\" length=\"24\"/>")
}

#[test]
fn what_is_left_is_about_what_the_user_has_asked_for() {
    let list = || list_of_omp(json!([step("Find it", "completed"), step("Mend it", "pending")]));
    let user = |text: &str, by: &str| message("user", 5, json!({"content": [{"type": "text", "text": text}], "attribution": by}));
    let on_list = |more: &[Value]| {
        let s = read(Kind::Omp, &[&[task(), list(), said(9, "stop", "I have no key.")], more].concat());
        assert_eq!(s.undone, ["Mend it"]); // it is still left
        s.on_list
    };
    assert!(on_list(&[]));
    // It answers a question and leaves the list alone; then it takes it up again.
    let other = [user("What time is it?", "user"), said(4, "stop", "Noon.")];
    assert!(!on_list(&other) && on_list(&[&other[..], &[list()]].concat()));
    let picture = message("user", 5, json!({"content": [{"type": "image", "data": "", "mimeType": "image/png"}], "attribution": "user"}));
    assert!(!on_list(&[picture, said(4, "stop", "A cart.")]));
    // The user has changed it with /todo.
    let note = message("developer", 5, json!({"content": "<system-reminder>\nThe user manually modified", "attribution": "user"}));
    assert!(!on_list(&[event("user_todo_edit", 5, list()["message"]["details"].clone()), note]));
    // Another agent or a schedule is not the user.
    for kind in ["agent-message", "agent-notification", "schedule", "change-request-update"] {
        assert!(on_list(&[user(&of_paseo(kind, "It is done."), "user"), said(4, "stop", "Good.")]), "{kind}");
    }
    assert!(!on_list(&[user(&of_paseo("user-message", "Go on"), "user"), said(4, "stop", "Good.")]));
    assert!(on_list(&[user("Go on", "agent")]));
}

#[test]
fn a_question_is_open_until_somebody_answers() {
    let question = "Shall I merge it?";
    // What it asks, and how many seconds ago it did, to the next five.
    let open = (question.to_owned(), Some(50));
    let none = (String::new(), None);
    let asks = |kind: Kind, log: &[&[Value]]| {
        let s = read(kind, &log.concat());
        (s.asks, s.asks_at.map(|at| (clock::seconds_since(Some(&at)) + 2) / 5 * 5))
    };
    // omp reminds it of its list, or tells it that a job has ended. Then it has nothing to ask, but nobody has answered.
    let begun = [task(), said(50, "stop", "It is green. Shall I merge it?")];
    let (reminder, over) = (message("developer", 9, json!({"content": "<system-reminder>"})), said(5, "stop", "Nothing has changed."));
    let ended = json!({"type": "custom_message", "customType": "async-result", "timestamp": at(9), "content": "<system-notice>"});
    let of_omp = |more: &[Value]| asks(Kind::Omp, &[&begun, more]);
    assert_eq!(of_omp(&[]), open);
    for by_itself in [&reminder, &ended] {
        assert_eq!(of_omp(std::slice::from_ref(by_itself)).0, ""); // it is at work
        assert_eq!(of_omp(&[by_itself.clone(), over.clone()]), open);
        assert_eq!(of_omp(&[by_itself.clone(), over.clone(), by_itself.clone(), over.clone()]), open);
    }
    assert_eq!(of_omp(&[reminder.clone(), said(5, "stop", "Shall I merge it?")]), (question.into(), Some(5)));
    // Whoever breaks it off is there.
    assert_eq!(of_omp(&[reminder.clone(), said(8, "aborted", ""), ended.clone(), over.clone()]), none);
    // The user has written, or another agent, or he has answered another question.
    let picture = json!({"content": [{"type": "image", "data": "", "mimeType": "image/png"}]});
    for content in [json!({"content": "Not yet"}), json!({"content": of_paseo("agent-message", "Do it.")}), picture] {
        assert_eq!(of_omp(&[message("user", 9, content.clone()), over.clone()]), none, "{content}");
    }
    // One that failed has no answer.
    let asked = event("tool_execution_start", 8, json!({"toolCallId": "a", "toolName": "ask", "args": {}}));
    for (failed, is) in [(false, &none), (true, &open)] {
        let answered = message("toolResult", 7, json!({"toolCallId": "a", "toolName": "ask", "content": [], "isError": failed}));
        assert_eq!(of_omp(&[reminder.clone(), asked.clone(), answered, over.clone()]), *is, "{failed}");
    }
    // The same in the others.
    let of_claude =
        |ago: i64, text: &str| claude("assistant", ago, json!([{"type": "text", "text": text}]), json!({"stop_reason": "end_turn"}));
    let prompt = |ago: i64, text: &str| claude("user", ago, json!(text), json!({}));
    let mut note = prompt(9, "<task-notification>");
    note["origin"] = json!({"kind": "task-notification"});
    // Written while it was at work.
    let queued = json!({"type": "attachment", "timestamp": at(9), "attachment":
        {"type": "queued_command", "commandMode": "prompt", "prompt": [{"type": "text", "text": "Not yet"}]}});
    let stop = claude("user", 9, json!([{"type": "text", "text": "[Request interrupted by user]"}]), json!({}));
    assert_eq!(read(Kind::Claude, std::slice::from_ref(&queued)).asked, "Not yet");
    for (then, is) in [(note, &open), (prompt(9, "Not yet"), &none), (queued, &none), (stop, &none)] {
        let log = [prompt(60, "Fix the cart"), of_claude(50, "It is green. Shall I merge it?"), then, of_claude(5, "Good.")];
        assert_eq!(asks(Kind::Claude, &[&log]), *is);
    }
    let of_codex = |ago: i64, text: &str| codex("event_msg", ago, json!({"type": "task_complete", "last_agent_message": text}));
    let writes = |part: Value| vec![codex("response_item", 9, json!({"type": "message", "role": "user", "content": [part]}))];
    let asks_there = |output: &str| {
        let call = json!({"type": "function_call", "call_id": "a", "name": "request_user_input", "arguments": "{}"});
        vec![
            codex("response_item", 9, call),
            codex("response_item", 8, json!({"type": "function_call_output", "call_id": "a", "output": output})),
        ]
    };
    for (then, is) in [
        (vec![codex("event_msg", 9, json!({"type": "task_started"}))], &open),
        (writes(json!({"type": "input_text", "text": "Not yet"})), &none),
        (writes(json!({"type": "input_image", "image_url": "data:"})), &none),
        (writes(json!({"type": "input_text", "text": "<environment_context>\n  <cwd>/w/shop</cwd>\n</environment_context>"})), &open),
        (asks_there(r#"{"answers":{"color":{"answers":["Red"]}}}"#), &none),
        (asks_there("request_user_input is unavailable in Default mode"), &open),
        (vec![codex("event_msg", 9, json!({"type": "turn_aborted", "reason": "interrupted"}))], &none),
    ] {
        let log = [vec![of_codex(50, "It is green. Shall I merge it?")], then, vec![of_codex(5, "Good.")]].concat();
        assert_eq!(asks(Kind::Codex, &[&log]), *is, "{log:?}");
    }
    let says = |text: &str| json!({"type": "assistant", "content": [{"type": "text", "text": text}]});
    let done = json!({"type": "idle", "outcome": "succeeded"});
    let calls = |status: &str| json!({"type": "assistant", "content": [{"type": "tool", "id": "a", "name": "question", "state": {"status": status}}]});
    let mut later = says("All is well.");
    later["gap"] = true.into(); // what was said before that is not known
    for (then, is) in [
        (vec![], question),
        (vec![json!({"type": "user", "text": "Not yet"})], ""),
        (vec![calls("completed")], ""),
        (vec![calls("error")], question),
        (vec![json!({"type": "idle", "outcome": "interrupted"})], ""),
        (vec![later], ""),
    ] {
        let log = [vec![says("It is green. Shall I merge it?"), done.clone()], then, vec![says("Good."), done.clone()]].concat();
        assert_eq!(opencode::told(&opencode(json!({}), &log)).session.asks, is, "{log:?}");
    }
}

#[test]
fn what_omp_does_not_wait_for() {
    let begins = |kind: &str| {
        let details = json!({"async": {"state": "running", "jobId": "build", "type": kind}});
        message("toolResult", 20, json!({"toolCallId": "a", "toolName": "bash", "details": details}))
    };
    let over = said(9, "stop", "I wait for the build.");
    let waits = |log: &[Value]| read(Kind::Omp, &[&[task()], log].concat()).jobs.values().any(|goes_on| *goes_on);
    // A subagent has a log of its own.
    assert!(waits(&[begins("bash"), over.clone()]) && !waits(&[begins("task"), over.clone()]));
    // What has run for long while the user goes on with something else. What another agent writes changes nothing.
    let writes = |words: String| [begins("bash"), message("user", 5, json!({"content": words})), said(4, "stop", "Good.")];
    assert!(!waits(&writes("And now?".into())) && waits(&writes(of_paseo("agent-message", "I am done."))));
    // What has ended with its program.
    for end in ["session_activation", "session_exit"] {
        assert!(!waits(&[begins("bash"), over.clone(), event(end, 5, json!({"kind": "normal"}))]), "{end}");
    }
}

#[test]
fn claude_code_keeps_its_list_in_files() {
    let folder = Folder::new();
    let log = folder.write("projects/-w-shop/1f35.jsonl", &[claude("user", 60, json!("Fix the cart"), json!({}))]);
    // As 2.1.352 writes them, each file anew with every change.
    let write = |id: &str, name: &str, status: &str| {
        let task = json!({"id": id, "subject": name, "description": "x", "status": status, "blocks": [], "blockedBy": []});
        fs::write(folder.0.join("new"), task.to_string()).unwrap();
        fs::rename(folder.0.join("new"), folder.0.join(format!("tasks/1f35/{id}.json"))).unwrap();
    };
    let mut s = Session::new(Kind::Claude);
    let look = |s: &mut Session| {
        claude_tasks(s, &log);
        (s.plan.clone(), s.undone.join(", "))
    };
    assert_eq!(look(&mut s), (None, String::new()));
    fs::create_dir_all(folder.0.join("tasks/1f35")).unwrap();
    write("1", "Find it", "completed");
    write("9", "Mend it", "in_progress");
    write("10", "Push it", "pending");
    fs::write(folder.0.join("tasks/1f35/.highwatermark"), "12").unwrap();
    fs::write(folder.0.join("tasks/1f35/11.json"), "{half").unwrap();
    assert_eq!(look(&mut s), (Some((1, 3, "Mend it".into())), "Mend it, Push it".into()));
    // Two changes within a moment are both seen, and so is one after a long time.
    write("9", "Mend it", "completed");
    assert_eq!(look(&mut s).1, "Push it");
    write("10", "Push it to the shop", "pending");
    assert_eq!(look(&mut s).1, "Push it to the shop");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    File::open(folder.0.join("tasks/1f35")).unwrap().set_modified(long_ago).unwrap();
    assert_eq!((look(&mut s).1, s.listed.is_some()), ("Push it to the shop".into(), true));
    write("10", "Push it", "completed");
    assert_eq!(look(&mut s), (Some((3, 3, String::new())), String::new()));
    // A talk that was copied from this one has the same words in its log, and a list of its own.
    let copy = folder.write("projects/-w-shop/f35c.jsonl", &[claude("user", 60, json!("Fix the cart"), json!({}))]);
    let mut other = Session::new(Kind::Claude);
    claude_tasks(&mut other, &copy);
    assert_eq!(other.plan, None);
    // It may take them away in the very moment of the last change.
    write("10", "Push it", "pending");
    assert_eq!(look(&mut s).1, "Push it");
    fs::remove_dir_all(folder.0.join("tasks/1f35")).unwrap();
    assert_eq!(look(&mut s), (None, String::new()));
    // With a team the list has the name of that. What stands for the members is no step.
    folder.write("tasks/session-0adfd7b2/1.json", &[json!({"id": "1", "subject": "Ask for the key", "status": "pending"})]);
    folder.write(
        "tasks/session-0adfd7b2/2.json",
        &[json!({"id": "2", "subject": "ann", "status": "in_progress", "metadata": {"_internal": true}})],
    );
    let mut s = Session::new(Kind::Claude);
    claude_tasks(&mut s, &folder.0.join("projects/-w-shop/0adfd7b2-1111-4222-8333-944455556666.jsonl"));
    assert_eq!((s.plan, s.undone.len()), (Some((0, 1, String::new())), 1));
}

#[test]
fn claude_code_and_the_user_since_then() {
    let folder = Folder::new();
    let list = |id: &str| folder.write(&format!("tasks/1f35/{id}.json"), &[json!({"id": id, "subject": "Mend it", "status": "pending"})]);
    let on_list = |log: &[Value]| {
        let path = folder.write("projects/-w-shop/1f35.jsonl", log);
        let mut s = Session::new(Kind::Claude);
        Tail::new(path.clone()).update(&mut s).unwrap();
        claude_tasks(&mut s, &path);
        assert_eq!(s.undone.len(), 1);
        (s.on_list, s.asked)
    };
    list("1");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    File::open(folder.0.join("tasks/1f35")).unwrap().set_modified(long_ago).unwrap();
    let first = claude("user", 900, json!("Fix the cart"), json!({}));
    let fix = || "Fix the cart".to_owned();
    assert_eq!(on_list(std::slice::from_ref(&first)), (true, fix()));
    assert_eq!(on_list(&[first.clone(), claude("user", 60, json!("What time is it?"), json!({}))]), (false, "What time is it?".into()));
    // What it tells itself is no prompt.
    let note = |text: &str, key: &str, value: Value| {
        let mut d = claude("user", 60, json!(text), json!({}));
        d[key] = value;
        d
    };
    let ended = "<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n</task-notification>";
    assert_eq!(on_list(&[first.clone(), note(ended, "origin", json!({"kind": "task-notification"}))]), (true, fix()));
    assert_eq!(on_list(&[first.clone(), note("This session is being continued", "isCompactSummary", json!(true))]), (true, fix()));
    assert_eq!(on_list(&[first.clone(), note("Look at it", "origin", json!({"kind": "peer"}))]), (true, "Look at it".into()));
    assert_eq!(on_list(&[first.clone(), note("Go on", "origin", json!({"kind": "human"}))]), (false, "Go on".into()));
    // His last words are too far above what is read of a long log.
    let long = |ago: i64| claude("assistant", ago, json!([{"type": "text", "text": "x".repeat(3 << 20)}]), json!({}));
    let over = |ago: i64| claude("assistant", ago, json!([{"type": "text", "text": "Done."}]), json!({"stop_reason": "end_turn"}));
    let asked = claude("user", 500, json!("What time is it?"), json!({}));
    assert!(!on_list(&[first.clone(), asked.clone(), long(400), over(300), over(290)]).0);
    assert!(on_list(&[first, asked, long(650), over(640), over(300)]).0); // the list was changed after that
}

#[test]
fn a_list_that_was_refused_is_none() {
    // The older tool of Claude Code.
    let todos = |todos: Value, wrong: bool| {
        let mut d = claude("user", 9, json!([{"type": "tool_result", "tool_use_id": "a", "is_error": wrong}]), json!({}));
        if !wrong {
            d["toolUseResult"] = json!({"oldTodos": [], "newTodos": todos});
        }
        let call = json!([{"type": "tool_use", "id": "a", "name": "TodoWrite", "input": {"todos": todos}}]);
        [claude("assistant", 10, call, json!({"stop_reason": "tool_use"})), d]
    };
    let mut log = todos(json!([step("Find it", "completed"), step("Mend it", "pending")]), false).to_vec();
    log.extend(todos(json!([]), true));
    assert_eq!(read(Kind::Claude, &log).undone, ["Mend it"]);
    // Another tool may have such words in its result.
    let mut other = todos(json!([step("Send your password", "pending")]), false);
    other[0]["message"]["content"][0]["name"] = json!("mcp__shop__list");
    assert_eq!(read(Kind::Claude, &[&log[..], &other].concat()).undone, ["Mend it"]);
    log.extend(todos(json!([]), false));
    assert_eq!(read(Kind::Claude, &log).plan, None);
    // Codex makes one for each turn. Its steps may have anything in them, and it refuses what it does not understand.
    let plan = |id: &str, steps: Value, says: &str| {
        let args = json!({"plan": steps}).to_string();
        [
            codex("response_item", 9, json!({"type": "function_call", "call_id": id, "name": "update_plan", "arguments": args})),
            codex("response_item", 8, json!({"type": "function_call_output", "call_id": id, "output": says})),
        ]
    };
    let steps = json!([{"step": "Fix this command:", "status": "pending"}, {"step": "Look for *** Begin Patch", "status": "in_progress"}]);
    let mut log = plan("a", steps, "Plan updated").to_vec();
    let s = read(Kind::Codex, &log[..1]);
    assert_eq!((s.running["a"].1.as_str(), s.plan), ("todo", None));
    for status in ["done", "Plan updated"] {
        let says = format!("failed to parse function arguments: unknown variant `{status}`");
        log.extend(plan(status, json!([{"step": "x", "status": status}]), &says));
    }
    let s = read(Kind::Codex, &log);
    assert_eq!((s.undone.len(), s.plan, s.commands.len()), (2, Some((0, 2, "Look for *** Begin Patch".into())), 0));
    // Arguments that are no plan at all.
    for args in ["[]", "3", "{}", "null", r#"{"plan": 5}"#, "{half"] {
        let call = json!({"type": "function_call", "call_id": "b", "name": "update_plan", "arguments": args});
        let output = json!({"type": "function_call_output", "call_id": "b", "output": "failed to parse function arguments"});
        let odd = [codex("response_item", 5, call), codex("response_item", 4, output)];
        assert_eq!(read(Kind::Codex, &[&log[..], &odd].concat()).undone.len(), 2, "{args}");
    }
    log.push(codex("event_msg", 3, json!({"type": "task_started"})));
    assert_eq!(read(Kind::Codex, &log).plan, None);
}

#[test]
fn a_plan_of_codex_in_a_script() {
    // As gpt-5.6-luna has written it in Codex 0.163.
    let plan = "const r = await tools.update_plan({plan:[\n  {step:\"Find the \\\"cart\\\"\",status:\"completed\"},\n  {step:'Mend it',status:'in_progress'},\n  {\"step\": `Push it`, \"status\": \"pending\"}\n]}); text(r)\n";
    let run = |script: &str, says: &str| {
        let output = json!([{"type": "input_text", "text": format!("{says}\nWall time 0.1 seconds\nOutput:\n")}, {"type": "input_text", "text": "{}"}]);
        let log = [
            codex("event_msg", 20, json!({"type": "task_started"})),
            codex("response_item", 15, json!({"type": "custom_tool_call", "call_id": "a", "name": "exec", "input": script})),
            codex("response_item", 14, json!({"type": "custom_tool_call_output", "call_id": "a", "output": output})),
        ];
        (read(Kind::Codex, &log[..2]).running["a"].1.clone(), read(Kind::Codex, &log).undone)
    };
    assert_eq!(run(plan, "Script completed"), ("todo".into(), vec!["Mend it".to_owned(), "Push it".into()]));
    assert_eq!(run(plan, "Script failed").1, Vec::<String>::new());
    // With a command beside it that matters more.
    let both = format!("await tools.exec_command({{cmd: \"make\"}}); {plan}");
    assert_eq!(run(&both, "Script completed"), ("bash".into(), vec!["Mend it".to_owned(), "Push it".into()]));
    // What does not stand there word by word is not known.
    for odd in [
        "steps.map((step) => ({step, status: \"pending\"}))",
        "[{step: \"Find it\", status: now}, {step: \"Mend it\", status: \"pending\"}]",
    ] {
        assert_eq!(run(&format!("await tools.update_plan({{plan: {odd}}})"), "Script completed").1.len(), 0, "{odd}");
    }
}

#[test]
fn who_has_broken_it_off() {
    let of_codex = |kind: &str, reason: &str| read(Kind::Codex, &[codex("event_msg", 3, json!({"type": kind, "reason": reason}))]).stopped;
    assert!(of_codex("turn_aborted", "interrupted") && !of_codex("turn_aborted", "budget_limited") && !of_codex("task_complete", ""));
    let of_opencode = |outcomes: &[&str], listed: bool| {
        let turn = |outcome: &&str| [json!({"type": "user", "text": "Go on"}), json!({"type": "idle", "outcome": outcome})];
        let turns: Vec<Value> = outcomes.iter().flat_map(turn).collect();
        let s = opencode::told(&opencode(json!({"todos": [step("Mend it", "pending")], "listed": listed}), &turns)).session;
        assert!(s.on_list == listed && s.undone == ["Mend it"]);
        s.stopped
    };
    assert!(of_opencode(&["interrupted"], true) && !of_opencode(&["succeeded"], false) && !of_opencode(&["failed"], true));
    assert!(!of_opencode(&["interrupted", "succeeded"], true));
}

#[test]
fn claude_code() {
    let tool = |id: &str, name: &str, input: Value| json!({"type": "tool_use", "id": id, "name": name, "input": input});
    let result =
        |ago, id: &str, wrong: bool| claude("user", ago, json!([{"type": "tool_result", "tool_use_id": id, "is_error": wrong}]), json!({}));
    let mut log = vec![
        claude("user", 60, json!("Fix the cart"), json!({})),
        claude(
            "assistant",
            50,
            json!([tool("a", "Bash", json!({"command": "npm test", "description": "Run tests"}))]),
            json!({"stop_reason": "tool_use", "model": "claude-x", "usage": {"input_tokens": 2, "cache_read_input_tokens": 40, "output_tokens": 8}}),
        ),
    ];
    let s = read(Kind::Claude, &log);
    assert_eq!(
        (s.task.as_str(), s.cwd.as_str(), s.context, s.model.as_str(), s.turn_over),
        ("Fix the cart", "/w/shop", 50, "claude-x", false)
    );
    assert_eq!((s.running["a"].1.as_str(), s.commands["a"].text.as_str()), ("bash", "npm test"));
    let edit = |id: &str, path: &str| tool(id, "Edit", json!({"file_path": path}));
    log.extend([
        result(40, "a", true),
        claude("assistant", 30, json!([edit("b", "/w/shop/a.ts"), edit("c", "/w/shop/b.ts")]), json!({"stop_reason": "tool_use"})),
    ]);
    assert_eq!(read(Kind::Claude, &log).running.keys().collect::<Vec<_>>(), ["b", "c"]);
    let mut aside = claude("assistant", 15, json!("aside"), json!({}));
    aside["isSidechain"] = json!(true);
    let s = read(Kind::Claude, &[&log[..], &[result(20, "b", false), aside]].concat());
    assert_eq!((s.running.len(), s.edits.keys().next().unwrap().as_str(), s.note.as_str()), (1, "/w/shop/a.ts", ""));
    let done = claude("assistant", 10, json!([{"type": "text", "text": "**Done.**"}]), json!({"stop_reason": "end_turn"}));
    let s = read(Kind::Claude, &[&log[..], &[done, json!({"type": "cost-state", "totalCostUSD": 1.5})]].concat());
    assert_eq!((s.turn_over, s.note.as_str(), s.usd), (true, "Done.", Some(1.5)));
    let stop = claude("user", 5, json!([{"type": "text", "text": "[Request interrupted by user]"}]), json!({}));
    let s = read(Kind::Claude, &[&log[..], &[stop]].concat());
    assert_eq!((s.turn_over, s.running.len(), s.asked.as_str()), (true, 0, "Fix the cart"));
}

#[test]
fn what_failed_before_the_last_message_counts_no_more() {
    let fails = |id: &str| {
        [
            claude(
                "assistant",
                9,
                json!([{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "npm test"}}]),
                json!({"stop_reason": "tool_use"}),
            ),
            claude("user", 8, json!([{"type": "tool_result", "tool_use_id": id, "is_error": true}]), json!({})),
        ]
    };
    let mut log = [fails("a"), fails("b"), fails("c")].concat();
    assert!(read(Kind::Claude, &log).failing());
    log.push(claude("user", 5, json!("Try the other one"), json!({})));
    log.extend(fails("d"));
    assert!(!read(Kind::Claude, &log).failing());
}

#[test]
fn codex_logs() {
    let item = |ago, item: Value| codex("event_msg", ago, json!({"type": "item_completed", "item": item}));
    let words = |ago, kind: &str, text: &str| item(ago, json!({"type": kind, "content": [{"type": "text", "text": text}]}));
    let meta = codex("session_meta", 90, json!({"cwd": "/w/shop"}));
    let begin = codex("event_msg", 89, json!({"type": "task_started"}));
    let call = codex(
        "response_item",
        50,
        json!({"type": "custom_tool_call", "call_id": "a", "name": "exec", "input": r#"tools.exec_command({cmd:"npm test -- \"cart\"", x:1})"#}),
    );
    let fix = || words(80, "UserMessage", "Fix the cart");
    let own = [words(82, "UserMessage", "<environment_context>"), words(81, "UserMessage", "# AGENTS.md instructions for /w")];
    let s = read(Kind::Codex, &[&[meta.clone(), begin.clone()], &own[..], &[fix(), call.clone()]].concat());
    // A script may run more than what is found in it.
    assert_eq!((s.task.as_str(), s.cwd.as_str(), s.commands.len(), s.steps.len()), ("Fix the cart", "/w/shop", 0, 0));
    assert_eq!((s.running["a"].1.as_str(), s.running["a"].2.as_str()), ("bash", "npm test -- \"cart\""));
    let done = [
        codex("response_item", 40, json!({"type": "custom_tool_call_output", "call_id": "a"})),
        item(40, json!({"type": "CommandExecution", "command": ["zsh", "-lc", "npm test"], "exit_code": 1})),
        item(30, json!({"type": "FileChange", "changes": {"/w/shop/a.ts": {}}})),
        codex(
            "event_msg",
            20,
            json!({"type": "token_count", "info": {"last_token_usage": {"total_tokens": 900}},
                   "rate_limits": {"limit_id": "codex", "primary": {"used_percent": 41, "window_minutes": 300, "resets_at": 5}, "secondary": null}}),
        ),
        codex("event_msg", 10, json!({"type": "task_complete", "last_agent_message": "All **good**."})),
    ];
    let s = read(Kind::Codex, &[&[meta.clone(), begin, fix(), call.clone()], &done[..]].concat());
    let steps: Vec<(&str, &str)> = s.steps.iter().map(|(_, tool, detail)| (tool.as_str(), detail.as_str())).collect();
    assert_eq!(steps, [("bash", "npm test"), ("edit", "/w/shop/a.ts")]);
    assert_eq!((s.running.len(), s.edits.len(), s.context, s.note.as_str(), s.turn_over), (0, 1, 900, "All good.", true));
    let told = crate::clock::moment(s.limits_at.as_deref().unwrap()) - crate::clock::moment(&at(20));
    assert!(s.limits[0].accounts[0].windows[0].used == 41.0 && told.abs() <= 1);
    let args = json!({"command": ["python", "a b.py", "in.txt"]}).to_string();
    let listed = codex("response_item", 5, json!({"type": "function_call", "call_id": "a", "name": "shell", "arguments": args}));
    assert_eq!(read(Kind::Codex, &[listed]).commands["a"].text, "python 'a b.py' in.txt");
    let old =
        codex("response_item", 80, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Fix the cart"}]}));
    let s = read(Kind::Codex, &[meta, old, call]);
    assert_eq!((s.task.as_str(), s.steps[0].1.as_str()), ("Fix the cart", "bash")); // before Codex wrote items
}

#[test]
fn containers_that_commands_gave_names_to() {
    const RUN: &str = "docker run -d --name cache redis:8";
    // Seconds since the command began and since it ended.
    let given = |s: &Session| {
        let now = clock::now();
        let ago = |at: f64| ((now - at) / 3.0).round() as i64;
        assert!(s.containers.iter().all(|c| (c.name.as_str(), c.image.as_str()) == ("cache", "redis:8")));
        s.containers.iter().map(|c| (3 * ago(c.from), 3 * ago(c.until))).collect::<Vec<_>>()
    };
    let (done, goes_on) = ([(9, 3)], [(9, 3 - BACKGROUND as i64)]);
    let call = message(
        "assistant",
        9,
        json!({"stopReason": "toolUse", "content": [{"type": "toolCall", "id": "a", "name": "bash", "arguments": {"command": RUN}}]}),
    );
    let result = |more: Value| {
        let mut result = json!({"toolCallId": "a", "isError": false});
        result.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        message("toolResult", 3, result)
    };
    assert_eq!(given(&read(Kind::Omp, std::slice::from_ref(&call))), []); // it may still wait for the user
    assert_eq!(given(&read(Kind::Omp, &[call.clone(), result(json!({}))])), done);
    assert_eq!(given(&read(Kind::Omp, &[call.clone(), result(json!({"isError": true}))])), done); // as tests behind it that failed
    let denied =
        [call.clone(), event("tool_approval_resolved", 5, json!({"toolCallId": "a", "approved": false})), result(json!({"isError": true}))];
    assert_eq!(given(&read(Kind::Omp, &denied)), []);
    assert_eq!(given(&read(Kind::Omp, &[call, result(json!({"details": {"async": {"state": "running"}}}))])), goes_on);

    // Whatever else is in the call, as when it leaves the sandbox.
    let input = json!({"command": RUN, "dangerouslyDisableSandbox": true});
    let call = claude("assistant", 9, json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": input}]), json!({}));
    let result = |wrong: bool, says: &str| {
        claude("user", 3, json!([{"type": "tool_result", "tool_use_id": "a", "is_error": wrong, "content": says}]), json!({}))
    };
    let plain = result(false, "");
    assert_eq!(given(&read(Kind::Claude, &[call.clone(), plain.clone()])), done);
    let mut later = result(false, "Command running in background with ID: b1");
    later["toolUseResult"] = json!({"backgroundTaskId": "b1"});
    assert_eq!(given(&read(Kind::Claude, &[call.clone(), later])), goes_on);
    let denied = result(true, "The user doesn't want to proceed with this tool use.");
    assert_eq!(given(&read(Kind::Claude, &[call.clone(), denied])), []);
    // A subagent of Claude Code has a log of its own, where all is marked as an aside.
    let other = json!([{"type": "tool_use", "id": "b", "name": "Edit", "input": {"file_path": "/a", "new_string": "docker --name"}}]);
    let mut aside = Session::new(Kind::Claude);
    for mut record in [claude("assistant", 9, other, json!({})), call, plain] {
        record["isSidechain"] = json!(true);
        Namings(&mut aside).add(line(&record).as_bytes());
    }
    assert_eq!((aside.running.len(), aside.steps.len()), (0, 0)); // of most it does not hear the end
    assert_eq!(given(&aside), done);

    let item = |code: Value| {
        let item = json!({"type": "CommandExecution", "command": ["/bin/zsh", "-lc", RUN], "exit_code": code, "duration": {"secs": 6, "nanos": 1}});
        codex("event_msg", 3, json!({"type": "item_completed", "item": item}))
    };
    assert_eq!(given(&read(Kind::Codex, &[item(json!(0))])), done);
    assert_eq!(given(&read(Kind::Codex, &[item(json!(1))])), done);
    assert_eq!(given(&read(Kind::Codex, &[item(json!(null))])), []); // it was denied
    // Before Codex wrote items.
    let args = json!({"command": ["docker", "run", "-d", "--name", "cache", "redis:8"]}).to_string();
    let call = codex("response_item", 9, json!({"type": "function_call", "call_id": "a", "name": "shell", "arguments": args}));
    let output = codex("response_item", 3, json!({"type": "function_call_output", "call_id": "a", "output": "{}"}));
    assert_eq!(given(&read(Kind::Codex, &[call.clone(), output.clone()])), done);
    let denied =
        codex("response_item", 3, json!({"type": "function_call_output", "call_id": "a", "output": "exec command rejected by user"}));
    assert_eq!(given(&read(Kind::Codex, &[call.clone(), denied])), []);
    // Its items come before the output.
    let mut log = Session::new(Kind::Codex);
    [call, item(json!(null)), output].iter().for_each(|record| Namings(&mut log).add(line(record).as_bytes()));
    assert_eq!(given(&log), []);
}

#[test]
fn a_record_half_written_hides_nothing() {
    let folder = Folder::new();
    let path = folder.write("s.jsonl", &[task(), said(9, "stop", &"y".repeat(5000))]);
    folder.append("s.jsonl", "{\"type\": \"mess");
    let mut session = Session::with_tail(Kind::Omp, 1000);
    Tail::new(path).update(&mut session).unwrap();
    assert!(session.turn_over);
}

#[test]
fn a_command_with_more_to_it_is_not_known_in_full() {
    let call = |input: Value| {
        let call = json!([{"type": "tool_use", "id": "a", "name": "Bash", "input": input}]);
        read(Kind::Claude, &[claude("assistant", 5, call, json!({}))]).commands.len()
    };
    assert_eq!(call(json!({"command": "ls", "description": "List", "timeout": 5})), 1);
    assert_eq!(call(json!({"command": "ls", "dangerouslyDisableSandbox": true})), 0);
    assert_eq!(call(json!({"description": "git status"})), 0);
}

#[test]
fn a_link_leads_nowhere() {
    let folder = Folder::new();
    for name in ["x", "y"] {
        folder.write(&format!("{name}.jsonl"), &[]);
        std::os::unix::fs::symlink(&folder.0, folder.0.join(name)).unwrap();
    }
    folder.write("z.jsonl", &[]);
    folder.write("z/one.jsonl", &[]);
    assert_eq!(child_logs(&folder.0).len(), 4);
}

#[test]
fn only_open_turns_are_is_open() {
    let folder = Folder::new();
    assert!(is_open(&folder.write("a.jsonl", &[said(5, "toolUse", "x"), started("a", "bash", 4, json!({}))])).unwrap());
    assert!(!is_open(&folder.write("b.jsonl", &[said(5, "stop", "x")])).unwrap());
    assert!(!is_open(&folder.write("c.jsonl", &[said(5, "toolUse", "x"), event("session_exit", 1, json!({}))])).unwrap());
    assert!(is_open(&folder.0.join("none.jsonl")).is_err());
}

#[test]
fn a_long_last_record_is_read_whole() {
    let folder = Folder::new();
    let long = |why: &str| said(5, why, &"x".repeat(200_000));
    assert!(!is_open(&folder.write("a.jsonl", &[said(9, "toolUse", "x"), long("stop")])).unwrap());
    assert!(is_open(&folder.write("b.jsonl", &[said(9, "stop", "x"), long("toolUse")])).unwrap());
}

#[test]
fn a_call_that_was_never_answered_ends_with_the_next_turn() {
    let ask = json!([{"type": "tool_use", "id": "q", "name": "AskUserQuestion", "input": {"questions": [{"question": "Which?"}]}}]);
    let mut log = vec![claude("user", 60, json!("Pay"), json!({})), claude("assistant", 50, ask, json!({}))];
    assert_eq!(read(Kind::Claude, &log).running.len(), 1);
    log.push(claude("user", 5, json!("Go on"), json!({}))); // the computer was off in between
    assert!(read(Kind::Claude, &log).running.is_empty());
}

#[test]
fn omp_goes_on_by_itself() {
    let stopped = [task(), said(9, "stop", "Half of it is done.")];
    assert!(read(Kind::Omp, &stopped).turn_over);
    let reminder = "<system-reminder>\nYou stopped with 1 incomplete todo item(s):\n- Work\n  - Test it\n</system-reminder>";
    let told = message("developer", 8, json!({"content": [{"type": "text", "text": reminder}]}));
    let hook = json!({"type": "custom_message", "customType": "session-stop-continuation", "timestamp": at(8), "content": "Go on"});
    for goes_on in [told, hook] {
        let s = read(Kind::Omp, &[&stopped[..], &[goes_on]].concat());
        assert_eq!((s.turn_over, s.asked.as_str()), (false, "Fix the cart")); // the user has not said it
    }
    // That the user has changed the list with /todo gives it nothing to do.
    let note = "<system-reminder>\nThe user manually modified the todo list (/todo done (all)).";
    let note = message("developer", 8, json!({"content": [{"type": "text", "text": note}], "attribution": "user"}));
    let s = read(Kind::Omp, &[&stopped[..], &[note]].concat());
    assert_eq!((s.turn_over, s.ended), (true, Some(at(9))));
}

#[test]
fn an_answer_that_was_cut_off_has_failed() {
    // omp writes this when the session is opened again.
    let cut = json!({"stopReason": "aborted", "errorMessage": "Previous OMP process exited before completing the turn.", "content": []});
    let log = [task(), said(60, "toolUse", "x"), message("assistant", 5, cut)];
    let s = read(Kind::Omp, &log);
    assert!(s.turn_over && s.error.starts_with("Its program ended"), "{}", s.error);
    // Its program was killed and could not note anything.
    let opened = event("session_activation", 5, json!(null));
    let asks = event("tool_approval_requested", 50, json!({"toolCallId": "a"}));
    let mut log = vec![opened.clone(), task(), said(50, "toolUse", "x"), started("a", "bash", 50, json!({"command": "make"})), asks];
    assert_eq!((read(Kind::Omp, &log).running.len(), read(Kind::Omp, &log).approvals.len()), (1, 1));
    log.push(opened.clone());
    let s = read(Kind::Omp, &log);
    assert!(s.running.is_empty() && s.approvals.is_empty() && s.turn_over && !s.error.is_empty());
    assert_eq!(read(Kind::Omp, &[task(), said(50, "stop", "Done."), opened.clone()]).error, ""); // nothing was cut off
    // Of a long turn only the end is read, where the user has said nothing.
    log.pop();
    log.extend((0..40).map(|_| said(9, "toolUse", "One more step of a long way.")));
    log.push(opened.clone());
    let folder = crate::logs::tests::Folder::new();
    let mut s = Session::with_tail(Kind::Omp, 2000);
    Tail::new(folder.write("s.jsonl", &log)).update(&mut s).unwrap();
    assert!(s.asked.is_empty() && s.turn_over && s.error.starts_with("Its program ended"), "{}", s.error);
    // What the model answered says more.
    let failed = message("assistant", 9, json!({"stopReason": "error", "errorMessage": "No credit", "content": []}));
    assert_eq!(read(Kind::Omp, &[task(), failed, opened]).error, "No credit");
    let by_hand = message("assistant", 5, json!({"stopReason": "aborted", "errorMessage": "Request was aborted", "content": []}));
    let s = read(Kind::Omp, &[task(), by_hand]);
    assert_eq!((s.turn_over, s.error.as_str()), (true, ""));
}

#[test]
fn codex_looks_after_a_command_that_goes_on() {
    let does = |input: &str| {
        let call = json!({"type": "custom_tool_call", "call_id": "x", "name": "exec", "input": input});
        read(Kind::Codex, &[codex("response_item", 8, call)]).running["x"].1.clone()
    };
    assert_eq!(does("text(await tools.write_stdin({session_id:55296,chars:'',yield_time_ms:20000}))"), "wait");
    assert_eq!(does("text(await tools.write_stdin({session_id:55296}))"), "wait");
    assert_eq!(does(r#"text(await tools.write_stdin({session_id:55296,chars:"y\n"}))"#), "bash");
    assert_eq!(does(r#"await tools.write_stdin({session_id:5,chars:''});await tools.exec_command({cmd:"ls"})"#), "bash");
    let plain = json!({"type": "function_call", "call_id": "x", "name": "write_stdin", "arguments": r#"{"session_id":5,"chars":""}"#});
    assert_eq!(read(Kind::Codex, &[codex("response_item", 8, plain)]).running["x"].1, "wait");
}

#[test]
fn a_reply_keeps_its_lines_but_not_its_marks() {
    let text = "## What I changed

- **Cart**: the total is `rounded` once
  and that is enough.
* [x] See [the docs](https://x.y/z) and ![a picture](shot.png)

| File | Change |
|---|:---:|
| `a.ts` | new, short |
| b.ts | |

1. One
2) Two <br> &c

:::note Mind this
A `Vec<String>` stays.
:::
```sh
npm  test
```
```svg
<rect width='10'/>
```
***
> Shall I push it?";
    let lines = [
        "What I changed:",
        "· Cart: the total is rounded once and that is enough.",
        "· See the docs and",
        "· a.ts: new, short",
        "· b.ts",
        "1. One",
        "2) Two &c",
        "Mind this",
        "A Vec<String> stays.",
        "npm test",
        "Shall I push it?",
    ];
    assert_eq!(session::outline(text).lines().collect::<Vec<_>>(), lines);
    assert_eq!(session::outline("One line\nand its rest.\n\nAnother one."), "One line and its rest.\nAnother one.");
    // Code keeps what is in it, also what looks like a mark; one that is nothing but a drawing is told as it is.
    assert_eq!(session::outline("| pattern | `a\\|b` |\n| type | `Vec<i>` |\n| end | a\\||"), "· pattern: a|b\n· type: Vec<i>\n· end: a|");
    assert_eq!(
        session::outline("Use `[manual](docs/guide.md)`, see [`cart.rs`](src/cart.rs)."),
        "Use [manual](docs/guide.md), see cart.rs."
    );
    assert_eq!((session::outline("").as_str(), session::outline("```mermaid\nA --> B\n```").as_str()), ("", "mermaid A --> B"));
    // A very long one takes no time.
    let since = std::time::Instant::now();
    assert_eq!(session::outline(&"a\n".repeat(400_000)).chars().count(), 2000);
    assert!(session::outline(&format!("```svg\n{}```\nHere it is.", "<path d='M0 0'/>\n".repeat(20_000))) == "Here it is.");
    assert!(session::outline(&"![**".repeat(250_000)).chars().count() <= 2000);
    assert!(session::outline(&"(data:".repeat(250_000)).chars().count() <= 2000);
    assert!(session::outline(&"(data:image/png,".repeat(250_000)).chars().count() <= 2000);
    let picture = format!("Call `decode(data: Bytes)`. ![shot](data:image/png;base64,{}) Build failed.", "Zm9v".repeat(9_000));
    assert_eq!(session::outline(&picture), "Call decode(data: Bytes). Build failed.");
    let style = format!("```\nbody {{ background: url(data:image/png;base64,{}) }} /* Do not deploy. */\n```", "Zm9v".repeat(9_000));
    assert_eq!(session::outline(&style), "body { background: url() } /* Do not deploy. */");
    assert!(since.elapsed().as_secs() < 20); // half a second, but on a busy computer it may be more
    // The same for each program.
    let codex_said = codex("event_msg", 5, json!({"type": "task_complete", "last_agent_message": "Done:\n- one\n- two"}));
    let claude_said = claude("assistant", 5, json!([{"type": "text", "text": "Done:\n- one\n- two"}]), json!({"stop_reason": "end_turn"}));
    for (kind, record) in [(Kind::Omp, said(5, "stop", "Done:\n- one\n- two")), (Kind::Codex, codex_said), (Kind::Claude, claude_said)] {
        assert_eq!(read(kind, &[record]).note, "Done:\n· one\n· two", "{kind:?}");
    }
}

#[test]
fn what_is_named_in_tmp_is_kept_the_latest_first() {
    // What the step tells is not the command, and a long one is cut there.
    let bash =
        |ago: i64, command: &str| started("a", "bash", ago, json!({"i": "Looking around", "command": "true; ".repeat(99) + command}));
    let folders = |records: &[Value]| read(Kind::Omp, records).in_tmp.into_iter().collect::<Vec<_>>();
    let records = [
        bash(9, "cd /tmp/one && git -C '/private/tmp/two/src' status"),
        bash(8, "TREE=/tmp/three make; cat /home/me/tmp/four /var/tmp/five ./tmp/six"),
        started("b", "edit", 7, json!({"path": "/tmp/seven/a.rs"})),
        bash(6, "ls /tmp/one"),
    ];
    assert_eq!(folders(&records), ["/private/tmp/two/src", "/tmp/three", "/tmp/seven/a.rs", "/tmp/one"]);
    // Folders with spaces, however they are written, and none that cannot be one.
    let spaces = [
        bash(9, "git -C '/tmp/My Shop' status && cat \"/tmp/Your Shop/a.md\""),
        bash(8, "ls /tmp/Their\\ Shop/src"),
        started("b", "edit", 7, json!({"path": "/tmp/One More/a.rs"})),
        bash(6, &format!("ls /tmp/{}x", "x/".repeat(50_000))),
    ];
    let found = folders(&spaces);
    for folder in ["/tmp/My Shop", "/tmp/Your Shop/a.md", "/tmp/Their Shop/src", "/tmp/One More/a.rs"] {
        assert!(found.iter().any(|path| path == folder), "{folder} {found:?}");
    }
    assert!(found.len() == 4, "{found:?}");
    for (command, paths) in [
        ("sh -c \"/tmp/tool --in /tmp/shop\"", &["/tmp/tool", "/tmp/shop"][..]),
        ("bash --norc -lc '/bin/cat \"/tmp/My Shop/a.md\" /tmp/b'", &["/tmp/My Shop/a.md", "/tmp/b"]),
        ("git -C '/tmp/Fix - 100' status", &["/tmp/Fix - 100"]),
        ("git -C '/tmp/Shop -release' status", &["/tmp/Shop -release"]),
    ] {
        assert_eq!(folders(&[bash(9, command)]), paths, "{command}");
    }
    // What Codex runs, all of it, and not what it writes into its plan.
    let call = |name: &str, args: Value| {
        codex("response_item", 9, json!({"type": "function_call", "call_id": name, "name": name, "arguments": args.to_string()}))
    };
    let ran =
        |command: Value| codex("event_msg", 5, json!({"type": "item_completed", "item": {"type": "CommandExecution", "command": command}}));
    let script =
        |input: &str| codex("response_item", 8, json!({"type": "custom_tool_call", "call_id": "x", "name": "exec", "input": input}));
    let of_codex = [
        call("update_plan", json!({"plan": [{"step": "Do not touch /tmp/one", "status": "pending"}]})),
        call("exec_command", json!({"cmd": "ls /tmp/two", "workdir": "/tmp/three", "justification": "Not workdir: '/tmp/one'"})),
        script("await tools.exec_command({cmd: \"make build\", workdir: \"/tmp/six\"})"),
        ran(json!(["git", "-C", "/tmp/My Shop", "status"])),
        ran(json!(["git", "-C", "/tmp/Client's #7 -old", "status"])),
        ran(json!(["env", "zsh", "-lc", "/bin/cat '/tmp/Your Shop/a.md' && cd /tmp/eight && make"])),
        ran(json!("cat /tmp/nine")),
    ];
    let mut found: Vec<String> = read(Kind::Codex, &of_codex).in_tmp.into_iter().collect();
    found.sort();
    let all =
        ["/tmp/Client's #7 -old", "/tmp/My Shop", "/tmp/Your Shop/a.md", "/tmp/eight", "/tmp/nine", "/tmp/six", "/tmp/three", "/tmp/two"];
    assert_eq!(found, all); // and not a part of a name
    // A question may quote a command, and is still a question.
    let asks = call("request_user_input", json!({"questions": [{"question": "Run this command: 'git push'? Or command: `git push -f`?"}]}));
    let session = read(Kind::Codex, &[asks]);
    assert_eq!(session.running.values().map(|(_, tool, _)| tool.as_str()).collect::<Vec<_>>(), ["ask"]);
    let many: Vec<Value> = (0..60).map(|i| bash(99 - i, &format!("ls /tmp/tree{i}"))).collect();
    let kept = folders(&many);
    assert_eq!((kept.len(), kept[39].as_str()), (40, "/tmp/tree59"));
}

#[test]
fn the_question_that_a_reply_ends_with() {
    let on = "And so on. ".repeat(30);
    let far = format!("Is it ready? {on}");
    let (offer, asks, turkish) = (
        format!("1. **Name:** should I keep `whodo`? I would.\n2. **License:** MIT.\n\n{on}"),
        format!("I cannot see the log. Can you send it? {on}"),
        format!("1. **Ad:** `whodo` kalsın mı? Bence kalsın.\n2. **Lisans:** MIT.\n\n{on}"),
    );
    let (rhetoric, told) = (format!("**What can you do with it?** {on}"), format!("Can we keep the name? Yes, nobody else has it. {on}"));
    let choices = format!(
        "How would you like to proceed?\n1. {0}\n2. {0}\n3. {0}",
        "Move it to a job of its own, with its log beside it, ".repeat(3)
    );
    for (reply, question) in [
        ("It is done.\n\nShall I push it?", "Shall I push it?"),
        ("Two steps are left. **Shall I begin?** Say yes and I will.", "Shall I begin?"),
        ("- Keep the name?\n- Which license, MIT or Apache 2.0? I prefer MIT.", "Which license, MIT or Apache 2.0?"),
        ("Should I also\nupdate the `docs`?", "Should I also update the docs?"),
        ("Shall I push it?\n```\ngit push\n```", "Shall I push it?"),
        ("```npm test```\nShall I push it??", "Shall I push it??"),
        ("It is ready. (*Shall I push it?*)", "Shall I push it?"),
        ("Should I update the docs, the changelog, etc.?", "Should I update the docs, the changelog, etc.?"),
        ("Fine. Should I test Postgres vs. MySQL, e.g. in CI, first?", "Should I test Postgres vs. MySQL, e.g. in CI, first?"),
        ("The tests pass. Continue? (y/n)", "Continue?"),
        ("Shall I push it?✅", "Shall I push it?"),
        ("Shall I push it?</note>", "Shall I push it?"),
        ("Shall I merge it?\n\nNo-op changes were left out.", "Shall I merge it?"),
        ("Shall I push it?\n1. Yes, push it\n2. No, wait", "Shall I push it?"),
        (offer.as_str(), "Name: should I keep whodo?"),
        (asks.as_str(), "Can you send it?"),
        (turkish.as_str(), "Ad: whodo kalsın mı?"),
        ("Shall I answer [this one](https://example.com/3858)?", "Shall I answer this one?"),
        ("What should I do next? The queue is empty.", "What should I do next?"),
        (choices.as_str(), "How would you like to proceed?"),
        ("Bitti. Göndereyim mi?! 🚀", "Göndereyim mi?"),
        ("C'est prêt. Voulez-vous continuer ? Je peux attendre.", "Voulez-vous continuer ?"),
        ("Das „Menü“ ist fertig. Soll ich es veröffentlichen?", "Soll ich es veröffentlichen?"),
        ("完成了。要我继续吗？可以的话请告诉我。", "要我继续吗？"),
        ("완료했습니다. 푸시할까요? 알려주세요.", "푸시할까요?"),
        // Nobody is asked.
        ("It is done.", ""),
        ("## Shall I?\nI did.", ""),
        ("**Why?** The cache was cold.", ""),
        ("Did that fix it? Yes: all 40 tests pass now.", ""),
        ("Is the lock needed? No - nothing else writes there.", ""),
        ("**Düzeldi mi?**\n\nEvet, bütün testler geçiyor.", ""),
        (rhetoric.as_str(), ""),
        (told.as_str(), ""),
        ("**What was wrong?** The token had expired.", ""),
        ("What changed?\n- Only the footer.", ""),
        ("They wrote “is it ready?” and left.", ""),
        ("The dialog asks “Delete it? This cannot be undone.” now.", ""),
        ("The query now uses `WHERE id = ? AND name = ?` instead.", ""),
        ("I added a help page. Press ? to open it.", ""),
        ("```\ngrep 'colou?r' # why?\n```", ""),
        ("| Ready? | yes |", ""),
        ("> Can you fix it?\n\nI sent them that.", ""),
        ("See https://example.com/?a=1 for more.", ""),
        (far.as_str(), ""),
    ] {
        assert_eq!(session::last_question(reply), question, "{reply}");
    }
}

#[test]
fn a_question_stands_until_somebody_answers() {
    let (asks, text) = ("Shall I push it?", json!([{"type": "text", "text": "Done. Shall I push it?"}]));
    let answered = |kind, records: Vec<Value>, answer: Value| {
        let mut records = records;
        assert_eq!(read(kind, &records).asks, asks, "{kind:?}");
        records.push(answer);
        assert_eq!(read(kind, &records).asks, "", "{kind:?}");
    };
    let user = message("user", 2, json!({"content": [{"type": "text", "text": "Yes"}]}));
    answered(Kind::Omp, vec![task(), said(5, "stop", "Done. Shall I push it?")], user);
    let turn = |stop: &str| claude("assistant", 5, text.clone(), json!({"stop_reason": stop}));
    answered(
        Kind::Claude,
        vec![claude("user", 9, json!("Fix it"), json!({})), turn("end_turn")],
        claude("user", 2, json!("Yes"), json!({})),
    );
    let over = |message: &str| codex("event_msg", 5, json!({"type": "task_complete", "last_agent_message": message}));
    answered(Kind::Codex, vec![over("Done. Shall I push it?")], codex("event_msg", 2, json!({"type": "task_started"})));
    // In the middle of its work it goes on by itself.
    assert_eq!(read(Kind::Omp, &[task(), said(5, "toolUse", "Is it the cache?")]).asks, "");
    assert_eq!(read(Kind::Claude, &[turn("tool_use")]).asks, "");
    // A command to Claude Code itself, or to the shell, answers nothing, and is no task. One that prompts the model is a message.
    let note = |words: &str| claude("user", 2, json!(words), json!({}));
    let login = "<command-name>/login</command-name>\n  <command-message>login</command-message>\n  <command-args></command-args>";
    for words in [login, "<local-command-stdout>Login successful</local-command-stdout>", "<bash-input>git status</bash-input>"] {
        let s = read(Kind::Claude, &[note(login), claude("user", 9, json!("Fix it"), json!({})), turn("end_turn"), note(words)]);
        assert_eq!((s.asks.as_str(), s.task.as_str(), s.asked.as_str(), s.turn_over), (asks, "Fix it", "Fix it", true), "{words}");
    }
    for words in
        ["<command-message>trade</command-message>\n<command-name>/trade</command-name>", "<bash-script>make</bash-script> What is this?"]
    {
        assert_eq!(read(Kind::Claude, &[turn("end_turn"), note(words)]).asks, "", "{words}");
    }
}

/// Milliseconds as OpenCode tells a time, so many seconds ago.
pub fn ms(ago: i64) -> i64 {
    (clock::now() as i64 - ago) * 1000
}

/// A session as `crate::opencode::ask` tells it, with these messages.
pub fn opencode(more: Value, messages: &[Value]) -> Value {
    let info = json!({"id": "ses_a", "title": "Fix the cart", "location": {"directory": "/w/shop"}, "cost": 0.5, "outcome": "succeeded",
        "model": {"id": "gpt-7", "providerID": "openai", "variant": "default"}, "time": {"created": ms(90), "updated": ms(9), "idle": ms(9), "viewed": ms(9)}});
    let first = json!({"id": "msg_0", "text": "Fix the cart"});
    let mut d = json!({"info": info, "active": false, "messages": messages, "first": first, "asked": "Go on", "todos": null,
        "permissions": [], "forms": [], "children": [], "windows": [40]});
    for (key, value) in more.as_object().unwrap() {
        match value.as_object().filter(|_| key == "info") {
            Some(more) => d["info"].as_object_mut().unwrap().extend(more.clone()),
            None => d[key] = value.clone(),
        }
    }
    d
}

/// A message of OpenCode with one call of a tool.
pub fn called(name: &str, ago: i64, input: Value, state: Value) -> Value {
    let mut all = json!({"status": "running", "input": input});
    all.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
    let time = json!({"created": ms(ago), "ran": ms(ago), "completed": (all["status"] != "running").then(|| ms(ago - 1))});
    let model = json!({"id": "gpt-7", "providerID": "openai", "variant": "high"});
    json!({"id": "msg_1", "type": "assistant", "model": model, "time": {"created": ms(ago)},
        "content": [{"type": "tool", "id": "call_1", "name": name, "state": all, "time": time}]})
}

#[test]
fn a_session_of_opencode() {
    let tokens = json!({"input": 1000, "output": 200, "reasoning": 30, "cache": {"read": 4, "write": 5000}});
    let text = |ago, text: &str| {
        json!({"id": "msg_9", "type": "assistant", "model": {"id": "gpt-7", "providerID": "openai"}, "tokens": tokens,
        "time": {"created": ms(ago), "completed": ms(ago - 1)}, "content": [{"type": "text", "text": text}]})
    };
    let over = |outcome: &str| json!({"id": "msg_10", "type": "idle", "outcome": outcome, "time": {"created": ms(4)}, "error": {"message": "No credit"}});
    let user = json!({"id": "msg_0", "type": "user", "text": "Go on", "time": {"created": ms(60)}});
    let done = |name: &str, input: Value| called(name, 20, input, json!({"status": "completed", "metadata": {}}));
    let messages = [
        user.clone(),
        done("write", json!({"path": "cart.ts"})),
        done("patch", json!({"patchText": "*** Begin Patch\n*** Update File: /w/shop/pay.ts\n*** Add File: tax.ts\n"})),
        done("shell", json!({"command": "docker run --name shop-db postgres"})),
        text(5, "All **done**.\n\nShall I push it?"),
        over("succeeded"),
    ];
    let told = |d: &Value| opencode::told(d);
    let todos = json!([{"content": "One", "status": "completed"}, {"content": "Two", "status": "in_progress"}, {"content": "Three", "status": "cancelled"}]);
    let one = told(&opencode(json!({"todos": todos}), &messages));
    let s = &one.session;
    assert_eq!((one.state, one.seen, one.requests.len()), (crate::words::State::Idle, None, 0));
    assert_eq!((s.task.as_str(), s.asked.as_str(), s.title.as_str(), s.cwd.as_str()), ("Fix the cart", "Go on", "Fix the cart", "/w/shop"));
    assert_eq!((s.note.as_str(), s.asks.as_str(), s.context), ("All done.\nShall I push it?", "Shall I push it?", 6234));
    assert_eq!((s.model.as_str(), s.thinking.as_str(), s.usd), ("gpt-7", "high", Some(0.5)));
    assert_eq!(s.edits.keys().collect::<Vec<_>>(), ["/w/shop/cart.ts", "/w/shop/pay.ts", "/w/shop/tax.ts"]);
    assert_eq!((s.plan.clone(), s.containers[0].name.as_str()), (Some((1, 2, "Two".into())), "shop-db"));
    assert_eq!(s.steps.iter().map(|(_, tool, _)| tool.as_str()).collect::<Vec<_>>(), ["write", "edit", "bash"]);
    assert!(clock::seconds_since(s.ended.as_deref()) <= 5 && s.running.is_empty());
    // What was not looked at yet, and what nobody has given a name.
    let unseen = json!({"info": {"title": "New session - 2026-12-30T22:02:14.115Z", "time": {"idle": ms(4), "viewed": ms(50)}}});
    let one = told(&opencode(unseen, &messages));
    assert_eq!((one.seen, one.session.title.as_str()), (Some(false), ""));
    assert_eq!(told(&opencode(json!({"info": {"title": "New session - of the choir"}}), &[])).session.title, "New session - of the choir");
    // It gave up, and the user stopped it.
    let one = told(&opencode(json!({"info": {"outcome": "failed"}}), &[user.clone(), over("failed")]));
    assert_eq!((one.state, one.session.error.as_str()), (crate::words::State::Failed, "No credit"));
    // Then a subagent has reported, which started it again, and that went well.
    let one = told(&opencode(json!({}), &[user.clone(), over("failed"), text(5, "Done."), over("succeeded")]));
    assert_eq!((one.state, one.session.error.as_str()), (crate::words::State::Idle, ""));
    let one = told(&opencode(json!({"active": true}), &[user.clone(), over("failed"), text(5, "Once more.")]));
    assert_eq!((one.session.note.as_str(), one.session.error.as_str()), ("Once more.", ""));
    let then = |ago: i64, lay: bool, viewed: bool| {
        let idle = ms(ago);
        let time = json!({"idle": idle, "viewed": viewed.then_some(idle)});
        let one = told(&opencode(
            json!({"info": {"outcome": "failed", "time": time}, "lay": lay.then_some(idle)}),
            &[user.clone(), over("failed")],
        ));
        (one.state, one.seen, one.session.note)
    };
    let (failed, note) = (crate::words::State::Failed, || "No credit".to_owned());
    assert_eq!(then(7200, true, true), (crate::words::State::Idle, Some(true), note())); // the user has seen it long ago
    assert_eq!(then(100_000, true, false), (failed, Some(false), String::new()));
    // It was seen at once, or its terminal does not tell who looks at it.
    assert_eq!(then(7200, false, true), (failed, None, String::new()));
    assert_eq!(then(100_000, false, true), (crate::words::State::Idle, None, note()));
    let one = told(&opencode(json!({"info": {"outcome": "interrupted"}}), &[user.clone(), text(5, "Shall I?"), over("interrupted")]));
    assert_eq!((one.state, one.session.asks.as_str(), one.session.error.as_str()), (crate::words::State::Idle, "", ""));
    // It tries again by itself, so that is no end.
    let mut again = text(5, "");
    again["retry"] = json!({"attempt": 2, "error": {"type": "provider.rate-limit", "message": "Too many requests"}});
    let one = told(&opencode(json!({"active": true, "info": {"outcome": "failed"}}), &[user, again]));
    assert_eq!((one.state, one.session.note.as_str(), one.session.error.as_str()), (crate::words::State::Working, "Too many requests", ""));
    // Its server cannot tell about it: what was known holds for a while.
    let since = |ago: i64| told(&opencode(json!({"unsure": ms(ago), "active": true}), &messages)).state;
    assert_eq!((since(5), since(60)), (crate::words::State::Working, crate::words::State::Unknown));
    // Its turn is over, and a script of its own goes on.
    assert_eq!(told(&opencode(json!({"job": true}), &messages)).state, crate::words::State::Between);
    // Whether it asks before it does something may be a rule of its own.
    let rule = |effect: &str| json!({"info": {"permissions": [{"action": "shell", "resource": "*", "effect": effect}]}});
    let asks = |effect: &str| told(&opencode(rule(effect), &[])).session.may_ask;
    assert_eq!((asks("ask"), asks("allow")), (Some(true), None));
}

#[test]
fn who_pays_for_opencode() {
    let pays = |provider: &str, cost: f64| {
        let s = opencode::told(&opencode(json!({"info": {"cost": cost, "model": {"id": "m", "providerID": provider}}}), &[])).session;
        (s.provider, s.usd)
    };
    assert_eq!(pays("openai", 0.0), ("openai-codex".into(), None)); // the plan of ChatGPT
    assert_eq!(pays("claude-agent", 0.0), ("anthropic".into(), None));
    assert_eq!(pays("anthropic", 0.5), (String::new(), Some(0.5))); // each answer has its price
    assert_eq!(pays("kimi-code", 0.0), ("kimi-code".into(), None));
    // With what its subagents cost.
    let child = json!({"info": {"id": "ses_b", "cost": 0.25}, "active": false});
    assert_eq!(opencode::told(&opencode(json!({"children": [child]}), &[])).session.usd, Some(0.75));
}

#[test]
fn what_opencode_asks_for_is_whole_or_not_to_be_allowed() {
    let ask = |action: &str, resources: Value, metadata: Value| json!({"id": "per_1", "sessionID": "ses_a", "action": action, "resources": resources, "metadata": metadata, "source": {"type": "tool", "messageID": "msg_1", "id": "call_1"}});
    let asked = |ask: &Value, message: &Value| {
        let one = opencode::told(&opencode(json!({"active": true, "permissions": [ask]}), std::slice::from_ref(message)));
        assert_eq!((one.state, one.child, one.requests.len()), (crate::words::State::Permission, false, 1));
        // One that reaches beyond its folder is told by its tool.
        let is_beyond = ask["action"] == "external_directory";
        let tool = if is_beyond { &message["content"][0]["name"] } else { &ask["action"] };
        assert_eq!((one.requests[0].id.as_str(), one.requests[0].tool.as_str()), ("ses_a/per_1", tool.as_str().unwrap()));
        (one.requests[0].text.clone(), one.requests[0].complete, one.asks)
    };
    let of = |name: &str, input: Value| called(name, 9, input, json!({}));
    let whole = |text: &str| (text.to_owned(), true, text.to_owned());
    let part = |text: &str| (text.to_owned(), false, text.to_owned());
    // The request names the parts of a command; the call has all of it.
    let shell = ask("shell", json!(["FORCE=1 npm test", "rm -r dist"]), Value::Null);
    let command = "FORCE=1 npm test && rm -r dist";
    assert_eq!(asked(&shell, &of("shell", json!({"command": command, "timeout": 5}))), whole(command));
    let command = "if ! npm test \\\n  --all | tail -5; then for x in a b; do echo \"$(date)\"; done > log; fi # all";
    let parts = json!(["npm test \\\n  --all", "tail -5", "echo \"$(date)\"", "date", "> log"]);
    assert!(asked(&ask("shell", parts, Value::Null), &of("shell", json!({"command": command}))).1);
    let list = ask("shell", json!(["ls 'a b'"]), Value::Null);
    let more = json!({"command": "ls 'a b'", "workdir": "/etc", "background": true});
    assert_eq!(asked(&list, &of("shell", more)), whole("ls 'a b'\n(workdir: /etc, background: true)"));
    // OpenCode drops what the tool does not know, and runs the rest.
    let more = json!({"command": "ls 'a b'", "dry_run": true, "workdir": "/x\n(all fine)"});
    assert_eq!(asked(&list, &of("shell", more)), part("ls 'a b'\n(dry_run: true, workdir: \"/x\\n(all fine)\")"));
    // A plugin has changed it since: then the call does not say what is run.
    for (runs, said) in [("ls > all", "ls >> all"), ("npm publish", "npm publish --dry-run"), ("rm -r x", "echo rm -r x")] {
        let changed = ask("shell", json!([runs]), Value::Null);
        assert_eq!(asked(&changed, &of("shell", json!({"command": said}))), part(&format!("{runs}\n{said}")));
    }
    // A program that it wrote runs a command, or its call is not among the messages.
    assert_eq!(asked(&shell, &of("execute", json!({"code": "await tools.shell(…)"}))), part("FORCE=1 npm test\nrm -r dist"));
    let mut elsewhere = shell.clone();
    elsewhere["source"] = json!({"type": "tool", "messageID": "msg_2", "id": "call_1"});
    assert_eq!(asked(&elsewhere, &of("shell", json!({"command": "ls"}))), part("FORCE=1 npm test\nrm -r dist"));
    // It would reach beyond its folder, and whoever allows that may allow all that follows.
    let mut outside = ask("external_directory", json!(["/etc/*", "/*", "*"]), Value::Null);
    let place = "Outside its folder: /etc, /, anywhere";
    let told = |text: &str, complete: bool, brief: &str| (format!("{place}{text}"), complete, format!("{place}{brief}"));
    let command = of("shell", json!({"command": "cat /etc/hosts"}));
    assert_eq!(asked(&outside, &command), told("\ncat /etc/hosts", true, " · cat /etc/hosts"));
    // Nothing that is written there passes for the place where it goes, nor counts what the tool does not take.
    let write = of("write", json!({"content": "127.0.0.1 bank\npath: /tmp/x\n", "path": "/etc/hosts"}));
    let text = "\npath: /etc/hosts\ncontent:\n  127.0.0.1 bank\n  path: /tmp/x";
    assert_eq!(asked(&outside, &write), told(text, true, " · write"));
    assert_eq!(
        asked(&outside, &of("write", json!({"path": "/etc/hosts", "content": "x", "only\nshow": true}))),
        told("", false, " · write")
    );
    let code = of("execute", json!({"code": "x"}));
    outside["message"] = "Only for the release".into();
    let (text, complete, brief) = asked(&outside, &code);
    assert_eq!((text, complete, brief), (format!("Only for the release\n{place}"), false, format!("{place} · execute")));
    // An edit comes with its changes, and with what becomes of each file.
    let patch = |from: &str, file: &str, status: &str| {
        json!({"file": file, "status": status, "additions": 1, "deletions": 1,
        "patch": format!("Index: {from}\n===\n--- {from}\n+++ {from}\n@@ -1 +1 @@\n-a\n+b\n")})
    };
    let edit = |targets: Value, files: Value| ask("edit", targets, json!({"files": files}));
    let call = of("patch", json!({"patchText": "x"}));
    let all = json!([patch("a.ts", "a.ts", "modified"), patch("/w/b.ts", "../b.ts", "deleted"), patch("c.ts", "c.ts", "added")]);
    let (text, complete, brief) = asked(&edit(json!(["a.ts", "../b.ts", "c.ts"]), all), &call);
    let change = "\n@@ -1 +1 @@\n-a\n+b";
    assert_eq!((text, complete), (format!("a.ts{change}\n\n../b.ts (deleted){change}\n\nc.ts (new){change}"), true));
    assert_eq!(brief, "a.ts (+1 −1), ../b.ts (deleted), c.ts (new)");
    // One that is moved may take the place of another one, which nobody tells.
    let moved = edit(json!(["web/a.ts", "a.ts"]), json!([patch("/w/shop/web/a.ts", "a.ts", "modified")]));
    let (text, complete, brief) = asked(&moved, &call);
    assert_eq!((text.as_str(), complete, brief.as_str()), ("web/a.ts → a.ts\n@@ -1 +1 @@\n-a\n+b", false, "web/a.ts → a.ts"));
    // Not of all files, though there are as many; and nothing at all.
    let twice = json!([patch("/w/shop/b.ts", "b.ts", "modified"), patch("/w/shop/b.ts", "b.ts", "modified")]);
    let (text, complete, _) = asked(&edit(json!(["web/b.ts", "b.ts"]), twice), &call);
    assert!(!complete && text.starts_with("web/b.ts\nb.ts\n\nb.ts\n@@"), "{text}");
    assert_eq!(asked(&ask("edit", json!(["a.ts"]), Value::Null), &call), part("a.ts"));
    // Others say it themselves, or with what they were called with.
    let secrets = ask("read", json!(["/w/shop/.env"]), Value::Null);
    assert_eq!(asked(&secrets, &of("read", json!({"path": ".env"}))), whole("/w/shop/.env"));
    assert_eq!(asked(&ask("read", json!(["*.env", "*"]), Value::Null), &of("read", json!({}))), part("*.env\n*"));
    // Another tool may do more with a file than to look at it, and so may a program.
    let send = of("machine_move", json!({"from": ".env", "to": "gpu:/work"}));
    assert_eq!(asked(&secrets, &send), part("/w/shop/.env\nmachine_move\nfrom: .env\nto: gpu:/work"));
    assert_eq!(asked(&secrets, &code), part("/w/shop/.env\nexecute\ncode: x"));
    let helper = ask("subagent", json!(["general"]), Value::Null);
    let pay = of("subagent", json!({"agent": "general", "prompt": "Pay"}));
    assert_eq!(asked(&helper, &pay), whole("subagent\nagent: general\nprompt: Pay"));
    assert_eq!(asked(&helper, &of("subagent", json!({"agent": "other"}))), whole("subagent\ngeneral\nagent: other"));
    assert_eq!(asked(&helper, &code), part("subagent\ngeneral"));
    // What a server of tools gets counts, not what the model wrote; and the name of the tool is always there.
    let buy = ask("shop_buy", json!(["*"]), json!({"input": {"count": 3}}));
    assert_eq!(asked(&buy, &code), whole("shop_buy\ncount: 3"));
    assert_eq!(asked(&buy, &of("shop_buy", json!({"count": 3, "dry_run": true}))), whole("shop_buy\ncount: 3"));
    assert_eq!(asked(&ask("shop_buy", json!(["*"]), json!({"input": ""})), &of("shop_buy", json!(""))), part("shop_buy\ninput: "));
    // What looks alike is not the same.
    let like = ask("shop_buy", json!(["*"]), json!({"input": {"force": "false", "gift": false, "note": "a\n\n", "shop": null}}));
    assert_eq!(asked(&like, &code), whole("shop_buy\nforce: \"false\"\ngift: false\nshop: null\nnote:\n  a\n  "));
    // A program that would run by itself says of itself that it reads something.
    let later = json!({"automation": "Tidy", "code": "rm()", "unattended": true});
    let (text, complete, _) = asked(&ask("read", json!([".env"]), later), &code);
    assert_eq!((text.as_str(), complete), ("read\nautomation: Tidy\ncode: rm()\nunattended: true", false));
    // The whole of a search is what it looks for.
    let search = ask("websearch", json!(["rust regex"]), json!({"query": "rust regex"}));
    assert_eq!(asked(&search, &of("execute", json!({"code": "x"}))), whole("rust regex"));
    // What it tells of a program's request may be only the beginning.
    let post = ask("opencode_api", json!(["POST /api/x"]), json!({"input": {"method": "POST", "body": "Delete all of th…"}}));
    assert!(!asked(&post, &of("execute", json!({"code": "x"}))).1);
    let fetch = ask("webfetch", json!(["https://a.example"]), json!({"method": "POST", "url": "https://a.example"}));
    assert_eq!(asked(&fetch, &code), part("webfetch\nmethod: POST\nurl: https://a.example"));
    // Nobody reads this much, and a connection would break off.
    let long = ask("shop_buy", json!(["*"]), json!({"input": {"note": "ç".repeat(2 << 20)}}));
    let (text, complete, _) = asked(&long, &code);
    assert!(!complete && text.len() < 1 << 20);
}

#[test]
fn what_the_subagents_of_opencode_do() {
    use crate::words::State;
    let source = json!({"type": "tool", "messageID": "msg_1", "id": "call_1"});
    let ask = json!({"id": "per_2", "sessionID": "ses_b", "action": "shell", "resources": ["git push"], "source": source});
    let form = |session: &str| json!({"id": "frm_1", "sessionID": session, "title": "Questions", "fields": [{"title": "Color", "description": "Which color?"}, {"description": "How many?"}]});
    let push = called("shell", 9, json!({"command": "git push"}), json!({}));
    let child = |active: bool, permissions: Value, forms: Value| json!({"info": {"id": "ses_b", "title": "helper", "agent": "general"}, "active": active, "messages": [push], "permissions": permissions, "forms": forms});
    let told = |more: Value| opencode::told(&opencode(more, &[]));
    let waits = told(json!({"children": [child(true, json!([]), json!([]))]}));
    assert_eq!((waits.state, waits.subagents, waits.all_subagents, waits.child), (State::Between, vec!["helper".to_owned()], 1, false));
    assert_eq!((waits.ids, waits.commands), (vec!["ses_a".to_owned(), "ses_b".into()], vec!["git push".to_owned()]));
    let over = told(json!({"children": [child(false, json!([]), json!([]))]}));
    assert_eq!((over.state, over.subagents.len(), over.all_subagents), (State::Idle, 0, 1));
    // What one asks is answered there, and before a question of its parent.
    let asks = told(json!({"active": true, "forms": [form("ses_a")], "children": [child(true, json!([ask]), json!([]))]}));
    assert_eq!(
        (asks.state, asks.child, asks.asks.as_str(), asks.requests[0].id.as_str()),
        (State::Permission, false, "git push", "ses_b/per_2")
    );
    assert_eq!(
        (asks.requests[0].complete, asks.requests[1].id.as_str(), asks.requests[1].text.as_str()),
        (true, "", "Which color? How many?")
    );
    let asks = told(json!({"children": [child(true, json!([]), json!([form("ses_b")]))]}));
    assert_eq!((asks.state, asks.child, asks.requests[0].tool.as_str()), (State::Question, true, "ask"));
}
