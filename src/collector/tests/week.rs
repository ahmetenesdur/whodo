//! Weeks with a Paseo that behaves as its own code says, somebody who does something now and then, and a whodo that looks every three
//! seconds, here or over a connection that comes and goes. Whatever happens, what it says has to be true. The same numbers lead to the
//! same weeks; `WEEKS=40 cargo test --release a_week` tries more of them.

use super::*;
use std::collections::BTreeMap;

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick(&mut self, some: &[String]) -> Option<String> {
        (!some.is_empty()).then(|| some[self.below(some.len())].clone())
    }
}

/// An agent of Paseo. Those with an odd number are of Claude Code, the others of omp.
#[derive(Clone, Default)]
struct One {
    /// As Paseo calls it: running, idle, error or closed.
    life: &'static str,
    /// Why somebody should look at it, and since when.
    news: Option<(&'static str, f64)>,
    last: f64,
    ended: Option<f64>,
    /// When Paseo started its program.
    opened: f64,
    parent: Option<String>,
    /// Pull requests that it watches.
    watches: i64,
    /// Claude Code: a subagent of its works in the background.
    below: bool,
    archived: bool,
    /// It was at work, or waited for somebody, when Paseo ended.
    broken: bool,
    /// The process of the terminal in which the user goes on with it, and what it does there: running, asks or idle.
    terminal: Option<(i32, &'static str)>,
    /// The user has gone on with it there, and knows what Paseo calls unread.
    known: bool,
    /// It has ended with a question.
    asks: bool,
}

struct Week {
    p: WithPaseo,
    db: Option<rusqlite::Connection>,
    all: BTreeMap<String, One>,
    count: i32,
    /// The process of Paseo while it runs, and when that began.
    daemon: i32,
    up: bool,
    since: f64,
    /// Until when `paseo ls` fails.
    silent: f64,
    /// Whether the connection is lost.
    away: bool,
    /// Who was cut off since the last check, and whether that was in its terminal; and whom whodo has told.
    cut: Vec<(String, bool)>,
    told: Vec<String>,
    seen: HashSet<String>,
    story: Vec<String>,
}

impl Drop for Week {
    fn drop(&mut self) {
        clock::LATER.set(0.0); // the next test may run in the same thread
    }
}

fn number(id: &str) -> i32 {
    id[1..].parse().unwrap()
}

fn is_claude(id: &str) -> bool {
    number(id) % 2 == 1
}

fn session(id: &str) -> String {
    format!("01a2b3a6-fe7e-727d-8b76-{:0>12}", number(id))
}

fn log_of(id: &str) -> String {
    if is_claude(id) {
        format!(".claude/projects/-w-shop/{}.jsonl", session(id))
    } else {
        format!(".omp/agent/sessions/-shop/2026_{}.jsonl", session(id))
    }
}

fn log_below(id: &str) -> String {
    format!(".claude/projects/-w-shop/{}/subagents/agent-1.jsonl", session(id))
}

fn stamp(at: f64) -> String {
    clock::stamp_of(at as i64) + ".000Z"
}

impl Week {
    fn new() -> Week {
        clock::LATER.set(0.0);
        let mut p = WithPaseo::new();
        p.0.collector.folders.claude = p.0.folder.0.join(".claude");
        fs::remove_dir_all(p.0.folder.0.join(".omp/agent")).unwrap();
        let db = Some(paseo_db(&p.0, &[], 0));
        let (all, silent, since) = (BTreeMap::new(), 0.0, clock::now());
        let (cut, told, seen, story) = Default::default();
        Week { p, db, all, count: 0, daemon: 91, up: true, since, silent, away: false, cut, told, seen, story }
    }

    fn one(&mut self, id: &str) -> &mut One {
        self.all.get_mut(id).unwrap()
    }

    fn who(&self, is: impl Fn(&str, &One) -> bool) -> Vec<String> {
        self.all.iter().filter(|(id, a)| !a.archived && is(id, a)).map(|(id, _)| id.clone()).collect()
    }

    fn note(&mut self, text: String) {
        self.story.push(format!("{:>8.0} s  {text}", clock::LATER.get()));
    }

    /// Children at work that it waits for.
    fn awaits(&self, id: &str) -> i64 {
        self.who(|_, a| a.parent.as_deref() == Some(id) && a.life == "running").len() as i64
    }

    fn at_work(&self) -> Vec<String> {
        self.who(|id, a| a.life == "running" || a.life == "idle" && a.terminal.is_none() && (self.awaits(id) > 0 || a.below))
    }

    // What the programs write.

    fn write(&self, path: &str, record: &Value) {
        self.p.0.folder.append(path, &crate::logs::tests::line(record));
    }

    fn says(&self, id: &str, is_over: bool, text: &str) {
        let content = json!([{"type": "text", "text": text}]);
        let record = if is_claude(id) {
            claude("assistant", 0, content, json!({"stop_reason": if is_over { "end_turn" } else { "tool_use" }}))
        } else {
            message("assistant", 0, json!({"stopReason": if is_over { "stop" } else { "toolUse" }, "content": content}))
        };
        self.write(&log_of(id), &record);
    }

    /// Every third one ends with a question.
    fn finishes(&mut self, id: &str) {
        let asks = number(id) % 3 == 0;
        self.says(id, true, if asks { "Done. Shall I push it?" } else { "Done." });
        self.one(id).asks = asks;
    }

    fn asked(&self, id: &str) {
        let words = json!([{"type": "text", "text": "Go on"}]);
        let record = if is_claude(id) { claude("user", 0, words, json!({})) } else { message("user", 0, json!({"content": words})) };
        self.write(&log_of(id), &record);
        self.says(id, false, "I look at it.");
    }

    fn notes(&self, id: &str, kind: &str, data: Value) {
        if !is_claude(id) {
            self.write(&log_of(id), &json!({"type": "custom", "customType": kind, "timestamp": at(0), "data": data}));
        }
    }

    fn breaks_off(&self, id: &str) {
        let record = if is_claude(id) {
            claude("user", 0, json!([{"type": "text", "text": "[Request interrupted by user]"}]), json!({}))
        } else {
            message("assistant", 0, json!({"stopReason": "aborted", "content": []}))
        };
        self.write(&log_of(id), &record);
    }

    // What Paseo does.

    /// Its records and lists.
    fn keeps(&self) {
        let Some(db) = &self.db else { return };
        let labels = |a: &One| a.parent.as_ref().map_or(json!({}), |parent| json!({"paseo.parent-agent-id": parent}));
        for (id, a) in &self.all {
            let (reason, told) = a.news.map_or((Value::Null, Value::Null), |(why, at)| (json!(why), json!(stamp(at))));
            let log = self.p.0.folder.0.join(log_of(id)).to_string_lossy().into_owned();
            let (provider, handle) = if is_claude(id) { ("claude", session(id)) } else { ("omp", log) };
            let archived = a.archived.then(|| stamp(a.last));
            let record = json!({
                "provider": provider, "lastStatus": a.life, "lastActivityAt": stamp(a.last), "labels": labels(a), "archivedAt": archived,
                "requiresAttention": a.news.is_some(), "attentionReason": reason, "attentionTimestamp": told,
                "persistence": {"nativeHandle": handle}, "runtimeInfo": {"sessionId": session(id)},
            });
            let row = rusqlite::params![id, a.life, archived, record.to_string()];
            db.execute("insert or replace into agents values (?1, ?2, ?3, ?4)", row).unwrap();
        }
        let listed = self.all.iter().filter(|(_, a)| !a.archived).map(|(id, a)| {
            let waits = self.awaits(id) + a.watches; // it does not count subagents
            json!({"id": id, "shortId": id, "status": a.life, "name": id, "cwd": "/w/shop", "updatedAt": stamp(a.last), "labels": labels(a),
                   "provider": if is_claude(id) { "claude/x" } else { "omp/x" }, "waitingOn": waits})
        });
        let watched = self.all.iter().flat_map(|(id, a)| (0..a.watches).map(move |_| json!({"watchers": [{"agentId": id}]})));
        self.p.0.folder.write(".paseo/change-request-watches.json", &[Value::Array(watched.collect())]);
        let is_silent = self.silent > clock::now();
        self.p.0.facts().listing = Some(if is_silent { Err("timeout") } else { Ok(listed.collect()) });
    }

    /// The processes, and what they tell.
    fn runs(&self) {
        let now = clock::now();
        let (mut procs, mut files, mut entries, mut variables) = (alone_there(), vec![], vec![], vec![]);
        if self.up {
            procs.push((80, proc("Paseo Supervisor", now - self.since)));
            procs.push((self.daemon, Proc { ppid: 80, ..proc("Paseo Daemon", now - self.since) }));
        }
        for id in self.who(|id, a| self.up && is_claude(id) && a.life != "closed") {
            procs.push((3000 + number(&id), Proc { ppid: self.daemon, ..proc("claude", now - self.since.max(self.all[&id].opened)) }));
            variables.push((3000 + number(&id), "PASEO_AGENT_ID", id));
        }
        for (id, (pid, does)) in self.all.iter().filter_map(|(id, a)| Some((id, a.terminal?))) {
            if is_claude(id) {
                procs.push((pid, proc("claude", 500.0)));
                let status = ["idle", "busy", "waiting"][usize::from(does == "running") + 2 * usize::from(does == "asks")];
                entries.push(json!({"pid": pid, "sessionId": session(id), "cwd": "/w/shop", "name": "shop", "kind": "interactive",
                                    "status": status, "waitingFor": if does == "asks" { "permission prompt" } else { "" }}));
            } else {
                procs.push((pid, proc("omp", 500.0)));
                files.push((pid, self.p.0.folder.0.join(log_of(id)).to_string_lossy().into_owned()));
            }
        }
        let mut facts = self.p.0.facts();
        (facts.procs, facts.files, facts.claude, facts.variables) = (procs, files, Some(entries), variables);
    }

    /// Time goes by. Paseo closes whoever has done nothing for an hour, unless a child of its has.
    fn later(&mut self, seconds: f64) {
        clock::LATER.set(clock::LATER.get() + seconds);
        let now = clock::now();
        if seconds > 60.0 {
            for id in self.who(|_, a| a.life == "running") {
                self.says(&id, false, "I am still at it.");
                self.one(&id).last = now;
            }
        }
        let rests = |a: &One| a.life != "running" && !a.below && now - a.last > 3600.0;
        for id in self.who(|_, a| self.up && matches!(a.life, "idle" | "error") && rests(a)) {
            if self.all.values().all(|a| a.parent.as_ref() != Some(&id) || rests(a)) {
                self.note(format!("Paseo closes {id}, which has done nothing for an hour"));
                self.one(&id).life = "closed";
                if self.all[&id].terminal.is_none() {
                    self.notes(&id, "session_exit", json!({"kind": "normal"}));
                }
            }
        }
    }

    /// `by_user`: somebody writes to it, and has read its news.
    fn starts(&mut self, id: &str, by_user: bool) {
        let now = clock::now();
        if self.all[id].life == "closed" {
            self.notes(id, "session_activation", json!({}));
            self.one(id).opened = now;
        }
        let a = self.one(id);
        if by_user || a.news.is_some_and(|(why, _)| why == "error") {
            a.news = None;
        }
        (a.life, a.last, a.broken, a.ended, a.known, a.asks) = ("running", now, false, None, false, false);
        if by_user {
            return self.asked(id);
        }
        let wakes = if is_claude(id) {
            claude("user", 0, json!("<task-notification><task-id>b1</task-id></task-notification>"), json!({}))
        } else {
            json!({"type": "custom_message", "customType": "async-notify", "timestamp": at(0)})
        };
        self.write(&log_of(id), &wakes);
        self.says(id, false, "That is done.");
    }

    fn ends(&mut self, id: &str, how: &'static str) {
        let now = clock::now();
        match how {
            "finished" => self.finishes(id),
            "stopped" => self.breaks_off(id),
            _ if is_claude(id) => {
                let limit = json!([{"type": "text", "text": "You've hit your session limit"}]);
                let mut wrong = claude("assistant", 0, limit, json!({"stop_reason": "stop_sequence", "model": "<synthetic>"}));
                wrong["isApiErrorMessage"] = json!(true);
                self.write(&log_of(id), &wrong);
            }
            _ => self.write(&log_of(id), &message("assistant", 0, json!({"stopReason": "error", "errorMessage": "429", "content": []}))),
        }
        let a = self.one(id);
        (a.last, a.ended) = (now, Some(now));
        (a.life, a.news) = match how {
            "finished" => ("idle", a.news.or(Some(("finished", now)))), // of several only the first is noted
            "stopped" => ("idle", None),                                // whoever stops it looks at it
            _ => ("error", Some(("error", now))),
        };
        // Its parent hears of it, and goes on.
        let waits = |a: &One| a.life != "running" && a.terminal.is_none() && !a.archived;
        if let Some(parent) = self.all[id].parent.clone().filter(|parent| how != "stopped" && waits(&self.all[parent])) {
            self.note(format!("{parent} hears that {id} is done, and goes on"));
            self.starts(&parent, true);
        }
    }

    fn quits(&mut self) {
        let at_work = self.at_work();
        self.cut.extend(at_work.iter().map(|id| (id.clone(), false)));
        for id in self.who(|_, a| a.life == "running") {
            self.breaks_off(&id);
            self.one(&id).last = clock::now();
        }
        for (id, a) in &mut self.all {
            if std::mem::take(&mut a.below) {
                // It is killed, and its log ends there.
                let log = fs::File::options().write(true).open(self.p.0.folder.0.join(log_below(id))).unwrap();
                log.set_modified(std::time::SystemTime::now() - Duration::from_secs(80_000)).unwrap();
            }
            a.broken = at_work.contains(id) || a.broken && a.life == "closed";
            a.life = "closed";
        }
        self.keeps();
        (self.up, self.db) = (false, None);
        fs::remove_file(self.p.0.folder.0.join(".paseo/paseo.pid")).unwrap();
        self.p.0.facts().listing = Some(Err("DAEMON_NOT_RUNNING"));
    }

    fn begins(&mut self) {
        (self.daemon, self.up, self.since) = (self.daemon + 10, true, clock::now() - 1.0);
        let db = rusqlite::Connection::open(self.p.0.folder.0.join(".paseo/paseo.db")).unwrap();
        db.execute("update agents set archived_at = archived_at", []).unwrap(); // it is open from now on
        self.db = Some(db);
        self.p.0.folder.write(".paseo/paseo.pid", &[json!({"pid": 80})]);
    }

    // What happens.

    /// Something; None if there is nobody to whom it could happen.
    fn happens(&mut self, dice: &mut Dice) -> Option<()> {
        if !self.up {
            self.note("Paseo begins".into());
            self.begins();
            return None;
        }
        match dice.below(36) {
            0..=4 => {
                let parents = self.who(|_, a| a.life == "running" && a.parent.is_none());
                let parent = if dice.one_in(3) { dice.pick(&parents) } else { None };
                self.count += 1;
                let id = format!("a{}", self.count);
                self.note(format!("{id} begins{}", parent.as_ref().map_or(String::new(), |parent| format!(" for {parent}"))));
                self.all.insert(id.clone(), One { life: "running", last: clock::now(), opened: clock::now(), parent, ..One::default() });
                self.p.0.folder.write(&log_of(&id), &[json!({"type": "session", "cwd": "/w/shop"})]);
                self.asked(&id);
            }
            5..=10 => {
                let id = dice.pick(&self.who(|_, a| a.life == "running"))?;
                // One that its user has stopped looks like one that Paseo broke off at its end, unless whodo sees it before that.
                let how = ["finished", "finished", "finished", "error", "stopped"][dice.below(if self.away { 4 } else { 5 })];
                self.note(format!("{id}: {how}"));
                if how == "finished" && is_claude(&id) && dice.one_in(2) {
                    self.note(format!("{id} waits for its subagent"));
                    let makes = json!([{"type": "tool_use", "id": "x", "name": "Bash", "input": {"command": "make"}}]);
                    self.p.0.folder.write(&log_below(&id), &[claude("assistant", 0, makes, json!({"stop_reason": "tool_use"}))]);
                    self.p.0.folder.write(&log_below(&id).replace(".jsonl", ".meta.json"), &[json!({"agentType": "Explore"})]);
                    self.one(&id).below = true;
                }
                self.ends(&id, how);
                if how == "finished" && dice.one_in(4) && self.all[&id].parent.is_none() {
                    self.note(format!("{id} watches its pull request"));
                    self.one(&id).watches += 1;
                }
            }
            11..=12 => {
                let id = dice.pick(&self.who(|_, a| a.life == "idle" && a.terminal.is_none() && !a.below))?;
                self.note(format!("a job of {id} is done, and it goes on"));
                self.starts(&id, false);
            }
            13..=15 => {
                let id = dice.pick(&self.who(|_, a| a.life != "running" && a.terminal.is_none()))?;
                self.note(format!("the user writes to {id}"));
                self.starts(&id, true);
            }
            16..=17 => {
                let id = dice.pick(&self.who(|_, a| a.news.is_some()))?;
                self.note(format!("the user looks at {id}"));
                self.one(&id).news = None;
            }
            18 => {
                let id = dice.pick(&self.who(|_, a| a.terminal.is_none()))?;
                self.note(format!("the user archives {id}"));
                let a = self.one(&id);
                (a.archived, a.news, a.life, a.last, a.below) = (true, None, "closed", clock::now(), false);
            }
            19 => {
                self.note("Paseo quits".into());
                self.quits();
            }
            20..=23 => {
                let hours = [0.2, 1.2, 3.0, 9.0][dice.below(4)];
                self.note(format!("{hours} hours"));
                (0..(hours * 20.0) as i32).for_each(|_| self.later(180.0));
            }
            24..=25 => {
                let id = dice.pick(&self.who(|_, a| matches!(a.life, "closed" | "idle") && a.terminal.is_none() && !a.below))?;
                self.note(format!("the user goes on with {id} in a terminal"));
                self.count += 1;
                let terminal = Some((2000 + self.count, "running"));
                let a = self.one(&id);
                (a.terminal, a.known, a.broken, a.asks) = (terminal, true, false, false);
                self.notes(&id, "session_activation", json!({}));
                self.asked(&id);
            }
            26..=30 => {
                let id = dice.pick(&self.who(|_, a| a.terminal.is_some()))?;
                let (pid, does) = self.all[&id].terminal?;
                let (what, next) = match (does, dice.below(4)) {
                    ("running", 0..=1) => ("is done", Some("idle")),
                    ("running", 2) => ("asks", Some("asks")),
                    ("running", _) => ("ends in the middle", None),
                    ("asks", _) => ("is answered", Some("running")),
                    _ => ("is left", None),
                };
                self.note(format!("in its terminal {id} {what}"));
                match what {
                    "is done" => self.finishes(&id),
                    "asks" => self.notes(&id, "tool_approval_requested", json!({"toolCallId": "a"})),
                    "is answered" => self.notes(&id, "tool_approval_resolved", json!({"toolCallId": "a", "approved": true})),
                    "is left" => self.notes(&id, "session_exit", json!({"kind": "normal"})),
                    _ => self.cut.push((id.clone(), true)),
                }
                self.one(&id).terminal = next.map(|does| (pid, does));
            }
            31 => {
                self.note("paseo ls fails for a while".into());
                self.silent = clock::now() + 40.0;
            }
            _ => {
                let id = dice.pick(&self.who(|_, a| a.below && a.life == "idle"))?;
                self.note(format!("the subagent of {id} is done"));
                // In auto mode it ends with a call, and a note beside its log tells that it is done.
                let report = json!([{"type": "tool_use", "id": "h", "name": "SubagentHandback", "input": {"message": "All good."}}]);
                self.write(&log_below(&id), &claude("assistant", 0, report, json!({"stop_reason": "tool_use"})));
                let taken = json!([{"type": "tool_result", "tool_use_id": "h", "content": "Report delivered to your caller."}]);
                self.write(&log_below(&id), &claude("user", 0, taken, json!({})));
                let note = json!({"agentType": "Explore", "finished": true});
                self.p.0.folder.write(&log_below(&id).replace(".jsonl", ".meta.json"), &[note]);
                self.one(&id).below = false;
                self.starts(&id, false);
            }
        }
        Some(())
    }

    /// Much may happen while the connection is lost, and then a new far end begins.
    fn is_away(&mut self, dice: &mut Dice) {
        self.note("-- the connection is lost".into());
        self.away = true;
        let going = serde_json::from_str(&self.p.0.collector.at_work().to_string()).unwrap();
        // whodo knows of the turns that it has seen, and of those after which somebody waited.
        let waits = |a: &One| a.ended.filter(|_| a.life == "idle");
        let before: HashMap<String, Option<f64>> = self.at_work().into_iter().map(|id| (id.clone(), waits(&self.all[&id]))).collect();
        let in_terminals = self.who(|_, a| a.terminal.is_some_and(|(_, does)| does == "running"));
        for _ in 0..1 + dice.below(5) {
            let now = self.all.clone();
            let known = self.cut.len();
            self.happens(dice);
            let was_seen = |id: &String| before.get(id).is_some_and(|was| waits(&now[id]).is_none_or(|end| Some(end) == *was));
            let new = self.cut.split_off(known);
            self.cut.extend(new.into_iter().filter(|(id, there)| if *there { in_terminals.contains(id) } else { was_seen(id) }));
            self.later(60.0);
        }
        // Somebody may have gone on with it since, or has put it away.
        let all = &self.all;
        self.cut.retain(|(id, there)| {
            let a = &all[id];
            a.terminal.is_none() && a.life != "running" && (*there || a.broken && !a.archived)
        });
        self.note("-- the connection is back".into());
        self.away = false;
        self.p.0.collector = Collector::new(Box::new(self.p.0.facts.clone()), self.p.0.collector.folders.clone());
        self.p.0.collector.remember(going);
    }

    fn looks(&mut self, seconds: f64) -> Snapshot {
        let end = clock::now() + seconds;
        loop {
            self.keeps();
            self.runs();
            self.p.0.collector.owners_at = None; // which process has which session
            let look = self.p.0.collector.snapshot().unwrap_or_default();
            for cut in &look.cut {
                if self.seen.insert(cut.id.clone() + &cut.at) {
                    self.told.push(cut.id.clone());
                }
            }
            self.later(3.0);
            if clock::now() >= end {
                return look;
            }
        }
    }

    // What is true.

    fn check(&mut self, look: &Snapshot) -> Result<(), String> {
        let mut told = std::mem::take(&mut self.told);
        let mut cut: Vec<String> = self.cut.drain(..).map(|(id, there)| if there { session(&id) } else { id }).collect();
        told.sort();
        cut.sort();
        cut.dedup();
        if told != cut {
            return Err(format!("cut off: {cut:?}, told: {told:?}"));
        }
        let answers = self.silent < clock::now() - 20.0;
        if look.missing && answers {
            return Err("somebody is still missing".into());
        }
        for (id, a) in self.all.iter().filter(|(_, a)| !a.archived) {
            // One that thinks for long is told so.
            let doing = |a: &Agent| words::split_time(&a.doing).0.replace("No response from the model", "Thinking");
            let rows = |name: &str| look.agents.iter().filter(|a| a.full == name).map(doing).collect::<Vec<_>>();
            let is_old = |at: f64| clock::now() - at.max(a.last) > NEWS - 60.0;
            let in_terminal = a.terminal.map(|(_, does)| match does {
                "running" => "Thinking",
                "asks" => "Needs your permission",
                _ => "Done, your turn",
            });
            let many = format!("Waiting for {} agents or jobs", self.awaits(id));
            let in_paseo = match (a.life, a.news) {
                _ if in_terminal.is_some() => None,
                _ if !self.up || !answers => continue,
                ("running", _) => Some("Thinking"),
                // Whoever has gone on with it elsewhere has read what it said. What a child says is for its parent.
                ("closed", _) if a.known || a.parent.is_some() => None,
                ("closed", Some((_, at))) if a.broken || is_old(at) => continue,
                ("closed", None) => None,
                ("closed", Some(("finished", _))) => Some("Done, not viewed"),
                ("closed" | "error", _) => Some("Failed and stopped"),
                _ if a.below => Some("Its subagent is working"),
                _ if self.awaits(id) == 1 => Some("Waiting for 1 agent or job"),
                _ if self.awaits(id) > 1 => Some(many.as_str()),
                (_, Some(_)) if !a.known => Some("Done, not viewed"),
                _ => Some("Idle"),
            };
            for (name, wants) in [(id.clone(), in_paseo), (session(id), in_terminal)] {
                if rows(&name) != wants.into_iter().collect::<Vec<_>>() {
                    return Err(format!("{name}: {wants:?}, and whodo says {:?}", rows(&name)));
                }
                let question = look.agents.iter().find(|shown| shown.full == name).map(|shown| shown.asks.as_str());
                if a.parent.is_none() && question.is_some_and(|question| question != if a.asks { "Shall I push it?" } else { "" }) {
                    return Err(format!("{name} asks: {}, and whodo says {question:?}", a.asks));
                }
            }
        }
        Ok(())
    }
}

#[test]
fn a_week() {
    let weeks: u64 = std::env::var("WEEKS").ok().and_then(|n| n.parse().ok()).unwrap_or(2);
    let anybody = Regex::new(r"a\d+|\d{12}").unwrap();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for seed in 1..=weeks {
        let (mut dice, mut week) = (Dice(seed * 7919 + 1), Week::new());
        week.looks(6.0);
        for _ in 0..60 {
            if seed % 2 == 0 && dice.one_in(4) {
                week.is_away(&mut dice);
            } else {
                week.happens(&mut dice);
            }
            week.p.0.facts().asked.clear();
            let look = week.looks(48.0);
            let asked = week.p.0.facts().asked.iter().filter(|asked| *asked == "ls --json").count();
            let found = week.check(&look).and_then(|()| if asked > 6 { Err(format!("Paseo was asked {asked} times")) } else { Ok(()) });
            if let Err(why) = found {
                let kind = anybody.replace_all(&why, "X").into_owned();
                let from = week.story.len().saturating_sub(16);
                wrong.entry(kind).or_insert((0, format!("week {seed}: {why}\n{}", week.story[from..].join("\n")))).0 += 1;
            }
        }
    }
    let all: Vec<String> = wrong.values().map(|(count, story)| format!("{count} times, first in {story}\n")).collect();
    assert!(all.is_empty(), "{}", all.join("\n"));
}
