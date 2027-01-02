//! Messages, stops and permissions reach a real agent, so nothing but the user's own answer may send one.

use serde_json::json;

use super::*;
use crate::canvas::Canvas;
use crate::model::{Account, Awake, Lid, MachineLook, Nap, Provider, Rest, Snapshot, Window};
use crate::text::cells;

const FULL: (i32, i32) = (40, 120);

fn agent(id: &str, group: &str) -> Agent {
    let value = json!({"id": id, "full": format!("full-{id}"), "server": "", "alone": false, "pid": null, "name": format!("Agent {id}"), "project": "Shop",
        "group": group, "doing": "", "stuck": false, "new": false, "question": "", "requests": [], "ended": "2026-01-01T00:00:00Z", "failing": false, "plan": null,
        "priced": true, "jobs": [], "task": "", "asked": "", "model": "", "thinking": null, "found": true, "cpu": 0.0, "mem": 0.0, "tools": [], "services": [],
        "steps": [], "note": "", "quiet": 0, "context": 0, "usd": 0.0, "today": 0.0, "subs_usd": 0.0, "subagents": [], "subs_total": 0, "shared": []});
    serde_json::from_value(value).unwrap()
}

struct Desk {
    screen: Screen,
    agents: Vec<Agent>,
    /// The rest of what is known about this computer.
    now: Snapshot,
    size: (i32, i32),
}

impl Desk {
    /// Two agents at work and an idle one; the second is selected.
    fn new() -> Desk {
        crate::lang::set(Lang::En);
        let mut screen = Screen::new(State { idle: true, last: clock::now(), ..State::default() }, true);
        screen.keys_only = false; // wherever the tests run
        let agents = vec![agent("a", "working"), agent("b", "working"), agent("c", "idle")];
        let now = Snapshot { mem_free: Some(50), disk_free: 90.0, disk_total: 100.0, omp: true, ..Snapshot::default() };
        let mut desk = Desk { screen, agents, now, size: FULL };
        desk.look();
        desk.keys([Key::Down]);
        desk
    }

    fn look(&mut self) {
        let now = Snapshot { agents: self.agents.clone(), ..self.now.clone() };
        self.screen.looked(Ok(View { now, machines: vec![] }));
        self.draw();
    }

    fn grid(&mut self) -> crate::canvas::Grid {
        let mut c = Canvas::new(self.size.0, self.size.1);
        self.screen.draw(&mut c);
        self.screen.shown();
        c.grid
    }

    fn draw(&mut self) -> String {
        let grid = self.grid();
        (0..self.size.0).map(|y| grid.text(y).trim_end().to_owned() + "\n").collect()
    }

    fn keys(&mut self, keys: impl IntoIterator<Item = Key>) {
        for key in keys {
            self.screen.press(key, self.size.0, self.size.1);
            self.draw();
        }
    }

    fn letters(&mut self, keys: &str) {
        self.keys(keys.chars().map(|c| if c == '\n' { Key::Enter } else { Key::Char(c) }));
    }

    /// As if the question had been there for a while.
    fn later(&mut self) {
        self.screen.ask.as_mut().unwrap().at -= 1.0;
        self.screen.finger = self.screen.finger.take().map(|(hit, since)| (hit, since.map(|at| at - 1.0)));
    }

    /// As if a failure had been in sight for a while.
    fn read(&mut self) {
        *self.screen.seen.as_mut().unwrap() -= 1.0;
    }

    /// The commands that would run now.
    fn sent(&mut self) -> Vec<String> {
        let commands = std::mem::take(&mut self.screen.tasks).into_iter().filter_map(|task| match task {
            Task::Act(_, command) => Some(command.join(" ")),
            _ => None,
        });
        commands.collect()
    }

    /// The notifications that would be sent now.
    fn told(&mut self) -> Vec<String> {
        let tasks = std::mem::take(&mut self.screen.tasks).into_iter();
        tasks.filter_map(|task| if let Task::Notify((title, text)) = task { Some(format!("{title}: {text}")) } else { None }).collect()
    }

    fn asks(&mut self, texts: &[&str]) {
        let request = |(i, text): (usize, &&str)| Request {
            id: format!("req-{}", i + 1),
            tool: "bash".into(),
            text: text.to_string(),
            complete: !text.contains("elided"),
            checking: false,
            input: String::new(),
        };
        self.agents[1].requests = texts.iter().enumerate().map(request).collect();
        self.look();
    }

    fn shows(&mut self, text: &str) -> bool {
        self.draw().contains(text)
    }
}

#[test]
fn a_message_goes_to_the_selected_agent() {
    let mut d = Desk::new();
    d.agents[1].tool = "claude".into();
    d.look();
    d.letters("m-run the tests\n");
    d.later();
    assert!(d.sent().is_empty() && d.shows("Send this message?"));
    d.agents.remove(1); // the list moving under the question changes nothing
    d.look();
    d.letters("y");
    assert_eq!(d.sent(), ["paseo send --no-wait --behavior steer --prompt=-run the tests full-b"]);
    // What cannot join a running turn waits for its end; Paseo would cut the turn off for it.
    d.agents.insert(1, agent("b", "working"));
    d.look();
    d.screen.selected = Some(d.agents[1].id.clone());
    for (tool, text, how) in [("claude", "/compact", "queue"), ("new-one", "go on", "queue")] {
        d.agents[1].tool = tool.into();
        d.look();
        d.letters("m");
        d.letters(text);
        d.letters("\n");
        assert!(d.shows("It reads this after its turn"));
        d.later();
        d.letters("y");
        assert_eq!(d.sent(), [format!("paseo send --no-wait --behavior {how} --prompt={text} full-b")]);
    }
}

#[test]
fn other_keys_send_nothing() {
    let mut d = Desk::new();
    d.letters("x");
    d.later();
    d.letters("\nxn ");
    d.keys([Key::Paste("yyy\ny".into()), Key::Up, Key::Tap(3, 38), Key::Resize]);
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.keys([Key::Esc]);
    assert!(d.sent().is_empty() && d.screen.ask.is_none());
    d.letters("y");
    assert!(d.sent().is_empty());
}

#[test]
fn a_paste_cannot_answer() {
    let mut d = Desk::new();
    d.letters("mhi\ny"); // right behind the question
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    let mut d = Desk::new();
    d.letters("m");
    d.keys([Key::Paste("one\ntwo\x1b[2J\u{202e}\ny\n".into())]);
    assert_eq!(&*d.screen.ask.as_ref().unwrap().text, "one two[2J y ");
    assert!(d.sent().is_empty());
    let mut d = Desk::new();
    d.keys([Key::Paste("x".into()), Key::Paste("q".into()), Key::Paste("l".into())]); // no shortcut
    assert!(d.screen.ask.is_none() && d.screen.tasks.is_empty());
}

#[test]
fn a_stop() {
    let mut d = Desk::new();
    d.letters("x");
    assert!(d.shows("Stop this agent?"));
    d.later();
    d.letters("y");
    assert_eq!(d.sent(), ["paseo stop full-b"]);
    d.keys([Key::Down]);
    d.letters("x"); // idle agents cannot be stopped
    assert!(d.screen.ask.is_none() && d.shows("It is not running"));
}

#[test]
fn nothing_happens_on_a_window_that_shows_nothing() {
    let mut d = Desk::new();
    d.size = (8, 20);
    d.letters("x");
    assert!(d.screen.ask.is_none());
    assert_eq!(d.screen.press(Key::Char('q'), 8, 20), Flow::Quit);
}

#[test]
fn an_answer_goes_to_the_request_on_the_screen() {
    let mut d = Desk::new();
    d.asks(&["touch one", "touch two"]);
    d.letters("a");
    assert!(d.shows("touch one") && d.shows("1 / 2"));
    d.later();
    d.asks(&["something else"]); // the same request turns out to be another command: it has to be read first
    d.letters("y");
    assert!(d.sent().is_empty() && d.shows("something else"));
    d.asks(&["touch one", "touch two"]);
    assert!(d.shows("touch one"));
    d.later();
    d.asks(&["touch one", "touch two"]); // a refresh that changes nothing does not disturb
    d.letters("y");
    assert_eq!(d.sent(), ["paseo permit allow full-b req-1"]);
    d.asks(&["touch one", "touch two"]); // Paseo still lists the first
    d.letters("a");
    assert!(d.shows("touch two"));
    d.later();
    d.letters("n");
    assert_eq!(d.sent(), ["paseo permit deny full-b req-2"]);
    d.letters("a");
    assert!(d.screen.ask.is_none());
}

#[test]
fn only_a_clear_yes_allows() {
    let mut d = Desk::new();
    d.asks(&["touch one"]);
    d.letters("ay"); // too fast to have read it
    d.later();
    d.letters("\n amxq");
    d.keys([Key::Esc]);
    assert!(d.sent().is_empty() && d.screen.ask.is_none());
}

#[test]
fn a_long_request_is_read_to_its_end_first() {
    let mut d = Desk::new();
    let long: String = (0..60).map(|i| format!("echo {i}\n")).collect();
    d.asks(&[&(long + "rm -rf /precious")]);
    d.letters("a");
    d.later();
    d.letters("y");
    assert!(d.sent().is_empty() && !d.shows("rm -rf /precious") && d.shows("read the rest first"));
    d.keys([Key::End]); // goes one page, 30 lines; the last one is number 61
    d.letters("y");
    assert!(d.sent().is_empty() && !d.shows("rm -rf /precious"));
    d.keys([Key::End]);
    assert!(d.shows("rm -rf /precious"));
    d.letters("y"); // together with the key that brought the end into sight
    assert!(d.sent().is_empty());
    d.later();
    d.letters("y");
    assert_eq!(d.sent().len(), 1);
}

#[test]
fn tapping_on_to_read_never_allows() {
    let long: String = (0..60).map(|i| format!("echo {i}\n")).collect();
    for words in ["read the rest first", "no, deny", "decide later"] {
        let mut d = Desk::new();
        d.size = (12, 80); // a phone on its side
        d.asks(&[&long]);
        d.letters("a");
        let shown = d.draw();
        let (y, line) = shown.lines().enumerate().find(|(_, line)| line.contains(words)).unwrap();
        let x = line[..line.find(words).unwrap()].chars().count() as i32;
        for _ in 0..40 {
            if d.screen.ask.is_some() {
                d.later();
            }
            d.screen.before = None; // the list did not move a moment ago
            d.keys([Key::Tap(x, y as i32)]);
            assert!(d.sent().iter().all(|command| !command.contains("allow")), "{words}");
        }
        assert!(words != "read the rest first" || d.shows("y yes, allow"));
    }
}

#[test]
fn another_width_begins_a_request_anew() {
    let mut d = Desk::new();
    d.size = (12, 76);
    d.asks(&[&(0..100).map(|i| format!("{i:03}--")).collect::<String>()]);
    d.letters("a");
    d.keys([Key::PageDown]);
    d.size = (12, 150);
    assert!(d.shows("000--") && d.shows("read the rest first")); // what stood between the pages was not seen
    d.later();
    d.letters("y");
    assert!(d.sent().is_empty());
}

#[test]
fn a_long_message_can_be_read_before_it_is_sent() {
    let mut d = Desk::new();
    d.size = (14, 80);
    d.letters("m");
    d.keys([Key::Paste("begin ".to_owned() + &"word ".repeat(3000) + "end  ")]);
    assert!(d.shows("end") && !d.shows("begin"));
    d.letters("\n");
    assert!(d.shows("begin") && d.shows("more"));
    d.keys(std::iter::repeat_n(Key::End, 80));
    assert!(d.shows("word end") && d.shows("Send this message?"));
    d.later();
    d.letters("y");
    assert!(d.sent()[0].ends_with("word end full-b"));
}

#[test]
fn a_request_known_in_part_cannot_be_allowed() {
    let mut d = Desk::new();
    d.asks(&["echo 1; echo[…4912ch elided…]"]);
    d.letters("a");
    d.later();
    d.letters("y");
    assert!(d.sent().is_empty());
    d.letters("n");
    assert_eq!(d.sent(), ["paseo permit deny full-b req-1"]);
}

#[test]
fn nothing_hides_in_a_request() {
    let text = "# just a comment\nrm\x1b[8m a\u{202e}b\u{200b}\n".to_owned() + &"x".repeat(200) + "END\n" + &"漢".repeat(100) + "END";
    let shown = whole(&text, 60);
    assert_eq!(shown[..2], ["  # just a comment", "  rm\\x1b[8m a\\u202eb\\u200b"]);
    assert!(shown.iter().all(|line| cells(line) <= 56));
    let rest: String = shown[2..].iter().flat_map(|line| line.chars().skip(2)).collect();
    assert_eq!(rest, "x".repeat(200) + "END" + &"漢".repeat(100) + "END");
    assert_eq!(whole("git push\n# done", 60), ["git push", "# done"]);
}

#[test]
fn a_line_that_ends_differs_from_one_that_had_to_be_broken() {
    let comment = "# ".to_owned() + &"tidy ".repeat(5);
    for w in 32..60 {
        let (one, two) = (whole(&(comment.clone() + "git push"), w), whole(&(comment.clone() + "\ngit push"), w));
        assert_ne!(one, two);
    }
    // A request cannot draw the sign itself.
    assert_eq!(whole("ls\n↳ rm -r x", 60), ["  ls", "  ↳ rm -r x"]);
}

#[test]
fn a_failure_behind_another_question_is_not_lost() {
    let mut d = Desk::new();
    d.letters("x");
    d.later();
    d.letters("y");
    let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
    d.letters("mone");
    d.screen.acted(*ask, Outcome::Failed);
    d.letters(" two");
    assert!(!d.shows("Could not stop"));
    d.keys([Key::Esc]);
    assert!(d.shows("Could not stop Agent b"));
    d.letters("r"); // this one was on its way already
    assert!(d.shows("Could not stop Agent b"));
    d.read();
    d.letters("r");
    assert!(!d.shows("Could not stop"));
}

#[test]
fn a_key_that_was_pressed_before_the_question_stood_there_is_no_answer() {
    let mut d = Desk::new();
    d.asks(&["git push"]);
    d.letters("a");
    d.later();
    d.screen.stalled(); // the terminal took nothing for a while
    d.screen.pressed = Some(clock::mono() - 0.4);
    d.letters("y");
    assert!(d.sent().is_empty() && d.shows("Allow this?"));
}

#[test]
fn a_machine_that_comes_back_brings_no_old_news() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    let mut far = agent("x", "needs");
    (far.id, far.machine) = ("studio/x".into(), Some("studio".into()));
    let mut told = |agents: &[Agent], away: bool| {
        let now = Snapshot { agents: agents.to_vec(), omp: true, ..Snapshot::default() };
        let look = (!away).then(|| std::sync::Arc::new(Snapshot::default()));
        let problem = if away { "not reachable" } else { "" };
        d.screen.looked(Ok(View { now, machines: vec![MachineLook::of("studio", problem, look)] }));
        std::mem::take(&mut d.screen.tasks).into_iter().filter(|task| matches!(task, Task::Notify(_))).count()
    };
    let far = [far];
    assert_eq!((told(&[], true), told(&[], true)), (0, 0));
    assert_eq!((told(&far, false), told(&[], true), told(&far, false)), (0, 0, 0)); // it waited before, and still does
    assert_eq!((told(&[], false), told(&far, false)), (0, 1));
    // While it was away the request was answered there, and the agent asked for something else.
    let ask = |id: &str| {
        let mut a = far[0].clone();
        a.requests =
            vec![Request { id: id.into(), tool: "bash".into(), text: "ls".into(), complete: true, checking: false, input: String::new() }];
        [a]
    };
    assert_eq!((told(&ask("one"), false), told(&[], true), told(&ask("one"), false)), (0, 0, 0));
    assert_eq!((told(&[], true), told(&ask("two"), false)), (0, 1));
}

#[test]
fn an_answer_that_failed_can_be_repeated() {
    let mut d = Desk::new();
    d.asks(&["touch one"]);
    d.letters("a");
    d.later();
    d.letters("y");
    let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
    d.screen.acted(*ask, Outcome::Failed);
    assert!(d.shows("Could not answer Agent b"));
    d.letters("a");
    assert_eq!(d.screen.ask.as_ref().unwrap().request.as_ref().unwrap().id, "req-1");
}

#[test]
fn a_question_cannot_be_allowed() {
    let mut d = Desk::new();
    d.agents[1].question = "Which color?".into();
    d.agents[1].group = Group::Needs;
    d.look();
    d.letters("a");
    assert!(d.screen.ask.is_none() && d.shows("answer it in Paseo"));
}

#[test]
fn a_failed_message_is_kept_and_a_sent_one_is_not() {
    let mut d = Desk::new();
    let mut send = |text: &str, well: bool| {
        d.letters("m");
        let before = d.screen.ask.as_ref().unwrap().text.clone();
        d.letters(text);
        d.letters("\n");
        d.later();
        d.letters("y");
        let Some(Task::Act(ask, command)) = d.screen.tasks.pop() else { panic!() };
        d.screen.acted(*ask, if well { Outcome::Done } else { Outcome::Unknown });
        d.screen.tasks.clear();
        (before.to_string(), command[5].clone())
    };
    assert_eq!(send("hello", false), (String::new(), "--prompt=hello".into()));
    assert_eq!(send(" world", true), ("hello".into(), "--prompt=hello world".into()));
    assert_eq!(send("next", true).0, "");
    d.letters("mhalf");
    d.keys([Key::Esc, Key::Up]);
    d.letters("m");
    assert!(d.screen.ask.as_ref().unwrap().text.is_empty()); // the draft was for another agent
    d.keys([Key::Esc]);
}

#[test]
fn agents_of_machines_are_told_apart() {
    let on = |machine: &str| Agent { machine: Some(machine.into()), ..agent("b", "working") };
    assert_ne!(whose(&on("one")), whose(&on("two")));
}

#[test]
fn hidden_results_are_counted() {
    let mut d = Desk::new();
    let more = |(n, id): (usize, char)| Agent { new: true, quiet: n as i64, ..agent(&id.to_string(), "idle") };
    d.agents.extend("jihgfed".chars().enumerate().map(more));
    d.look();
    let ids = |d: &Desk| {
        let view = d.screen.view.clone().unwrap();
        d.screen.agents(&view).iter().map(|a| a.id.clone()).collect::<String>()
    };
    assert!(d.shows("○ IDLE 8 ─")); // all of them are shown
    d.screen.kept.idle = false;
    assert_eq!(ids(&d), "abjihgf"); // the latest results stay
    d.agents[3].ended = None; // j: nobody knows when
    d.look();
    assert_eq!(ids(&d), "abihgfe");
    (d.screen.selected, d.screen.kept.idle, d.screen.moved) = (Some("h".into()), true, true);
    d.letters("i");
    assert!(d.screen.moved); // it is still there, so the next key means the same agent
    assert!(d.shows("○ IDLE 8  3 hidden, 2 not viewed, i to show"));
    d.size = (40, 48);
    assert!(d.shows("○ IDLE 8  3 hidden, 2 not viewed ─"));
}

#[test]
fn who_just_finished_stays_in_sight() {
    let mut d = Desk::new();
    let ids = |d: &Desk| {
        let view = d.screen.view.clone().unwrap();
        d.screen.agents(&view).iter().map(|a| a.id.as_str()).filter(|id| "abc".contains(id)).collect::<String>()
    };
    (d.screen.kept.idle, d.screen.selected) = (false, Some("a".into()));
    assert_eq!(ids(&d), "abc"); // whoever has few agents sees them
    d.agents.extend((0..5).map(|i| agent(&i.to_string(), "working")));
    d.look();
    assert_eq!(ids(&d), "ab"); // c was idle all along
    d.agents[1].group = Group::Idle;
    d.look();
    d.look();
    assert_eq!(ids(&d), "ab");
    *d.screen.fresh.get_mut("b").unwrap() -= 61.0;
    assert_eq!(ids(&d), "a");
    d.screen.selected = Some("b".into()); // nor does the one being looked at disappear
    assert_eq!(ids(&d), "ab");
    d.screen.kept.idle = true;
    d.letters("i");
    assert_eq!(ids(&d), "a");
}

#[test]
fn opening_in_paseo() {
    let mut d = Desk::new();
    let mut opened = |server: &str| {
        d.agents[1].server = server.into();
        d.look();
        d.letters("p");
        match d.screen.tasks.pop() {
            Some(Task::Open(link, text)) => {
                d.screen.not_opened(&text); // the system could not open it
                assert!(!d.screen.said_well);
                link
            }
            None => String::new(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(opened(""), "");
    assert_eq!(opened("srv_1"), "paseo://h/srv_1/agent/full-b");
    assert_eq!(opened("../x?a#b"), "paseo://h/..%2Fx%3Fa%23b/agent/full-b"); // as another machine might claim
}

#[test]
fn an_agent_without_paseo_gets_no_orders() {
    let mut d = Desk::new();
    let a = &mut d.agents[1];
    (a.alone, a.pid, a.group) = (true, Some(5), Group::Needs);
    d.look();
    d.keys([Key::Up]);
    d.letters("mxa");
    assert!(d.screen.ask.is_none() && d.screen.tasks.is_empty());
    d.letters("p");
    assert!(matches!(d.screen.tasks[..], [Task::GoTo(5)]));
    d.agents[1].machine = Some("studio".into());
    d.screen.tasks.clear();
    d.look();
    d.letters("p");
    assert!(d.screen.tasks.is_empty() && d.shows("It runs in a terminal on studio") && d.shows("if it runs in tmux there"));
    // In tmux it can be shown here, also to somebody who holds a phone and sees no window of this computer.
    (d.agents[1].can_be_visited, d.agents[1].group, d.agents[1].question) = (true, Group::Needs, "git push".into());
    for (size, words) in [(FULL, "p answer in its terminal"), ((40, 50), "Answer in its terminal")] {
        (d.size, d.screen.keys_only, d.screen.said_until) = (size, true, 0.0);
        d.look();
        assert!(d.shows(words), "{}", d.draw());
        d.screen.tasks.clear();
        d.letters("p");
        let Some(Task::Visit(visit)) = d.screen.tasks.pop() else { panic!() };
        assert_eq!((visit.id.as_str(), visit.machine.as_str(), visit.pid, visit.is_held), ("b", "studio", 5, size != FULL));
        d.screen.visited(&visit, &Arrival::Failed("No answer from studio".into()));
        assert!(d.shows("No answer from studio"));
        d.screen.visited(&visit, &Arrival::Back);
        assert!(!d.shows("No answer from studio"));
    }
}

/// A phone with one agent that asks for a permission, six at work and an idle one.
fn phone(size: (i32, i32), request: &str) -> Desk {
    let mut d = Desk::new();
    d.size = size;
    d.agents.extend((0..5).map(|i| agent(&format!("w{i}"), "working")));
    (d.agents[1].group, d.agents[1].question) = (Group::Needs, request.chars().take(60).collect());
    d.screen.moved = false;
    d.asks(&[request]);
    (d.screen.before, d.screen.by_keys) = (None, false); // the user has seen it, and goes by taps
    d
}

impl Desk {
    /// Tap the words, wherever they stand.
    fn tap(&mut self, words: &str) {
        let screen = self.draw();
        let (y, line) = screen.lines().enumerate().find(|(_, l)| l.contains(words)).unwrap_or_else(|| panic!("no {words} in\n{screen}"));
        let x = cells(&line[..line.find(words).unwrap()]) as i32;
        self.keys([Key::Tap(x + 1, y as i32)]);
    }
}

#[test]
fn a_permission_by_taps_alone() {
    let mut d = phone((26, 46), "git push");
    d.tap("Allow or deny");
    assert!(d.shows("PERMISSION") && d.shows("git push") && !d.shows("WORKING"));
    d.tap("Allow"); // right behind the first tap: a finger that bounced
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.later();
    d.tap("Later");
    assert!(d.sent().is_empty() && d.screen.ask.is_none());
    d.tap("Allow or deny");
    d.later();
    d.tap("Allow");
    assert_eq!(d.sent(), ["paseo permit allow full-b req-1"]);
    let mut d = phone((26, 46), "git push");
    d.tap("Allow or deny");
    d.later();
    d.tap("Deny");
    assert_eq!(d.sent(), ["paseo permit deny full-b req-1"]);
}

#[test]
fn nothing_moves_when_a_request_becomes_known_in_full() {
    for size in [(12, 32), (18, 40), (21, 46), (26, 46), (24, 100)] {
        let mut d = phone(size, "git push");
        let place = |d: &mut Desk| {
            let word = if size.1 < super::PHONE { "Deny" } else { "no, deny" };
            let screen = d.draw();
            let (y, line) = screen.lines().enumerate().filter(|(_, l)| l.contains(word)).last().unwrap();
            (y, line.find(word).map(|at| line[..at].chars().count()))
        };
        d.agents[1].requests[0].complete = false;
        d.look();
        d.letters("a");
        let before = place(&mut d);
        d.agents[1].requests[0].complete = true;
        d.look();
        assert_eq!(place(&mut d), before, "{size:?}");
    }
}

#[test]
fn reading_on_never_allows() {
    let long: String = (0..60).map(|i| format!("echo {i}\n")).collect::<String>() + "rm -rf /precious";
    for size in [(12, 32), (18, 40), (26, 46), (48, 46)] {
        let mut d = phone(size, &long);
        d.keys([Key::Char('a')]);
        d.later();
        d.tap("Allow"); // not before its end was shown
        assert!(d.sent().is_empty() && d.screen.ask.is_some());
        let place = d.draw().lines().position(|l| l.contains("to read on, ")).unwrap() as i32;
        while !d.shows("rm -rf /precious") {
            d.tap("to read on, ");
            // Whoever goes on tapping where the text goes on never hits the button that allows, nor one line below. Its frame is
            // above the word.
            let y = d.draw().lines().position(|l| l.contains("Allow")).unwrap() as i32;
            assert!(y - 1 > place + 1, "{size:?}");
        }
        d.tap("Allow"); // the tap that brought the end into sight is no answer yet
        assert!(d.sent().is_empty(), "{size:?}");
        d.later();
        d.keys([Key::Tap(10, place)]);
        assert!(d.sent().is_empty());
        d.keys(std::iter::repeat_n(Key::End, 60));
        d.later();
        d.tap("Allow");
        assert_eq!(d.sent().len(), 1, "{size:?}");
    }
}

#[test]
fn a_tap_for_another_size_is_no_answer() {
    let mut d = phone((23, 46), "git push");
    d.letters("a");
    d.draw();
    d.later();
    let deny = d.draw().lines().position(|l| l.contains("Deny")).unwrap() as i32;
    d.size = (26, 46); // the keyboard closed, and the buttons moved
    d.draw();
    for y in deny - 3..deny + 4 {
        d.keys([Key::Tap(10, y)]);
    }
    assert!(d.sent().is_empty());
}

#[test]
fn a_name_never_hides_the_request() {
    for name in ["🖥".repeat(200), "x".repeat(400)] {
        let mut d = phone((12, 32), "git push");
        d.agents[1].machine = Some(name);
        d.look();
        d.letters("a");
        d.later();
        let seen = d.shows("git push");
        d.letters("y");
        assert!(seen || d.sent().is_empty());
    }
}

#[test]
fn every_choice_of_more_is_seen_before_it_is_made() {
    let mut d = phone((12, 32), "git push");
    d.letters(",");
    for _ in 0..9 {
        d.keys([Key::Down]);
        assert!(d.shows("▌"));
    }
    assert!(d.shows("Quit"));
}

#[test]
fn the_overview_leads_to_everybody_and_back() {
    let mut d = phone((26, 60), "git push");
    d.letters("/w3\n");
    d.tap("Overview");
    d.tap("Agent b");
    assert!(d.screen.detail.is_some() && d.shows("‹ Overview"));
    for back in [Key::Esc, Key::Enter, Key::Char('q')] {
        d.screen.scroll = 3;
        d.keys([back]);
        assert!(d.shows("Overview") && d.screen.summary.is_some() && d.screen.detail.is_none());
        d.tap("Agent b");
    }
    d.agents.remove(1); // it is gone: back to where the user came from
    d.look();
    assert!(d.screen.summary.is_some() && d.screen.from.is_none());
}

#[test]
fn a_phone_opens_and_closes_its_pages() {
    let mut d = phone((26, 46), "git push");
    d.tap("WORKING");
    assert!(d.shows("Agent w4") && d.shows("‹ AGENTS") && !d.shows("Agent b"));
    d.tap("Agent w2");
    assert!(d.screen.detail.is_some() && d.shows("‹ WORKING") && d.shows("RESOURCES"));
    d.tap("Stop");
    assert!(d.shows("Stop") && d.shows("Cancel") && d.shows("Agent w2"));
    d.tap("Cancel");
    d.tap("Message");
    d.letters("hi");
    d.tap("Continue");
    d.later();
    d.tap("Send");
    assert!(d.sent()[0].ends_with("--prompt=hi full-w2"));
    d.tap("‹ WORKING");
    d.keys([Key::Down, Key::Enter]);
    assert!(d.screen.detail.is_some());
    d.keys([Key::Esc, Key::Esc]);
    assert!(d.shows("NEEDS YOU") && d.shows("Overview"));
    d.tap("Overview");
    assert!(d.shows("OVERVIEW"));
    d.tap("Agent b"); // from there to the agent
    assert!(d.screen.detail.is_some() && d.shows("Review"));
    d.keys([Key::Esc]);
    d.tap("More");
    d.tap("Notifications");
    assert!(d.screen.kept.alerts && d.screen.menu && d.shows("on"));
    d.tap("Search");
    d.letters("w3");
    assert!(d.shows("Agent w3") && !d.shows("Agent w2"));
    d.tap("Done");
    assert!(!d.screen.typing && d.screen.detail.is_none() && d.shows("Agent w3"));
    d.tap("Clear");
    assert!(d.shows("NEEDS YOU"));
    d.letters(",");
    d.keys([Key::Down, Key::Down, Key::Down]);
    d.letters("\n");
    assert!(d.screen.menu && !d.screen.kept.idle);
    d.letters("q");
    assert!(!d.screen.menu);
    assert_eq!(d.screen.press(Key::Char('q'), 26, 46), Flow::Quit);
}

/// Some terminals on a phone pass on no taps, but have a bar with these keys.
#[test]
fn a_phone_without_taps() {
    let mut d = phone((26, 46), "git push");
    d.keys([Key::Next]);
    assert!(d.draw().lines().filter(|line| line.starts_with('▌')).count() == 3); // the button is three lines high
    d.keys([Key::Enter]);
    assert!(d.screen.ask.is_some());
    d.later();
    d.keys([Key::Enter]); // nothing is chosen yet
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.keys([Key::Next]);
    let screen = d.draw();
    assert_eq!(screen.lines().filter(|line| line.starts_with(" ▌")).count(), 3, "{screen}"); // in front of it, not inside
    d.keys([Key::Previous]);
    d.keys([Key::Next, Key::Next, Key::Next, Key::Next, Key::Previous]); // Allow, Deny, Later, none, Later
    d.later();
    d.keys([Key::Enter]);
    assert!(d.sent().is_empty() && d.screen.ask.is_none());
    d.keys([Key::Next, Key::Enter]);
    d.later();
    d.keys([Key::Next, Key::Enter]); // as fast as only a paste is: no answer
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.keys([Key::Next]);
    d.later();
    d.keys([Key::Enter]);
    assert_eq!(d.sent(), ["paseo permit allow full-b req-1"]);
    // The pages stand beside each other.
    let mut d = phone((26, 46), "git push");
    d.keys([Key::Left]);
    assert!(d.shows("NEEDS YOU"));
    d.keys([Key::Right]);
    assert!(d.shows("OVERVIEW"));
    d.keys([Key::Next, Key::Enter]); // the first agent there
    assert!(d.screen.detail.is_some() && d.shows("Agent b"));
    d.keys([Key::Esc]);
    assert!(d.shows("OVERVIEW"));
    d.keys([Key::Right]);
    assert!(d.screen.menu);
    d.keys([Key::Right, Key::Left]);
    assert!(d.shows("OVERVIEW"));
    d.keys([Key::Left]);
    assert!(d.shows("NEEDS YOU") && d.screen.summary.is_none());
    // A group opens, and an agent's buttons are reached.
    d.keys([Key::Next, Key::Next, Key::Enter]);
    assert!(d.shows("‹ AGENTS") && d.shows("Agent w4"));
    d.keys([Key::Down, Key::Enter, Key::Next, Key::Enter]);
    assert!(d.screen.ask.as_ref().is_some_and(|ask| ask.kind == Kind::Message));
    d.letters("hi");
    d.keys([Key::Next, Key::Enter, Key::Next]);
    d.later();
    d.keys([Key::Enter]);
    assert!(d.sent()[0].ends_with("--prompt=hi full-w0"), "{}", d.draw());
    // Its details are read with the arrows; the other agents are a page away.
    d.size = (12, 32);
    d.draw();
    let whose = d.screen.selected.clone();
    d.keys([Key::Down, Key::Down]);
    assert!(d.screen.detail.is_some() && d.screen.selected == whose && d.screen.scroll == 2, "{}", d.draw());
}

/// Tab chose the answer to what was on the screen then.
#[test]
fn a_chosen_answer_is_for_one_request() {
    let chosen = || {
        let mut d = phone((26, 46), "git push");
        d.keys([Key::Next, Key::Enter, Key::Next]);
        d.later();
        assert!(d.screen.finger.is_some());
        d
    };
    let mut d = chosen();
    d.agents[1].requests[0].text = "rm -rf build".into();
    d.look();
    d.later();
    d.keys([Key::Enter]);
    assert!(d.sent().is_empty() && d.shows("rm -rf build"));
    let mut d = chosen();
    d.size = FULL; // the same question, in a window where Tab chooses nothing
    d.draw();
    d.later();
    d.keys([Key::Enter]);
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    let mut d = chosen();
    d.keys([Key::Resize]);
    d.later();
    d.keys([Key::Enter]);
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
}

#[test]
fn an_answer_that_nobody_saw_chosen_is_none() {
    // Tab, and Enter held down: the first one comes too early, and the others are the same one.
    let mut d = phone((26, 46), "git push");
    d.keys([Key::Next, Key::Enter]);
    d.later();
    d.keys([Key::Next, Key::Enter]);
    d.later();
    d.keys([Key::Enter]);
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    // The terminal takes its time to show what Tab chose: Enter was pressed before that.
    d.screen.press(Key::Next, d.size.0, d.size.1);
    d.screen.pressed = Some(clock::mono() + 1.0);
    d.keys([Key::Enter]);
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.keys([Key::Next]);
    d.later();
    d.keys([Key::Enter]);
    assert_eq!(d.sent().len(), 1);
}

#[test]
fn a_request_that_is_missing_takes_no_answer() {
    let mut d = Desk::new();
    d.agents[1].group = Group::Needs;
    d.asks(&["git push"]);
    d.letters("a");
    let listed = std::mem::take(&mut d.agents[1].requests);
    d.look();
    d.later();
    d.letters("yn");
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.agents[1].requests = listed;
    d.look();
    d.letters("y"); // meant for the time without it
    assert!(d.sent().is_empty() && d.screen.ask.is_some());
    d.later();
    d.letters("y");
    assert_eq!(d.sent(), ["paseo permit allow full-b req-1"]);
}

/// Whoever holds such a phone is not at the computer, where a terminal would come to the front.
#[test]
fn a_phone_without_taps_opens_nothing_at_home() {
    let mut d = phone((26, 46), "git push");
    (d.agents[1].alone, d.agents[1].pid) = (true, Some(5));
    d.asks(&[]);
    let button = "▄".repeat(20);
    assert!(d.shows("Answer in its terminal") && d.shows(&button));
    (d.screen.keys_only, d.screen.by_keys) = (true, true);
    let screen = d.draw();
    assert!(screen.contains("Answer in its terminal") && !screen.contains(&button) && screen.contains("Tab next button"), "{screen}");
    d.keys([Key::Down, Key::Up, Key::Enter]);
    assert!(d.screen.detail.is_some() && !d.shows("terminal"), "{}", d.draw());
    d.keys([Key::Esc]);
    d.screen.before = None;
    d.tap("WORKING"); // it does pass them on
    d.tap("‹ AGENTS");
    assert!(d.shows(&button) && !d.shows("Tab next button"));
}

#[test]
fn dark_windows_are_there_at_once() {
    let mut d = Desk::new();
    (d.screen.view, d.size) = (None, (50, 160));
    let screen = d.draw();
    assert!(screen.contains("Loading your agents") && screen.contains("█████") && !screen.contains("All dark"), "{screen}");
    assert_eq!(d.eyes().2, '▁'); // the cat still sleeps
}

#[test]
fn what_tab_chose_goes_with_its_page() {
    let mut d = phone((26, 46), "git push");
    d.keys([Key::Next]);
    (d.agents[1].group, d.agents[1].question) = (Group::Working, String::new());
    d.asks(&[]); // answered elsewhere: there is no button any more
    d.keys([Key::Enter]);
    assert!(d.screen.ask.is_none() && d.sent().is_empty());
    d.size = FULL;
    d.draw();
    d.keys([Key::Next, Key::Right]); // a wide window has letters for everything
    assert!(d.screen.finger.is_none() && d.screen.summary.is_none());
}

#[test]
fn whoever_turns_to_the_window_looks() {
    let mut d = Desk::new();
    let long_ago = clock::now() - 3000.0;
    (d.screen.kept.last, d.screen.noted) = (long_ago, long_ago);
    d.screen.say("Done", true);
    d.keys([Key::Look]);
    let last = d.screen.last();
    assert!(clock::now() - last < 5.0 && d.screen.unsaved() == Some(last));
    assert!(d.screen.absent() == Some(long_ago) && d.shows("Done")); // what happened meanwhile is still told
    d.keys([Key::Look]);
    assert!(d.screen.unsaved().is_none() && d.screen.next_change() <= NOTE); // not again right away, but without another key
    d.screen.written = d.screen.written.map(|at| at - 2.0 * NOTE);
    assert!(d.screen.unsaved().is_some());
    d.keys([Key::Look]);
    assert!(d.screen.unsaved().is_none()); // the time counts from the writing, not from the look that was written
}

#[test]
fn only_the_user_opens_whodo() {
    let begins = |last: f64, opened: bool| Screen::new(State { last, ..State::default() }, opened);
    let lately = clock::now() - 5.0;
    assert!(begins(lately, true).unsaved().is_some_and(|last| last > lately)); // even right after the last time
    let mut again = begins(lately, false); // it began anew by itself
    assert!(again.last() == lately && again.unsaved().is_none());
    assert_eq!(begins(0.0, false).absent(), None); // the last look could not be written down
}

#[test]
fn nothing_written_is_nothing_to_lose() {
    let mut d = Desk::new();
    d.letters("m");
    assert!(!d.screen.is_idle(|_| true));
    d.keys([Key::Esc]);
    assert!(d.screen.is_idle(|_| true));
    d.letters("mhi");
    d.keys([Key::Esc]);
    assert!(!d.screen.is_idle(|_| true));
}

#[test]
fn what_a_finger_hits_is_large_enough() {
    let mut d = phone((26, 46), "git push");
    let check = |d: &mut Desk, buttons: &[&str]| {
        let screen = d.draw();
        for text in buttons {
            let y = screen.lines().position(|l| l.contains(text)).unwrap_or_else(|| panic!("{text}\n{screen}")) as i32;
            let line = screen.lines().nth(y as usize).unwrap();
            let x = cells(&line[..line.find(text).unwrap()]) as i32;
            let hit =
                |y: i32| d.screen.zones.iter().find(|(line, from, to, _)| *line == y && (*from..*to).contains(&x)).map(|zone| &zone.3);
            let same = (y - 2..=y + 2).filter(|near| hit(*near) == hit(y)).count();
            assert!(hit(y).is_some() && same >= 3, "{text}\n{screen}");
        }
    };
    check(&mut d, &["Allow or deny", "Overview", "More"]);
    d.letters("a");
    check(&mut d, &["Allow", "Deny", "Later"]);
    d.keys([Key::Esc]);
    d.tap("WORKING");
    check(&mut d, &["w0"]);
    d.tap("Agent w0");
    check(&mut d, &["Stop", "Message"]);
}

#[test]
fn a_phone_of_any_size() {
    let long = "find . -name '*.ts' | xargs sed -i 's/old/new/g' && git commit -am 'Rename it everywhere' && git push origin main";
    for lang in [Lang::En, Lang::Tr] {
        for (h, w) in (12..60).step_by(7).flat_map(|h| (32..76).step_by(9).map(move |w| (h, w))) {
            let mut d = phone((h, w), long);
            crate::lang::set(lang);
            d.agents[0].name = "名前 a name that is much longer than any phone is wide, 名前".into();
            d.agents[3].stuck = true;
            d.look();
            for keys in ["", "a", "\u{1b}x", "\u{1b}m", "\u{1b}\n", "q,", "?", "qqo", "q/a", "\n", "\u{1b}\u{1b}cW名前W名前W名前W名前"]
            {
                for key in keys.chars() {
                    d.keys([match key {
                        '\u{1b}' => Key::Esc,
                        '\n' => Key::Enter,
                        c => Key::Char(c),
                    }]);
                }
                let screen = d.draw();
                assert!(screen.lines().all(|line| cells(line) < w as usize), "{h}×{w} {keys:?}\n{screen}");
                assert!(d.screen.zones.iter().all(|(y, from, to, _)| (0..h).contains(y) && from < to), "{h}×{w} {keys:?}");
            }
            let view = d.screen.view.clone().unwrap();
            for line in d.screen.home_lines(&view, w, h - 5) {
                assert!(line.is_clear(), "{h}×{w}\n{}", d.draw());
            }
            crate::lang::set(Lang::En);
        }
    }
}

#[test]
fn the_tab_tells_who_waits() {
    let mut d = Desk::new();
    assert_eq!((d.screen.title("whodo").as_str(), d.screen.calls()), ("🐈‍⬛ whodo", None));
    d.agents[1].group = Group::Needs;
    d.asks(&["rm -r secret"]);
    assert_eq!(d.screen.calls(), Some(("permission", "Agent b needs you.".into()))); // and no command
    assert!(d.screen.title("whodo").contains("1 needs you"));
}

#[test]
fn no_flood_of_notifications_hides_one() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    let one = d.agents[1].clone();
    d.agents.extend((0..7).map(|i| Agent { full: format!("f{i}"), name: format!("Flood {i}"), ..one.clone() }));
    d.look();
    d.look();
    d.agents.iter_mut().filter(|a| a.name.starts_with("Flood")).for_each(|a| a.group = Group::Needs);
    d.look();
    let texts = d.told();
    assert_eq!((texts.len(), texts.last().unwrap().as_str()), (5, "3 more need you: Flood 4, Flood 5, Flood 6"));
}

#[test]
fn whoever_needs_the_user_is_told_before_what_can_wait() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    d.look();
    (d.now.mem_free, d.now.disk_free) = (Some(5), 1.0);
    for (at, name) in [(0, "Zebra"), (1, "Map tiles")] {
        (d.agents[at].group, d.agents[at].doing, d.agents[at].name) = (Group::Needs, "Needs your permission".into(), name.into());
    }
    d.look();
    let low = ["Memory is low: Close an app or stop an agent", "Disk space is low: 1 GB left"];
    assert_eq!(d.told(), [&["Zebra: Needs your permission", "Map tiles: Needs your permission"][..], &low].concat());
}

#[test]
fn nobody_is_told_what_he_sees_himself() {
    // (what happens to the window, how long ago its user pressed a key, whether he is told)
    for (key, ago, is_told) in [(Key::Look, 0.0, false), (Key::Look, 90.0, true), (Key::Away, 0.0, true)] {
        let mut d = Desk::new();
        d.screen.kept.alerts = true;
        d.keys([Key::Look, key.clone()]);
        d.look();
        d.screen.kept.last -= ago;
        d.agents[1].group = Group::Needs;
        d.now.cut = vec![cut("Fix the cart")];
        d.look();
        assert_eq!(d.told().len(), if is_told { 2 } else { 0 }, "{key:?} {ago}");
        // What was not told because he saw it is no news once he is gone.
        d.keys([Key::Away]);
        d.look();
        assert!(d.told().is_empty());
    }
    // (what he does within a minute of its coming, whether he is told after that)
    for (key, is_told) in [(None, true), (Some(Key::Down), false), (Some(Key::Away), false), (Some(Key::Resize), true)] {
        let mut d = Desk::new();
        d.screen.kept.alerts = true;
        d.look();
        d.keys([Key::Look]);
        d.agents[1].group = Group::Needs;
        d.look();
        assert!(d.told().is_empty());
        d.keys(key.clone());
        d.screen.kept.last -= 90.0; // he has left his place, maybe without a word
        d.look();
        assert_eq!(d.told().len(), usize::from(is_told), "{key:?}");
        d.look();
        assert!(d.told().is_empty());
    }
}

/// Only what stands on the page in sight is known to the user.
#[test]
fn who_is_on_another_page_is_told_once_he_is_gone() {
    // (the size, the page that is open when somebody begins to ask, whether it says so)
    let pages = [(FULL, "", true), (FULL, "\n", false), (FULL, "?", false), (FULL, "o", true), (FULL, "w", true), ((36, 44), "", true)];
    for (size, keys, says) in pages.into_iter().chain([((36, 44), "\n", false), ((36, 44), ",", false), ((9, 60), "", true)]) {
        let mut d = Desk::new();
        d.screen.kept.alerts = true;
        (d.screen.selected, d.size) = (Some("c".into()), size);
        d.look();
        d.keys([Key::Look]);
        d.letters(keys);
        d.agents[1].group = Group::Needs;
        d.look();
        assert!(d.told().is_empty());
        d.keys([Key::Wheel(1), Key::Away]);
        d.look();
        assert_eq!(d.told().len(), usize::from(!says), "{size:?} {keys:?}");
    }
    // That one is gone is told on every page. Only whoever presses no key may not have read it.
    for (key, count) in [(Some(Key::Down), 0), (Some(Key::Away), 0), (None, 1)] {
        let mut d = Desk::new();
        d.screen.kept.alerts = true;
        d.keys([Key::Look]);
        d.now.cut = vec![cut("Fix the cart")];
        d.look();
        assert!(d.told().is_empty());
        d.read();
        d.keys(key.clone());
        d.screen.kept.last -= 90.0;
        d.look();
        d.look();
        assert_eq!(d.told().len(), count, "{key:?}");
    }
    // He has read of the first one, and not of the next.
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    d.keys([Key::Look]);
    for name in ["Fix the cart", "Draw the map"] {
        d.now.cut.push(cut(name));
        d.look();
    }
    assert!(d.shows("Fix the cart") && !d.shows("Draw the map"), "{}", d.draw());
    d.read();
    d.keys([Key::Down]);
    d.screen.kept.last -= 90.0;
    d.look();
    d.look();
    assert_eq!(d.told(), ["Draw the map: Ended in the middle of its work"]);
    // A page that is opened over another one hides it, and a phone shows only those that are searched for.
    for (size, keys, is_told) in [(FULL, "\n?", true), ((36, 44), "/Agent c\n", true), (FULL, "/Agent c\n", false)] {
        let mut d = Desk::new();
        d.screen.kept.alerts = true;
        d.size = size;
        d.look();
        d.keys([Key::Look]);
        d.letters(keys);
        d.agents[1].group = Group::Needs;
        d.look();
        d.keys([Key::Away]);
        d.look();
        assert_eq!(d.told().len(), usize::from(is_told), "{size:?} {keys:?}");
    }
    // What stood there before a tap led to another page he has seen.
    let mut d = phone((36, 44), "git push");
    d.screen.kept.alerts = true;
    d.keys([Key::Look]);
    d.agents[0].group = Group::Needs;
    d.look();
    d.screen.before = None;
    d.tap("More");
    assert!(d.screen.menu);
    d.keys([Key::Away]);
    d.look();
    assert!(d.told().is_empty());
    // While the terminal shows another computer nobody sees anything of this.
    let mut d = Desk::new();
    (d.screen.kept.alerts, d.screen.in_front, d.screen.is_lent) = (true, true, true);
    d.look();
    d.agents[1].group = Group::Needs;
    d.look();
    assert_eq!(d.told().len(), 1);
}

#[test]
fn a_computer_that_never_stops_hides_nobody() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    let of = |machine: &str, id: String, doing: String| Agent {
        machine: Some(machine.into()),
        full: id.clone(),
        name: id.clone(),
        doing,
        ..agent(&id, "needs")
    };
    let look = |d: &mut Desk, turn: usize, other: &[&str]| {
        let mut agents: Vec<Agent> = (0..6).map(|i| of("loud", format!("!{i}"), format!("Needs you {turn}"))).collect();
        agents.extend(other.iter().map(|id| of("calm", id.to_string(), "Needs you".into())));
        if turn == 0 {
            agents.clear();
        }
        let machine = |name: &str| MachineLook::of(name, "", Some(Snapshot::default().into()));
        let mut end = cut(&format!("End {turn}"));
        end.machine = Some("loud".into());
        let now = Snapshot { agents, cut: vec![end], ..Snapshot::default() };
        d.screen.looked(Ok(View { now, machines: vec![machine("loud"), machine("calm")] }));
        d.told()
    };
    for _ in 0..3 {
        look(&mut d, 0, &[]);
    }
    let first = look(&mut d, 1, &["Fix the cart"]);
    assert!(first.iter().any(|text| text.starts_with("Fix the cart · calm")), "{first:?}");
    d.screen.fail(Failure::Act("Could not stop X".into()));
    let rest: Vec<String> = (2..60).flat_map(|turn| look(&mut d, turn, &["Fix the cart"])).collect();
    assert!(rest.len() < 20, "{rest:?}");
    let last = look(&mut d, 60, &["Fix the cart", "Draw the map"]);
    assert!(last == ["Draw the map · calm: Needs you"], "{last:?}");
    // What was held back because of that is told once it is calm again.
    d.screen.rung.clear();
    let held = look(&mut d, 60, &["Fix the cart", "Draw the map"]);
    assert!(held[0] == "!0 · loud: Needs you 60" && held.last().unwrap().starts_with("2 more need you: "), "{held:?}");
    // What could not be done is still there, and what ended is no endless row of messages.
    assert!(d.screen.failures.len() <= 3, "{}", d.screen.failures.len());
    assert!(d.screen.failures.iter().any(|failure| matches!(failure, Failure::Act(text) if text == "Could not stop X")));
}

#[test]
fn nothing_is_done_where_whodo_only_watches() {
    let mut d = Desk::new();
    (d.agents[1].group, d.agents[1].question) = (Group::Needs, "git push".into());
    d.asks(&["git push"]);
    assert!(d.shows("a allow or deny") && d.shows("m message") && d.shows("x stop"), "{}", d.draw());
    (d.agents[1].watch_only, d.agents[1].machine) = (true, Some("studio".into()));
    for size in [FULL, (40, 50)] {
        d.size = size;
        d.look();
        // What it asks for is shown all the same.
        let page = d.draw();
        assert!(
            page.contains("git push")
                && ["allow or deny", "Allow or deny", "message", "Message", "stop", "Stop"].iter().all(|word| !page.contains(word)),
            "{page}"
        );
        for key in ["a", "m", "x"] {
            d.letters(key);
            assert!(d.screen.ask.is_none() && d.shows("whodo only watches studio"), "{}", d.draw());
        }
    }
    assert!(d.sent().is_empty());
}

#[test]
fn a_notification_is_sent_once_and_names_no_command() {
    let mut d = Desk::new();
    let mut told = |alerts: bool, change: fn(&mut Agent)| {
        d.screen.kept.alerts = alerts;
        change(&mut d.agents[1]);
        d.look();
        let texts = std::mem::take(&mut d.screen.tasks).into_iter().map(|task| match task {
            Task::Notify((title, text)) => format!("{title}: {text}"),
            other => panic!("{other:?}"),
        });
        texts.collect::<Vec<_>>()
    };
    let needs = |a: &mut Agent| (a.group, a.doing, a.question) = (Group::Needs, "Needs your permission".into(), "rm -r secret".into());
    let works = |a: &mut Agent| a.group = Group::Working;
    assert!(told(false, needs).is_empty()); // not asked for
    told(false, works);
    let texts = told(true, |a| {
        (a.group, a.name) = (Group::Needs, "Agent\u{1b}[2J b\nof mine".into());
    });
    assert!(texts.len() == 1 && texts[0].contains("b of mine: ") && !texts[0].contains(['\u{1b}', '\n']), "{texts:?}");
    assert!(!texts[0].contains("secret"));
    assert!(told(true, needs).is_empty() && told(true, |a| a.question = "ls".into()).is_empty() && told(true, works).is_empty());
    assert_eq!(told(true, needs).len(), 1);
}

#[test]
fn a_search_is_typed_like_anywhere_else() {
    let mut d = Desk::new();
    d.letters("/agent nobody");
    assert!(d.shows("Nothing matches"));
    d.keys([Key::DeleteWord]);
    let before = d.screen.selected.clone();
    d.keys([Key::Down]);
    assert!(d.screen.typing && d.screen.query.trim() == "agent" && d.screen.selected != before);
    d.keys([Key::Esc]);
    d.agents[0].stuck = true;
    d.look();
    d.letters("/stuck\n");
    assert!(!d.shows("Nothing matches") && !d.shows("Agent b"), "{}", d.draw());
}

#[test]
fn paging_leaves_out_no_line() {
    let lines = |d: &mut Desk| d.draw().lines().map(str::trim).filter(|line| line.len() > 9).map(str::to_owned).collect::<Vec<_>>();
    let mut d = Desk::new();
    d.size = (200, 110);
    d.letters("?");
    let all = lines(&mut d);
    let mut d = Desk::new();
    d.size = (24, 110);
    d.letters("?");
    let mut seen = lines(&mut d);
    for _ in 0..all.len() / 20 + 1 {
        d.keys([Key::PageDown]);
        seen.extend(lines(&mut d));
    }
    let missed: Vec<_> = all.iter().filter(|line| !seen.contains(line)).collect();
    assert!(all.len() > 60 && missed.is_empty(), "{missed:?}");
}

#[test]
fn how_to_leave_is_told_on_every_width() {
    let mut d = Desk::new();
    for w in 76..150 {
        d.size = (30, w);
        let last = d.draw().trim_end().lines().last().unwrap().to_owned();
        assert!(last.contains("q quit") && last.ends_with("? all keys"), "{w} {last}");
    }
}

#[test]
fn a_tab_tells_whether_whodo_is_sure() {
    let mut d = Desk::new();
    assert_eq!(d.screen.title("shop"), "🐈‍⬛ shop");
    d.agents[0].lost = true;
    d.look();
    assert_eq!(d.screen.title("shop"), "🐈‍⬛ ? · shop");
    d.agents[1].group = Group::Needs;
    d.look();
    assert_eq!(d.screen.title("shop"), "🐈‍⬛ 1 needs you · shop");
}

#[test]
fn the_window_of_the_selected_agent_has_a_roof_of_its_own() {
    for size in [(40, 120), (24, 80), (14, 80)] {
        let mut d = Desk::new();
        (d.size, d.screen.moved) = (size, true);
        d.agents[1].group = Group::Needs;
        for selected in ["a", "b", "c"] {
            d.screen.selected = Some(selected.into());
            d.look();
            let grid = d.grid();
            // A dark window has one that gets another color, a light gets one above it: in the lowest window there is no room for that.
            let (color, sign, below) = if selected == "b" { (Color::Head, '▄', 1) } else { (Color::Roof, '▀', 0) };
            let is_roof = |cell: &crate::canvas::Cell| cell.sign[0] != ' ' && matches!(cell.style.color, Color::Roof | Color::Head);
            let first =
                (0..grid.h).find_map(|y| Some((y, grid.row(y).iter().position(|cell| is_roof(cell) && cell.sign[0] == sign)? as i32)));
            if (selected, size.0) == ("b", 14) {
                assert!(first.is_none(), "{}", d.draw());
                continue;
            }
            let (y, x) = first.unwrap_or_else(|| panic!("{size:?} {selected}\n{}", d.draw()));
            assert_eq!(grid.row(y)[x as usize].style.color, color, "{size:?} {selected}");
            let window = d.screen.zones.iter().find(|(line, from, to, _)| *line == y + below && (*from..*to).contains(&x)).unwrap();
            assert_eq!(window.3, Hit::Row(selected.into()), "{size:?}");
            assert!(grid.row(y)[x as usize..window.2 as usize].iter().all(is_roof), "{size:?} {selected}\n{}", d.draw());
        }
    }
}

#[test]
fn no_answer_looks_more_usual_than_another() {
    for (lang, answers) in [(Lang::En, ["Allow", "Deny"]), (Lang::Tr, ["İzin ver", "Reddet"])] {
        for size in [(36, 44), (17, 36), (14, 34), (12, 32)] {
            let mut d = Desk::new();
            crate::lang::set(lang);
            d.size = size;
            d.asks(&["touch one"]);
            d.letters("a");
            d.later();
            let grid = d.grid();
            let look = |word: &str| {
                let (y, text) = (0..grid.h).map(|y| (y, grid.text(y))).rfind(|(_, text)| text.contains(word))?;
                let x = text[..text.find(word)?].chars().count();
                Some(grid.row(y)[x].style)
            };
            assert!(look(answers[0]).is_some() && look(answers[0]) == look(answers[1]), "{size:?}\n{}", d.draw());
        }
    }
    crate::lang::set(Lang::En);
}

#[test]
fn a_small_window_says_what_for() {
    let mut d = Desk::new();
    d.size = (9, 60);
    (d.agents[0].group, d.agents[0].question) = (Group::Needs, "git push origin release/2.4".into());
    d.look();
    assert!(d.shows("Agent a needs you.") && d.shows("git push origin release/2.4"), "{}", d.draw());
}

#[test]
fn todays_cost_is_that_of_omp() {
    let mut d = Desk::new();
    d.now.today = Some(71.1);
    d.look();
    assert!(d.shows("omp today $71.10"));
    d.now.omp = false; // nobody else tells
    d.look();
    assert!(!d.shows("omp today") && d.shows("Disk"));
}

#[test]
fn choices_are_saved() {
    let mut d = Desk::new();
    d.letters("sn");
    assert!(matches!(d.screen.tasks[..], [Task::Save(Choice::Sort(1)), Task::Save(Choice::Alerts(true))]));
    assert_eq!(d.screen.press(Key::Char('l'), 40, 120), Flow::Speak(Lang::Tr));
}

#[test]
fn enter_opens_details_and_q_goes_back() {
    let mut d = Desk::new();
    d.letters("\n");
    assert!(d.shows("Agent b") && d.shows("RESOURCES"));
    d.letters("q");
    assert!(d.screen.detail.is_none());
    d.letters("?q");
    assert_eq!(d.screen.press(Key::Char('q'), 40, 120), Flow::Quit);
}

#[test]
fn projects_are_named_where_there_is_room_and_several() {
    let mut d = Desk::new();
    for (width, shown) in [(200, true), (120, true), (156, false), (90, false)] {
        d.size = (34, width);
        (0..d.agents.len()).for_each(|i| d.agents[i].project = format!("proj{i}"));
        d.look();
        assert_eq!(d.shows("Project"), shown, "{width}");
        assert!(d.shows("Memory"));
        d.agents.iter_mut().for_each(|a| a.project = "same".into());
        d.look();
        assert!(!d.shows("Project"));
    }
    d.size = (34, 120);
    d.agents[0].project = "p".repeat(90); // a long name leaves room for what the agent does
    d.look();
    assert!(d.shows("Project") && d.shows("Doing") && !d.shows(&"p".repeat(25)));
}

#[test]
fn subagents_at_work_are_seen_beside_the_list() {
    let mut d = Desk::new();
    d.size = (34, 156);
    d.agents[1].note = "a long reply ".repeat(60);
    (d.agents[1].subagents, d.agents[1].subs_total) = ((1..=8).map(|i| format!("Helper {i}")).collect(), 12);
    d.look();
    assert!(d.shows("SUBAGENTS") && d.shows("8 working, 12 in total") && d.shows("Helper 5") && d.shows("+3"));
    assert!(!d.shows("Helper 6"));
    d.agents[1].subagents.truncate(6); // one more line instead of "+1"
    d.look();
    assert!(d.shows("Helper 6") && !d.shows("+1"));
    d.agents[1].subagents.clear();
    d.look();
    assert!(!d.shows("SUBAGENTS"));
}

#[test]
fn an_answer_on_its_way_is_not_asked_for_again() {
    let mut d = Desk::new();
    d.asks(&["touch one"]);
    d.letters("a");
    d.later();
    d.letters("y");
    let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
    d.asks(&[]); // Paseo did not tell its requests this time
    d.asks(&["touch one"]);
    d.letters("a");
    assert!(d.screen.ask.is_none());
    d.screen.acted(*ask, Outcome::Done);
    d.asks(&["touch one"]); // still listed
    d.letters("a");
    assert!(d.screen.ask.is_none());
    d.asks(&[]);
    assert!(d.screen.answered.is_empty());
}

#[test]
fn a_question_always_names_the_whole_machine() {
    let mut d = Desk::new();
    let name = "production-frankfurt-database-east-00001"; // 40, the longest there is
    d.agents[1].machine = Some(name.into());
    d.asks(&["touch one"]);
    for (h, w) in [(12, 32), (20, 50), (30, 120)] {
        d.size = (h, w);
        for key in ["a", "x"] {
            d.letters(key);
            d.later();
            let screen: String = d.draw().lines().map(str::trim).collect();
            let yes = if w >= super::PHONE {
                "y yes"
            } else if key == "a" {
                "Allow"
            } else {
                "Stop"
            };
            assert!(screen.contains(name) && screen.contains(yes), "{w} {key}: {screen}");
            d.keys([Key::Esc]);
        }
    }
}

#[test]
fn a_silent_paseo_is_told_on_every_window() {
    let mut d = Desk::new();
    let mut view = View { now: Snapshot { agents: d.agents.clone(), time: "12:00:00".into(), ..Snapshot::default() }, machines: vec![] };
    for size in [(10, 80), (12, 32), (40, 156)] {
        d.size = size;
        view.now.off = crate::model::Off::Broken;
        d.screen.looked(Ok(view.clone()));
        assert!(d.draw().lines().next().unwrap().contains("Paseo is not responding"), "{size:?}");
        view.now.off = crate::model::Off::No;
        d.screen.looked(Ok(view.clone()));
        assert!(!d.shows("not responding"));
    }
}

#[test]
fn machines_with_problems_are_never_silently_left_out() {
    let mut d = Desk::new();
    let look = |off| Some(std::sync::Arc::new(Snapshot { off, ..Snapshot::default() }));
    let machine = |i: i32, off| MachineLook::of(&format!("a-very-long-machine-{i}"), "", look(off));
    use crate::model::Off;
    let now = Snapshot { agents: d.agents.clone(), ..Snapshot::default() };
    d.size = (12, 32);
    d.screen.looked(Ok(View { now: now.clone(), machines: vec![machine(1, Off::No), machine(2, Off::Broken)] }));
    assert!(d.shows("problem"));
    let silent = MachineLook::of("a-very-long-machine-1", "Paseo is not responding", None);
    d.screen.looked(Ok(View { now: now.clone(), machines: vec![silent] }));
    assert!(d.shows("problem"));
    let machines = (1..=5).map(|i| machine(i, if i < 4 { Off::Broken } else { Off::No })).collect();
    d.screen.looked(Ok(View { now, machines }));
    assert!(d.shows("problems: 3"));
    d.size = (40, 100); // room for more, but not for all
    let machines = (1..=14).map(|i| machine(i, if i < 11 { Off::Broken } else { Off::No })).collect();
    d.screen.looked(Ok(View { now: Snapshot::default(), machines }));
    assert!(d.shows("not shown: 6, problems: 2"), "{}", d.draw());
}

#[test]
fn whoever_needs_the_user_comes_first() {
    let push = "git push origin release/2.4 && git push origin --tags && gh release create v2.4 --notes-file notes.md";
    for (size, most) in [((20, 48), 3), ((16, 40), 2), ((24, 80), 5), ((14, 92), 4)] {
        let mut d = Desk::new();
        d.size = size;
        d.agents[1].group = Group::Needs;
        d.agents[1].question = push.into();
        d.asks(&[push]);
        d.keys([Key::Up, Key::Up]);
        let screen = d.draw();
        let line = screen.lines().position(|line| line.contains("Agent b")).unwrap();
        assert!(line <= most, "{size:?}: {line}\n{screen}");
        // All of it can be read right there.
        let flat = screen.split_whitespace().filter(|word| *word != "▌").collect::<Vec<_>>().join(" ");
        assert!(flat.contains(push), "{size:?}\n{screen}");
    }
}

#[test]
fn a_tap_never_hits_what_has_just_moved_there() {
    let mut d = Desk::new();
    d.size = (20, 48);
    d.look();
    let row = |d: &mut Desk, name: &str| d.draw().lines().position(|l| l.contains(name)).unwrap() as i32;
    let b = row(&mut d, "Agent b");
    d.agents[2].group = Group::Needs; // c comes to the top, and the others move down
    d.look();
    d.keys([Key::Tap(20, b)]);
    assert!(d.screen.detail.is_none());
    d.screen.before.as_mut().unwrap().1 -= 1.0; // the user has seen it
    let b = row(&mut d, "Agent b");
    d.keys([Key::Tap(20, b)]);
    assert_eq!((d.screen.selected.as_deref(), d.screen.detail.is_some()), (Some("b"), true));
}

#[test]
fn a_question_ends_with_its_request() {
    let mut d = Desk::new();
    d.agents[1].group = Group::Needs;
    d.asks(&["touch one"]);
    d.letters("a");
    d.later();
    d.agents[1].requests.clear(); // Paseo may fail to tell its requests for a moment
    d.look();
    assert!(d.screen.ask.is_some());
    d.agents[1].group = Group::Working; // answered elsewhere
    d.look();
    assert!(d.screen.ask.is_none() && d.shows("no longer asks"));
    d.letters("y");
    assert!(d.sent().is_empty());
    d.agents[1].group = Group::Needs;
    d.asks(&["touch one"]);
    d.letters("a");
    d.agents[1].lost = true; // without a connection nobody knows
    d.agents[1].requests.clear();
    (0..5).for_each(|_| d.look());
    assert!(d.screen.ask.is_some());
}

#[test]
fn no_answer_is_missing_on_the_smallest_window() {
    for lang in [Lang::En, Lang::Tr] {
        let mut d = Desk::new();
        crate::lang::set(lang);
        d.size = (12, 32);
        d.asks(&["touch one"]);
        d.letters("a");
        let screen = d.draw();
        let last: String = screen.lines().skip(10).collect::<Vec<_>>().join(" ");
        assert!([tx("Allow"), tx("Deny"), tx("Later")].iter().all(|word| last.contains(word)), "{screen}");
        crate::lang::set(Lang::En);
    }
}

#[test]
fn an_agent_of_opencode_takes_orders() {
    let mut d = Desk::new();
    let a = &mut d.agents[1];
    (a.alone, a.tool, a.full, a.pid) = (true, "opencode".into(), "ses_b".into(), Some(5));
    d.size = (40, 170);
    d.asks(&["touch one"]);
    d.agents[1].requests[0].id = "ses_child/per_1".into(); // one of its subagents asks
    d.agents[1].group = Group::Needs;
    d.look();
    d.keys([Key::Up, Key::Up]);
    assert!(d.shows("a allow or deny") && d.shows("m message") && d.shows("x stop") && d.shows("p go to its terminal"));
    d.letters("a");
    d.later();
    d.letters("y");
    assert_eq!(d.sent(), ["opencode allow ses_child/per_1"]);
    d.agents[1].requests.clear();
    d.look();
    d.letters("m/go on\n");
    d.later();
    d.letters("yx");
    assert!(!d.shows("stop, too.") && !d.shows("stops, too."));
    for (count, text) in [(1, "Its subagent stops, too."), (2, "Its 2 subagents stop, too.")] {
        d.keys([Key::Esc]);
        d.agents[1].subagents = vec!["helper".into(); count];
        d.look();
        d.letters("x");
        assert!(d.shows(text));
    }
    d.later();
    d.letters("y");
    assert_eq!(d.sent(), ["opencode queue ses_b --prompt=/go on", "opencode stop ses_b"]);
    // One that gave up has nothing left to stop, only to be told to go on.
    d.agents[1].subagents.clear();
    d.agents[1].doing = "Failed and stopped".into();
    d.screen.said_until = 0.0;
    d.look();
    assert!(d.shows("m message") && !d.shows("x stop"));
    d.letters("x");
    assert!(d.screen.ask.is_none() && d.shows("It is not running"));
    d.agents[1].doing = "Waiting for you".into();
    // What a question is answered with is chosen in its window. With two of them nobody knows in which.
    d.agents[1].question = "Which color?".into();
    d.screen.said_until = 0.0;
    d.look();
    assert!(d.shows("p answer in its terminal") && d.shows("m message") && !d.shows("a allow"));
    d.letters("a");
    assert!(d.screen.ask.is_none() && d.shows("Press p to go there"));
    d.screen.said_until = 0.0;
    (d.agents[1].pid, d.agents[1].near) = (None, vec![5, 6]);
    d.look();
    assert!(!d.shows("p answer"));
    d.agents[1].near = vec![6];
    d.look();
    d.screen.tasks.clear();
    d.letters("p");
    assert!(matches!(d.screen.tasks[..], [Task::GoTo(6)]));
    // Its app opens the very session; without a window it is told how to open one.
    d.agents[1].app = "OpenCode".into();
    d.look();
    d.screen.tasks.clear();
    d.letters("p");
    let Some(Task::Open(link, text)) = d.screen.tasks.pop() else { panic!() };
    assert_eq!(link, "opencode://session/ses_b");
    d.screen.not_opened(&text);
    assert!(d.shows("Could not open OpenCode on this computer"));
    (d.agents[1].app, d.agents[1].near) = (String::new(), vec![]);
    d.look();
    d.letters("p");
    assert!(d.shows("opencode -s ses_b"));
    // Its question waits nowhere but in OpenCode, and on another computer it is the same.
    d.letters("a");
    assert!(d.shows("Answer in OpenCode") && !d.shows("terminal. Press"));
    d.agents[1].machine = Some("server".into());
    d.look();
    d.letters("p");
    assert!(d.shows("It runs in OpenCode, server"));
    d.size = (40, 46);
    assert!(d.shows("Answer in OpenCode"), "{}", d.draw());
}

#[test]
fn a_question_that_opencode_mini_ends_with() {
    let mut d = Desk::new();
    let a = &mut d.agents[2];
    (a.alone, a.tool, a.asks, a.quiet) = (true, "opencode".into(), "Shall I push it?".into(), 60);
    d.look();
    assert!(!d.shows("MAY NEED YOU")); // it was opened there
    let asks_again = |a: &mut Agent, ago: i64| a.asks_at = Some(clock::stamp_of(clock::now() as i64 - ago));
    d.agents[2].blind = true;
    asks_again(&mut d.agents[2], 50);
    d.look();
    assert!(d.shows("MAY NEED YOU") && d.shows("Shall I push it?"));
    // Whoever has looked at it in OpenCode is not asked again while a script goes on, and whoever has not is.
    (d.agents[2].blind, d.agents[2].group) = (false, Group::Working);
    d.look();
    assert!(!d.shows("MAY NEED YOU"));
    d.agents[2].new = true;
    asks_again(&mut d.agents[2], 40);
    d.look();
    assert!(d.shows("MAY NEED YOU"));
}

#[test]
fn what_an_edit_changes_is_told_by_its_color() {
    let mut d = Desk::new();
    let change = "cart.ts\n@@ -1,2 +1,2 @@\n one\n-two\n+three";
    let colors = |d: &mut Desk| {
        let grid = d.grid();
        let line = |text: &str| (0..d.size.0).rev().find(|y| grid.text(*y).trim_start().starts_with(text)).unwrap();
        ["one", "-two", "+three"].map(|text| {
            let row = grid.row(line(text));
            row.iter().find(|cell| cell.sign[0] != ' ').unwrap().style.color
        })
    };
    for size in [FULL, (30, 40)] {
        d.size = size;
        d.asks(&[change]);
        d.letters("a");
        let plain = colors(&mut d);
        assert!(plain.iter().all(|color| *color == plain[0])); // a command may begin like that too
        d.keys([Key::Esc]);
        d.agents[1].requests[0].tool = "edit".into();
        d.look();
        d.letters("a");
        let [same, gone, new] = colors(&mut d);
        assert!(same != gone && gone != new && new != same, "{size:?}");
        d.keys([Key::Esc]);
    }
}

#[test]
fn a_new_user_can_read_all_of_the_first_screen() {
    for size in [(12, 32), (20, 48), (24, 80), (40, 120), (40, 180)] {
        let mut d = Desk::new();
        (d.size, d.screen.welcome) = (size, true);
        d.agents.clear();
        d.look();
        let flat = d.draw().split_whitespace().collect::<Vec<_>>().join(" ").replace(" │", "");
        assert!(flat.contains("after their first message.") && !flat.contains("Select an agent"), "{size:?} {flat}");
    }
}

#[test]
fn p_is_offered_only_where_it_leads_somewhere() {
    let mut d = Desk::new();
    let a = &mut d.agents[1];
    (a.alone, a.pid, a.group, a.question) = (true, Some(5), Group::Needs, "git push".into());
    d.look();
    d.keys([Key::Up, Key::Up]);
    assert!(d.shows("p answer in its terminal"));
    d.agents[1].pid = None;
    d.look();
    assert!(!d.shows("p answer"));
    // A chat in an app is answered there.
    (d.agents[1].app, d.agents[1].near) = ("ChatGPT".into(), vec![7]);
    d.look();
    assert!(d.shows("p answer in ChatGPT"));
    d.screen.tasks.clear();
    d.letters("p");
    assert!(matches!(d.screen.tasks[..], [Task::GoTo(7)]));
    d.letters("m");
    assert!(d.shows("Write to it in ChatGPT. Press p to go there"));
    d.agents[1].app.clear();
    d.look();
    d.letters("p");
    assert!(d.shows("Its terminal is not known"));
    (d.agents[1].pid, d.agents[1].machine) = (Some(5), Some("studio".into()));
    d.look();
    assert!(!d.shows("p answer"));
    (d.agents[1].can_be_visited, d.screen.said_until) = (true, 0.0);
    d.look();
    assert!(d.shows("p answer in its terminal"));
    let a = &mut d.agents[1];
    (a.alone, a.lost, a.machine) = (false, true, None);
    d.asks(&["touch one"]);
    assert!(!d.shows("a allow or deny"));
    d.letters("a");
    assert!(d.screen.ask.is_none());
}

#[test]
fn a_tap_while_searching_is_no_letter() {
    let mut d = Desk::new();
    d.size = (20, 48);
    d.letters("/");
    let line = d.draw().lines().position(|l| l.contains("IDLE")).unwrap() as i32;
    d.keys([Key::Tap(5, line)]);
    assert!(d.screen.query.is_empty() && !d.screen.typing);
}

/// What stands in the windows, in every size that has any.
#[test]
fn a_light_is_on_where_somebody_needs_the_user() {
    let mut d = Desk::new();
    let (first, second) = (d.agents[0].name.clone(), d.agents[1].name.clone());
    // Where the cat is, and how many others may need the user too.
    let seen = |d: &mut Desk| {
        let grid = d.grid();
        let has = |color, sign| grid.cells.iter().filter(|cell| cell.style.color == color && cell.sign[0] == sign).count();
        let cat = match () {
            () if has(Color::Cat, ' ') > 0 => "in the light",
            () if grid.cells.iter().any(|cell| cell.style.color == Color::Glint) => "wonders",
            () if has(Color::Eyes, '▄') + has(Color::Eyes, '▀') == 2 => "only its eyes",
            () if has(Color::Eyes, '▂') + has(Color::Eyes, '▔') == 2 => "narrow eyes",
            () => "",
        };
        // A narrow window has a letter, a wider one a drawing: its point stands alone, above the floor.
        let row = |y: i32| grid.row(y).iter().map(|cell| cell.style.color == Color::Glow).collect::<Vec<_>>();
        let points = (0..grid.h).map(|y| row(y).split(|glows| !glows).filter(|run| !run.is_empty()).count()).max().unwrap_or(0);
        (cat, has(Color::Eyes, '?') + points - usize::from(cat == "wonders"))
    };
    for size in [(60, 220), (60, 150), (40, 100), (30, 100), (24, 80), (14, 76), (9, 40), (4, 60)] {
        (d.size, d.agents) = (size, vec![agent("a", "working"), agent("b", "working"), agent("c", "idle")]);
        let is = |d: &mut Desk, text: &str, windows| {
            d.look();
            d.screen.touched = None; // it may blink right now
            let screen = d.draw().split_whitespace().collect::<Vec<_>>().join(" "); // it may take two lines
            assert!(screen.contains(text), "{size:?} {text}\n{}", d.draw());
            assert_eq!(seen(d), windows, "{size:?} {text}\n{}", d.draw());
        };
        is(&mut d, "obody needs you.", ("only its eyes", 0)); // with the name of the cat, where that has room
        d.agents[0].stuck = true;
        is(&mut d, &format!("All dark, but have a look at {first}."), ("only its eyes", 0));
        // They look out of the window of that one.
        let grid = d.grid();
        let eye = (0..grid.h).find_map(|y| Some((y, grid.row(y).iter().position(|cell| cell.style.color == Color::Eyes)? as i32)));
        let (y, x) = eye.unwrap();
        let whose = d.screen.zones.iter().find(|(line, from, to, _)| *line == y && (*from..*to).contains(&x));
        assert!(whose.is_none_or(|(.., hit)| *hit == Hit::Row("a".into())), "{size:?}"); // the smallest one takes no taps
        (d.agents[1].group, d.agents[1].doing) = (Group::Waiting, "State unknown".into());
        is(&mut d, &format!("{second} may need you."), ("wonders", 0));
        d.agents[2].asks = "Shall I push it?".into();
        d.agents[2].asks_at = Some(clock::stamp_of(clock::now() as i64 - i64::from(size.0 + size.1)));
        d.agents[2].new = true;
        is(&mut d, "2 agents may need you.", ("wonders", 1));
        d.agents[1].group = Group::Working;
        is(&mut d, "Agent c has a question for you.", ("wonders", 0));
        d.agents[0].group = Group::Needs;
        is(&mut d, &format!("{first} needs you."), ("in the light", 1));
        d.agents[1].group = Group::Needs;
        is(&mut d, "2 agents need you.", ("in the light", 1));
        d.agents[1].lost = true; // nobody knows whether it still does
        is(&mut d, &format!("{first} needs you."), ("in the light", 2));
        d.agents[0].lost = true;
        d.agents[2].asks.clear();
        is(&mut d, "2 agents may need you.", ("wonders", 1));
        d.agents[0].group = Group::Working;
        d.agents[1].group = Group::Working;
        is(&mut d, "Nochka cannot see everyone right now.", ("narrow eyes", 0));
        // What was read and not answered is no alarm, but not nothing either.
        d.agents[2].asks = "Shall I push it?".into();
        (d.agents[0].lost, d.agents[1].lost, d.agents[0].stuck, d.agents[2].new) = (false, false, false, false);
        (d.agents[2].alone, d.agents[1].asks) = (false, String::new());
        is(&mut d, "All dark, but Agent c still waits for your answer.", ("only its eyes", 0));
        // One that is gone has no window, but the cat is still there.
        d.agents[2].asks.clear();
        d.screen.failures.push_back(Failure::Cut(vec![cut("Fix the cart")]));
        is(&mut d, "ended in the middle of its work.", ("only its eyes", 0));
        d.screen.failures.clear();
        d.agents.clear();
        is(&mut d, "All dark. Nobody is here.", ("only its eyes", 0));
    }
    d.agents = vec![agent("a", "needs")];
    d.size = (12, 100); // no room for windows, but for the words
    d.look();
    assert!(d.shows("Agent a needs you.") && seen(&mut d) == ("", 0));
}

#[test]
fn the_first_line_leaves_out_what_matters_least() {
    let mut d = Desk::new();
    d.size = (24, 80);
    d.agents = ["a", "b", "c", "d"].map(|id| agent(id, "working")).into();
    d.agents[0].group = Group::Needs;
    d.agents[0].name = "Release notes for the next version".into();
    d.agents[1].stuck = true;
    let first = |d: &mut Desk| {
        d.look();
        d.draw().lines().next().unwrap().to_owned()
    };
    assert!(first(&mut d).contains("Release notes for the next version needs you.   1 may be stuck"));
    // Where the words have no room, the marks of the list say it.
    (d.agents[2].group, d.agents[2].doing) = (Group::Waiting, "State unknown".into());
    let line = first(&mut d);
    assert!(line.contains("needs you.   1 may need you   ! 1") && !line.contains("working"), "{line}");
    d.size = (30, 110);
    assert!(first(&mut d).contains("needs you.   1 may need you   1 may be stuck   2 working"));
    // A name of the usual length is whole, one that is a whole message is not.
    (d.agents[0].group, d.agents[1].stuck, d.agents[2].group) = (Group::Working, false, Group::Working);
    d.agents[3] = Agent { group: Group::Idle, asks: "Shall I push it?".into(), name: "Tax rules for 2027".into(), ..d.agents[3].clone() };
    d.screen.read.extend(d.agents[3].endings());
    assert!(first(&mut d).contains("All dark, but Tax rules for 2027 still waits for your answer.   3 working"), "{}", d.draw());
    d.agents[3].name = "Go through every page of the shop and write down what is wrong".into();
    assert!(first(&mut d).contains("Go through every page of the shop and… what is wrong still waits for your answer."), "{}", d.draw());
    // On a phone the list says so too, among those that are done.
    (d.size, d.agents[3].name) = ((36, 44), "Tax rules for 2027".into());
    d.look();
    assert!(d.draw().lines().any(|line| line.contains("Tax rules for 2027") && line.ends_with("Has a question")), "{}", d.draw());
}

#[test]
fn what_was_done_is_told_on_its_own_page() {
    let mut d = Desk::new();
    d.letters("mhi\n");
    d.later();
    d.letters("y");
    let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
    d.screen.acted(*ask, Outcome::Done);
    d.keys([Key::Down]);
    assert!(d.shows("Message sent"), "{}", d.draw());
    d.letters("w"); // which has its own keys on that line
    assert!(!d.shows("Message sent") && d.shows("Esc back"), "{}", d.draw());
}

#[test]
fn a_phone_tells_what_has_room() {
    let mut d = Desk::new();
    d.agents = ["a", "b", "c", "d", "e"].map(|id| agent(id, "working")).into();
    d.agents[4].group = Group::Idle;
    d.now.shared = vec![("/shop/api.ts".into(), vec!["Agent a".into(), "Search results page".into()])];
    d.screen.kept.last = clock::now() - 7200.0;
    let ended = clock::stamp_of(clock::now() as i64 - 600) + ".000Z";
    (d.agents[4].ended, d.agents[4].quiet, d.agents[4].new) = (Some(ended), 600, true);
    // What matters most comes first, in one line if there is no room for two.
    let seen = (12..40).map(|h| {
        d.size = (h, 44);
        d.look();
        [d.shows("! Same file"), d.shows("and Search results page"), d.shows("✓ 1 finished")]
    });
    let mut seen: Vec<_> = seen.collect();
    seen.dedup();
    assert_eq!(seen, [[false; 3], [true, false, false], [true, true, false], [true; 3]]);
}

#[test]
fn a_question_that_was_read_is_not_lost_among_later_results() {
    let mut d = asked(10);
    d.screen.kept.idle = false;
    d.keys([Key::Enter, Key::Esc, Key::Up, Key::Up]);
    for i in 0..8 {
        let later = Agent { alone: true, new: true, quiet: i, ended: d.agents[2].ended.clone(), ..agent(&format!("later-{i}"), "idle") };
        d.agents.push(later);
    }
    d.look();
    assert!(d.shows("All dark, but Agent c still waits for your answer.") && d.shows("Asks: Shall I push it?"), "{}", d.draw());
    assert!(!d.shows("later-7")); // only the latest of the others are shown
}

/// The third one, in a terminal, ended with a question so many minutes ago.
fn asked(minutes: i64) -> Desk {
    let mut d = Desk::new();
    let ended = clock::stamp_of(clock::now() as i64 - 60 * minutes) + ".000Z";
    let a = &mut d.agents[2];
    (a.alone, a.pid, a.asks, a.doing) = (true, Some(5), "Shall I push it?".into(), "Done, your turn (now)".into());
    (a.ended, a.quiet) = (Some(ended), 60 * minutes);
    d.look();
    d.screen.selected = Some("c".into());
    d
}

/// Whether that one may need the user, which every part of the screen has to say.
fn may_need(d: &mut Desk) -> bool {
    d.look();
    assert!(d.shows("Asks: Shall I push it?")); // the list tells it in any case
    let (says, apart) = (d.shows("Agent c has a question for you."), d.shows("? MAY NEED YOU 1"));
    assert!(says == apart && says != (d.shows("nobody needs you.") || d.shows("c still waits for your answer.")), "{}", d.draw());
    says
}

#[test]
fn a_question_counts_until_it_was_read() {
    let mut d = asked(1);
    assert!(may_need(&mut d));
    d.keys([Key::Enter]);
    // Nothing moves while it is read, so the next one is still the one that follows it.
    assert!(d.shows("ASKS YOU") && d.shows("? Has a question") && d.shows("1 / 3"));
    d.keys([Key::Down]);
    assert_eq!(d.screen.selected.as_deref(), Some("a"));
    d.keys([Key::Esc]);
    assert!(!may_need(&mut d));
    // It is still open, and found by the words that the screen has for it.
    d.letters("/has a question\n");
    assert!(d.shows("Agent c") && !d.shows("Agent a"), "{}", d.draw());
    d.keys([Key::Esc]);
    // It stays read whatever goes on in the background, and where one look did not find it.
    d.agents[2].ended = Some("2026-02-02T00:00:00Z".into());
    assert!(!may_need(&mut d));
    let gone = d.agents.pop().unwrap();
    d.look();
    d.agents.push(Agent { asks: String::new(), group: Group::Waiting, ..gone.clone() });
    d.look();
    d.agents[2] = gone;
    assert!(!may_need(&mut d));
    // A subagent that goes on is no answer.
    d.agents[2].group = Group::Working;
    assert!(!may_need(&mut d) && !may_need(&mut d));
    // The same question after an answer is a new one.
    d.agents[2].asks.clear();
    d.look();
    (d.agents[2].group, d.agents[2].asks) = (Group::Idle, "Shall I push it?".into());
    assert!(!may_need(&mut d));
    d.agents[2].asks_at = Some(clock::stamp_of(clock::now() as i64));
    assert!(may_need(&mut d));
    d.letters("o");
    d.look();
    assert!(d.shows("? MAY NEED YOU 1") && d.shows("Shall I push it?"));
    d.letters("o");
    assert!(!may_need(&mut d));
    // Paseo knows whether its result was opened there. What he has read there he knows, also once it has gone on by itself.
    d = asked(3);
    (d.agents[2].alone, d.agents[2].new) = (false, true);
    d.agents[2].asks_at = Some("2026-02-02T00:00:00Z".into());
    d.look();
    let asked_at = clock::now() as i64 - 180;
    for (new, later, news) in [(true, 0, true), (false, 0, false), (true, 0, false), (true, 5, true)] {
        d.agents[2].new = new;
        d.agents[2].asks_at = Some(clock::stamp_of(asked_at + later));
        assert_eq!(may_need(&mut d), news, "{new} {later}");
        d.look();
    }
    // That it is new may be told a moment later.
    d.agents[2].new = false;
    d.agents[2].asks_at = Some(clock::stamp_of(asked_at + 90));
    assert!(!may_need(&mut d));
    d.agents[2].new = true;
    assert!(may_need(&mut d));
}

#[test]
fn a_question_is_open_until_somebody_writes() {
    // It has asked half an hour ago, and has gone on by itself since.
    let mut d = asked(1);
    let since = |minutes: i64| Some(clock::stamp_of(clock::now() as i64 - 60 * minutes) + ".000Z");
    (d.agents[2].asks_at, d.agents[2].went_on) = (since(30), 29 * 60);
    d.agents[2].doing = "Done, your turn (1 min ago)".into();
    d.look();
    d.letters("o");
    let when = clock::moment(d.agents[2].ended.as_ref().unwrap()) - 29 * 60;
    assert!(d.draw().contains(&clock::hour_minute(when)), "{}", d.draw());
    d.letters("o");
    d.keys([Key::Enter]);
    assert!(d.shows("Has a question  30 min ago"), "{}", d.draw());
    // For an hour, however often it goes on.
    let mut d = asked(1);
    for (minutes, asks) in [(59, true), (61, false)] {
        (d.agents[2].asks_at, d.agents[2].went_on) = (since(minutes), 60 * (minutes - 1));
        d.look();
        assert_eq!(d.shows("? MAY NEED YOU 1"), asks, "{minutes}");
    }
    // Once it was read, only what it has left is news; but not while the question is open. The overview tells both.
    let mut d = with_yarn(FULL);
    (d.agents[7].asks, d.agents[7].asks_at) = ("Shall I push it?".into(), since(20));
    d.look();
    d.letters("o");
    assert!(d.shows("? MAY NEED YOU 1") && !d.shows("LEFT UNFINISHED"), "{}", d.draw());
    d.letters("oo");
    assert!(!d.shows("MAY NEED YOU") && d.shows("◕ LEFT UNFINISHED 1"), "{}", d.draw());
    d.letters("o");
    for minutes in [20, 70] {
        (d.agents[7].quiet, d.agents[7].ended) = (60, since(1));
        (d.agents[7].asks_at, d.agents[7].went_on) = (since(minutes), 60 * (minutes - 1));
        d.agents[7].unfinished.pop();
        d.look();
        assert!(!d.shows("MAY NEED YOU") || minutes == 20);
        assert_eq!(d.shows("LEFT UNFINISHED"), minutes == 70, "{}", d.draw());
        d.agents[7].unfinished.push("Ask for the key".into());
    }
}

#[test]
fn a_question_is_read_only_where_it_was_in_sight() {
    // Far below in the overview.
    let mut d = asked(1);
    d.size = (12, 100);
    d.agents.extend((0..9).map(|i| agent(&format!("{i}"), "needs")));
    d.look();
    let waits = |d: &Desk| d.screen.section(&d.agents[2]) == Section::Maybe;
    d.letters("oo");
    assert!(waits(&d));
    d.agents.extend((0..9).map(|i| Agent { note: "Done.".into(), quiet: 99, ..agent(&format!("i{i}"), "idle") }));
    d.agents.iter_mut().filter(|a| a.id.starts_with('i')).for_each(|a| a.ended.clone_from(&asked(2).agents[2].ended));
    d.look();
    d.letters("o");
    d.keys([Key::End]); // past it
    d.letters("o");
    assert!(waits(&d));
    d.letters("o");
    d.keys([Key::PageDown, Key::PageDown, Key::PageDown]);
    d.letters("o");
    assert!(!waits(&d));
    // The reason why it looks stuck does not take the place of what it asks.
    let mut d = asked(1);
    (d.agents[2].group, d.agents[2].stuck, d.agents[2].doing) = (Group::Waiting, true, "Stopped, no jobs running".into());
    d.look();
    d.letters("o");
    assert!(d.shows("Shall I push it?") && !d.shows("MAY BE STUCK"));
    d.letters("o");
    assert!(!waits(&d));
    d.letters("o");
    assert!(d.shows("! MAY BE STUCK 1"));
    // Only a key that leads to it.
    let mut d = asked(1);
    d.agents[2].machine = Some("studio".into());
    d.look();
    d.letters("p");
    assert!(d.shows("It runs in a terminal on studio") && waits(&d));
    d.agents[2].machine = None;
    d.look();
    d.letters("p");
    assert!(matches!(d.screen.tasks[..], [Task::GoTo(5)]) && waits(&d));
    d.screen.went(5, false, "Terminal");
    assert!(waits(&d));
    d.screen.went(5, true, "Terminal");
    assert!(!waits(&d));
    // Below what fits, until somebody scrolls there.
    let mut d = asked(1);
    d.agents[2].question = "a long command ".repeat(60);
    d.size = (10, 100);
    d.look();
    d.keys([Key::Enter, Key::Esc]);
    assert!(waits(&d));
    d.keys([Key::Enter, Key::PageDown, Key::PageDown, Key::Esc]);
    assert!(!waits(&d));
}

#[test]
fn reading_moves_no_key_to_another_agent() {
    // Nobody chose a row, so the first one is selected: whoever asks. Once that is read, the first one is another, and the
    // screen shows so at once.
    let mut d = asked(1);
    d.agents[1].group = Group::Idle; // a works, b and c are idle
    d.screen.moved = false;
    d.look();
    assert_eq!(d.screen.selected.as_deref(), Some("c"));
    d.letters("oo");
    let selected = d.screen.selected.clone();
    assert_eq!(selected.as_deref(), Some("a"));
    d.look();
    assert_eq!(d.screen.selected, selected);
    // Whoever is chosen by a key stays so.
    let mut d = asked(1);
    d.screen.moved = false;
    d.look();
    d.letters("p");
    d.screen.went(5, true, "Terminal");
    d.look();
    assert_eq!(d.screen.selected.as_deref(), Some("c"));
    d.letters("m");
    assert_eq!(d.screen.ask.as_ref().map(|ask| ask.agent.id.as_str()), None); // in its terminal
    assert!(d.shows("Write to it in its own terminal"));
}

#[test]
fn nobody_answers_after_an_hour_at_whodo() {
    let ago = |minutes: f64| clock::now() - 60.0 * minutes;
    // (when the user was away, when the last key was pressed), in minutes before now
    for (absences, last, counts) in [
        (vec![], 0.0, false),
        (vec![], 150.0, true),
        (vec![(150.0, 0.0)], 0.0, true),
        (vec![(150.0, 70.0)], 0.0, false),
        (vec![(500.0, 300.0)], 0.0, false), // it asked long after that
        (vec![(150.0, 60.0)], 50.0, true),  // here for ten minutes between two absences
        (vec![(150.0, 100.0), (90.0, 30.0)], 0.0, true),
    ] {
        let mut d = asked(120);
        d.screen.absences = absences.iter().map(|(left, back)| (ago(*left), ago(*back))).collect();
        d.screen.kept.last = ago(last);
        assert_eq!(may_need(&mut d), counts, "{absences:?} {last}");
    }
    let mut d = asked(120);
    d.screen.kept.last = ago(150.0);
    d.keys([Key::Up]); // back again
    assert!(may_need(&mut d) && d.screen.absences.len() == 1);
}

#[test]
fn a_tap_on_a_window_opens_its_agent() {
    for search in ["", "/Agent c\n"] {
        let mut d = Desk::new();
        d.agents[1].group = Group::Needs;
        d.size = (24, 80);
        d.look();
        d.letters(search);
        let at = d.grid().cells.iter().position(|cell| cell.style.color == Color::Cat).unwrap() as i32;
        d.screen.before = None; // it was there for a while
        d.keys([Key::Tap(at % 80, at / 80)]);
        assert_eq!(d.screen.detail.as_ref().map(|open| open.row().name().to_owned()), Some("Agent b".into()));
    }
}

impl Desk {
    /// Where the eyes of the cat are, or what is left of them.
    fn eyes(&mut self) -> (i32, i32, char) {
        let grid = self.grid();
        let at = grid.cells.iter().position(|cell| cell.style.color == Color::Eyes).unwrap();
        self.screen.before = None; // they were there for a while
        (at as i32 % grid.w, at as i32 / grid.w, grid.cells[at].sign[0])
    }
}

#[test]
fn the_cat_blinks_when_it_is_touched() {
    for size in [(60, 220), (40, 120), (24, 80), (14, 76), (36, 44)] {
        let mut d = Desk::new();
        d.size = size;
        d.look();
        let (x, y, open) = d.eyes();
        d.letters("/");
        d.keys([Key::Tap(x, y)]);
        assert!(d.screen.detail.is_none() && !d.screen.typing && d.shows("This is Nochka."), "{size:?}\n{}", d.draw());
        d.screen.unsaved(); // or the screen would be drawn again because of that
        assert!(d.screen.next_change() < 1.0 && d.eyes().2 != open);
        // The terminal took its time with the last picture of it: another one has to follow.
        *d.screen.touched.as_mut().unwrap() -= 1.0;
        assert!(d.screen.next_change() < 0.02);
        assert_eq!(d.eyes(), (x, y, open), "{size:?}");
        assert!(d.screen.next_change() > 0.2);
        // So it does when the user comes back, but not at every turn of the head.
        d.keys([Key::Look]);
        assert_eq!(d.eyes(), (x, y, open), "{size:?}");
        d.screen.kept.last -= 100.0;
        d.keys([Key::Look]);
        assert!(d.eyes().2 != open, "{size:?}");
        *d.screen.touched.as_mut().unwrap() -= 1.0;
        // Where they look out of the window of an agent that deserves a look, that is what a tap is for.
        d.agents[1].stuck = true;
        d.look();
        let (x, y, _) = d.eyes();
        d.keys([Key::Tap(x, y)]);
        assert_eq!(d.screen.detail.as_ref().map(|open| open.row().name().to_owned()), Some("Agent b".into()), "{size:?}");
    }
}

#[test]
fn the_cat_gets_another_name() {
    for size in [(40, 120), (24, 80), (36, 60)] {
        let mut d = Desk::new();
        d.size = size;
        let says = |d: &mut Desk| {
            d.keys([Key::Esc, Key::Esc]);
            d.draw().split_whitespace().filter(|word| !word.contains(['█', '▀', '▄'])).collect::<Vec<_>>().join(" ")
        };
        d.letters("c");
        d.keys([Key::DeleteBefore]);
        d.letters("qLuna"); // no letter does anything else meanwhile
        assert!(d.shows("The cat's name: qLuna"), "{size:?}\n{}", d.draw());
        d.keys([Key::Touch, Key::Esc]);
        assert!(d.screen.tasks.is_empty() && says(&mut d).contains("All dark. Nochka checked: nobody needs you."));
        assert!(!d.shows("qLuna"));
        d.letters("c");
        d.keys([Key::DeleteBefore, Key::Paste("  Lu\u{1b}[2J\nna\u{202e} and more than has room".into()), Key::Enter]);
        assert!(matches!(&d.screen.tasks[..], [Task::Save(Choice::Cat(name))] if name == "Lu[2J na and mor"), "{:?}", d.screen.tasks);
        assert!(d.shows("The cat is called Lu[2J na and mor now"), "{size:?}\n{}", d.draw());
        // How many do what counts more than a long name.
        let text = if size.1 == 80 {
            "All dark. Nobody needs you. 2 working 1 idle"
        } else {
            "All dark. Lu[2J na and mor checked: nobody needs you."
        };
        assert!(says(&mut d).contains(text), "{size:?}\n{}", d.draw());
        // It takes the last word away, and not the name.
        d.letters("c");
        d.keys([Key::DeleteWord]);
        assert!(d.shows("The cat's name: Lu[2J na and ") && !d.shows("and mor"), "{}", d.draw());
        d.keys([Key::Esc]);
        // Without one the sentence is as short as it was.
        d.letters("c");
        d.keys([Key::DeleteBefore, Key::Enter]);
        assert!(says(&mut d).contains("All dark. Nobody needs you."), "{size:?}\n{}", d.draw());
        d.letters("c");
        assert!(d.shows("The cat's name:") && d.screen.naming.as_ref().is_some_and(|name| name.is_empty()));
    }
}

#[test]
fn a_name_is_never_typed_unseen() {
    let mut d = Desk::new();
    d.letters("cx");
    assert_eq!(d.screen.press(Key::Resize, d.size.0, d.size.1), Flow::GoOn); // it is told with the size of before
    d.size = (12, 32);
    assert!(d.shows("The cat's name: Nochkax"), "{}", d.draw());
    d.keys([Key::Esc]);
    // What was chosen when a phone left More is not what the next Enter does.
    d.keys(std::iter::repeat_n(Key::Down, 9));
    assert!(d.shows("Quit"));
    d.keys([Key::Esc]);
    d.letters("c");
    d.keys([Key::Esc]);
    assert_eq!(d.screen.press(Key::Enter, 12, 32), Flow::GoOn);
    assert!(d.shows("The cat's name: Nochka"), "{}", d.draw());
}

#[test]
fn a_corner_of_the_screen_tells_what_is_known() {
    let mut d = Desk::new();
    let flat = |d: &mut Desk| d.draw().split_whitespace().collect::<Vec<_>>().join(" ");
    for size in [(4, 20), (9, 60), (9, 200)] {
        d.size = size;
        let text = "All dark. Nochka checked: nobody needs you.";
        assert!(flat(&mut d).contains(text), "{size:?} {}", d.draw()); // whole, before there are windows
    }
    // However long the name is, what is said about it is there.
    d.agents[0].name = "Fix the login redirect on mobile Safari after the token refresh".into();
    for h in 4..12 {
        for w in 20..32 {
            d.size = (h, w);
            for (group, words) in [(Group::Needs, "needs you."), (Group::Working, "All dark, but have a look at")] {
                (d.agents[0].group, d.agents[0].stuck) = (group, true);
                d.look();
                assert!(flat(&mut d).contains(words), "{h} {w}\n{}", d.draw());
            }
        }
    }
    d.screen.at -= 30.0;
    assert!(flat(&mut d).contains("Nochka cannot see everyone right now."));
    d.screen.view = None;
    assert!(flat(&mut d).contains("Loading your agents"));
    d.screen.error = Some(Trouble::Closed);
    assert!(flat(&mut d).contains("Paseo is not running"));
    // The user turned to it.
    d.screen.kept.last = 1000.0;
    d.keys([Key::Look]);
    assert!(clock::now() - d.screen.kept.last < 5.0);
}

#[test]
fn whoever_may_need_the_user_has_a_window_first() {
    let mut d = Desk::new();
    d.size = (24, 80);
    d.agents = (0..12).map(|i| agent(&format!("{i}"), if i < 3 { "needs" } else { "working" })).collect();
    let mut asks = agent("z", "idle");
    (asks.new, asks.asks) = (true, "Shall I?".into());
    d.agents.push(asks);
    d.look();
    let mark = d.grid().cells.iter().any(|cell| cell.style.color == Color::Glow || cell.style.color == Color::Eyes && cell.sign[0] == '?');
    assert!(mark, "{}", d.draw());
}

/// Agent 7 of nine, in a terminal, has stopped twenty minutes ago with two things left on its list.
fn with_yarn(size: (i32, i32)) -> Desk {
    let mut d = Desk::new();
    (d.size, d.screen.kept.idle, d.screen.moved, d.screen.selected) = (size, false, false, None);
    // Too long ago for an idle one to be news, if everything was done.
    d.agents = (0..9).map(|i| Agent { quiet: 90_000, ..agent(&format!("{i}"), "idle") }).collect();
    stops_early(&mut d.agents[7], 1200, &["Ask for the key", "Push it"]);
    d.look();
    d.screen.before = None; // it was there for a while
    d
}

fn stops_early(a: &mut Agent, since: i64, steps: &[&str]) {
    (a.alone, a.pid) = (true, Some(5));
    (a.quiet, a.ended) = (since, Some(clock::stamp_of(clock::now() as i64 - since) + ".000Z"));
    (a.plan, a.unfinished) = (Some((3, 3 + steps.len() as i64, String::new())), steps.iter().map(|step| step.to_string()).collect());
    a.doing = format!("{} left to do ({})", steps.len(), crate::lang::ago(since));
}

fn is_yarn(cell: &crate::canvas::Cell) -> bool {
    matches!(cell.style.color, Color::Yarn | Color::Strand)
}

/// Whether there is yarn, which every part of the screen has to say.
fn has_yarn(d: &mut Desk) -> bool {
    d.look();
    let (drawn, text) = (d.grid().cells.iter().any(is_yarn), d.draw());
    let (counted, apart) = (text.contains(" left unfinished"), text.contains("◕ LEFT UNFINISHED"));
    assert!(drawn == counted && drawn == apart, "{text}");
    drawn
}

#[test]
fn yarn_lies_where_something_is_left() {
    for size in [(60, 220), (40, 120), (24, 80), (14, 100), (36, 44)] {
        let mut d = with_yarn(size);
        assert!(has_yarn(&mut d) && d.shows("2 left") && d.shows("1 left unfinished"), "{size:?}\n{}", d.draw());
        assert!(d.shows("Nobody needs you") || d.shows("nobody needs you") || d.shows("needs you."), "{size:?}\n{}", d.draw());
        if size.1 > 44 {
            // Below each other where there is no room for both.
            let text = if size.1 == 80 { "2 left to do  20 min ago" } else { "2 left: Ask for the key · Push it  20 min ago" };
            assert!(d.shows(text) && d.shows("Ask for the key · Push it"), "{size:?}\n{}", d.draw());
        }
        // The cat watches it, and its eyes are in no other window.
        let grid = d.grid();
        let pink: Vec<i32> = (0..).zip(&grid.cells).filter(|(_, cell)| is_yarn(cell)).map(|(at, _)| at).collect();
        let eyes: Vec<i32> = (0..).zip(&grid.cells).filter(|(_, cell)| cell.style.color == Color::Eyes).map(|(at, _)| at).collect();
        let (y, x) = (pink[0] / size.1, pink[0] % size.1);
        assert!(eyes.len() == 2 && eyes.iter().all(|at| at / size.1 <= y && (x - 12..x).contains(&(at % size.1))), "{size:?} {eyes:?}");
        // All of it leads to that agent.
        for at in [pink[0], pink[pink.len() - 1]] {
            d.keys([Key::Tap(at % size.1, at / size.1)]);
            assert_eq!(d.screen.detail.as_ref().map(|open| open.row().name().to_owned()), Some("Agent 7".into()), "{size:?}");
            assert!(
                d.shows("LEFT ON ITS LIST 3 of 5 done") && d.shows("· Ask for the key") && d.shows("· Push it"),
                "{size:?}\n{}",
                d.draw()
            );
            d = with_yarn(size);
        }
        // Everything is done, or nobody knows how it is now.
        for change in [|a: &mut Agent| a.unfinished.clear(), |a: &mut Agent| a.lost = true] {
            let mut d = with_yarn(size);
            change(&mut d.agents[7]);
            assert!(!has_yarn(&mut d), "{size:?}");
        }
    }
}

#[test]
fn several_that_have_left_something() {
    let mut d = with_yarn(FULL);
    // One that stops now gets no check mark as if all was done. The job that it has left behind is told, and what is left below it.
    let stopped = d.agents[3].clone();
    d.agents[3].group = Group::Working;
    d.look();
    d.agents[3] = stopped;
    stops_early(&mut d.agents[3], 5, &["Look at the build"]);
    d.agents[3].doing = "1 left, a job is still running".into();
    assert!(has_yarn(&mut d) && d.shows("◕ LEFT UNFINISHED 2"));
    let screen = d.draw();
    let row = screen.lines().position(|line| line.contains("Agent 3")).unwrap();
    let lines: Vec<&str> = screen.lines().skip(row).take(2).collect();
    assert!(!lines[0].contains('✓') && lines[0].contains("1 left, a job is still running"), "{screen}");
    assert!(lines[1].contains("Look at the build"), "{screen}");
    // The same is left by both: who has looked at one of them does not know the other one.
    d.agents[3].unfinished = d.agents[7].unfinished.clone();
    (d.agents[3].plan, d.agents[3].doing) = (d.agents[7].plan.clone(), "2 left to do (5 s ago)".into());
    d.look();
    d.screen.selected = Some("7".into());
    d.keys([Key::Enter, Key::Esc]);
    assert!(has_yarn(&mut d) && d.shows("◕ LEFT UNFINISHED 1"), "{}", d.draw());
    for i in [3, 7] {
        (d.agents[i].asks, d.agents[i].asks_at) = ("Shall I push it?".into(), Some("2026-02-02T00:00:00Z".into()));
    }
    d.look();
    assert!(d.shows("? MAY NEED YOU 2"));
    d.keys([Key::Enter, Key::Esc]);
    assert!(d.shows("? MAY NEED YOU 1"), "{}", d.draw());
    for i in [3, 7] {
        d.agents[i].asks.clear();
    }
    d.look();
    // In the overview the latest comes first.
    d.letters("o");
    let screen = d.draw();
    assert!(screen.find("Agent 3").unwrap() < screen.find("Agent 7").unwrap(), "{screen}");
}

#[test]
fn what_was_left_at_night_is_there_in_the_morning() {
    let hour = 3600;
    let mut d = with_yarn(FULL);
    stops_early(&mut d.agents[3], 5 * hour, &["Mend the cart"]);
    stops_early(&mut d.agents[7], 3 * hour, &["Ask for the key"]);
    // Others have finished since, and the user comes back.
    let results = (10..16).map(|i| Agent { quiet: hour, new: true, ..agent(&i.to_string(), "idle") });
    d.agents.extend(results);
    let now = clock::now();
    (d.screen.absences, d.screen.away) = (vec![(now - 8.0 * 3600.0, now - 60.0)], Some(now - 8.0 * 3600.0));
    assert!(has_yarn(&mut d) && d.shows("◕ LEFT UNFINISHED 2"));
    // He looks at all of it, and once more: the yarn is gone, but what is left is not.
    for _ in 0..2 {
        d.letters("o");
        let screen = d.draw();
        assert!(screen.contains("◕ LEFT UNFINISHED 2"), "{screen}");
        assert!(screen.find("Agent 7").unwrap() < screen.find("Agent 3").unwrap(), "{screen}"); // the latest first
        d.letters("o");
        assert!(!has_yarn(&mut d) && d.shows("Mend the cart") && d.shows("Ask for the key"), "{}", d.draw());
    }
}

#[test]
fn yarn_where_there_is_little_room() {
    // No window on a low phone, but words that lead there.
    let mut d = with_yarn((12, 32));
    assert!(d.shows("Nobody needs you.\n  1 left unfinished\n"), "{}", d.draw());
    let y = d.draw().lines().position(|line| line.contains("1 left unfinished")).unwrap();
    d.keys([Key::Tap(4, y as i32)]);
    assert!(d.shows("LEFT ON ITS LIST"), "{}", d.draw());
    // No ball in the smallest windows, but the mark of the list.
    let mut d = with_yarn((10, 40));
    d.agents.iter_mut().take(7).for_each(|a| a.group = Group::Working);
    d.agents[0].group = Group::Needs;
    d.look();
    let grid = d.grid();
    let signs: Vec<char> = grid.cells.iter().filter(|cell| is_yarn(cell)).map(|cell| cell.sign[0]).collect();
    assert_eq!(signs, ['◕'], "{}", d.draw());
}

#[test]
fn yarn_lies_there_until_the_user_knows() {
    let opens = |d: &mut Desk| {
        d.screen.selected = Some("7".into());
        d.keys([Key::Enter]);
        assert!(d.shows("LEFT ON ITS LIST"), "{}", d.draw());
        d.keys([Key::Esc]);
    };
    let sees_all = |d: &mut Desk| {
        d.letters("o");
        assert!(d.shows("◕ LEFT UNFINISHED 1") && d.shows("2 left: Ask for the key · Push it"), "{}", d.draw());
        d.letters("o");
    };
    for looks in [&opens as &dyn Fn(&mut Desk), &sees_all, &|d: &mut Desk| d.screen.went(5, true, "Terminal")] {
        let mut d = with_yarn(FULL);
        d.letters("/left unfinished\n");
        assert!(d.shows("Agent 7") && !d.shows("Agent 3"), "{}", d.draw());
        d.keys([Key::Esc]);
        looks(&mut d);
        assert!(!has_yarn(&mut d));
        // Now it is one of the idle ones, and the list still tells what is left.
        assert!(d.shows("○ IDLE 9") && d.shows("2 left: Ask for the key"), "{}", d.draw());
        // It has worked again, and the same is left: by itself, or after the user has told it to go on.
        let stopped = d.agents[7].clone();
        (d.agents[7].group, d.agents[7].unfinished) = (Group::Working, vec![]);
        d.look();
        d.agents[7] = stopped;
        assert!(!has_yarn(&mut d));
        d.agents[7].wrote = Some(clock::stamp_of(clock::now() as i64 - 30));
        assert!(has_yarn(&mut d));
        looks(&mut d);
        assert!(!has_yarn(&mut d));
        // Something else is left.
        d.agents[7].unfinished.remove(0);
        assert!(has_yarn(&mut d));
    }
    // Of a long list only the first are told, but the user knows how many they were.
    let mut d = with_yarn(FULL);
    (d.agents[7].plan, d.agents[7].unfinished) = (Some((0, 13, String::new())), vec!["Step".into(); 12]);
    assert!(has_yarn(&mut d));
    opens(&mut d);
    assert!(!has_yarn(&mut d));
    d.agents[7].plan = Some((1, 13, String::new()));
    assert!(has_yarn(&mut d));
    // A question that it asks once more counts anew, with the same work left or without.
    for left in [0, 2] {
        let mut d = with_yarn(FULL);
        d.agents[7].unfinished.truncate(left);
        d.agents[7].asks = "Shall I push it?".into();
        d.look();
        d.letters("oo");
        d.look();
        assert!(!d.shows("MAY NEED YOU"), "{}", d.draw());
        let stopped = d.agents[7].clone();
        (d.agents[7].group, d.agents[7].unfinished, d.agents[7].asks) = (Group::Working, vec![], String::new());
        d.look();
        d.agents[7] = Agent { asks_at: Some(clock::stamp_of(clock::now() as i64)), ..stopped };
        d.look();
        assert!(d.shows("? MAY NEED YOU 1") && d.shows("Shall I push it?"), "{left} {}", d.draw());
    }
    // After an hour with the user, but not after one without.
    let mut d = with_yarn(FULL);
    d.agents[7].quiet = 3700;
    assert!(!has_yarn(&mut d));
    d.screen.absences = vec![(clock::now() - 3000.0, clock::now() - 60.0)];
    assert!(has_yarn(&mut d));
    // Paseo knows whether its result was opened there. Then the same work is no news, also once it has gone on by itself.
    let mut d = with_yarn(FULL);
    (d.agents[7].alone, d.agents[7].pid) = (false, None);
    for (new, steps, yarn) in [(true, 2, true), (false, 2, false), (true, 2, false), (true, 1, true)] {
        d.agents[7].new = new;
        d.agents[7].unfinished.truncate(steps);
        d.screen.tasks.clear();
        assert_eq!(has_yarn(&mut d), yarn, "{new} {steps}");
        // It is written down once, for a whodo that is opened later.
        d.look();
        let is_read = |task: &Task| matches!(task, Task::Save(Choice::Read(read)) if *read == d.agents[7].endings().collect::<Vec<_>>());
        assert_eq!(d.screen.tasks.iter().filter(|task| is_read(task)).count(), usize::from(!new));
        // But not what was viewed long ago: that is no news anywhere.
        let mut old = with_yarn(FULL);
        (old.agents[7].alone, old.agents[7].pid, old.agents[7].quiet) = (false, None, 7200);
        old.agents[7].asks = "Shall I push it?".into();
        (0..3).for_each(|_| old.look());
        assert!(!old.screen.tasks.iter().any(|task| matches!(task, Task::Save(Choice::Read(_)))));
    }
}

#[test]
fn what_was_read_is_known_when_whodo_is_opened_anew() {
    let opens_anew = |d: &mut Desk, notes: State| {
        let mut anew = with_yarn(FULL);
        (anew.screen, anew.agents) = (Screen::new(notes, true), d.agents.clone());
        anew.screen.kept.idle = false;
        anew.look();
        anew
    };
    let overview = |d: &mut Desk| d.letters("oo");
    let closes_on_the_page = |d: &mut Desk| d.letters("o");
    let goes_there = |d: &mut Desk| d.screen.went(5, true, "Terminal");
    for (looks, is_read) in
        [(&overview as &dyn Fn(&mut Desk), true), (&closes_on_the_page, true), (&goes_there, true), (&|_: &mut Desk| (), false)]
    {
        for asks in ["", "Shall I push it?"] {
            let mut d = with_yarn(FULL);
            d.agents[7].asks = asks.into();
            d.look();
            d.screen.tasks.clear();
            looks(&mut d);
            let mut notes = d.screen.kept.clone();
            for task in std::mem::take(&mut d.screen.tasks) {
                if let Task::Save(Choice::Read(read)) = task {
                    notes.learned(read);
                }
            }
            notes.learned(d.screen.closed());
            let mut d = opens_anew(&mut d, notes.clone());
            let is_news = |d: &mut Desk| d.draw().contains(if asks.is_empty() { "◕ LEFT UNFINISHED" } else { "? MAY NEED YOU" });
            assert_eq!(is_news(&mut d), !is_read, "{}", d.draw());
            // That it asks once more is news again, and so is something else that it leaves.
            d.agents[7].asks_at = Some(clock::stamp_of(clock::now() as i64 - 5));
            d.agents[7].unfinished.pop();
            assert!(is_news(&mut opens_anew(&mut d, notes)));
        }
    }
}

#[test]
fn what_is_left_can_be_read_in_full() {
    for size in [(40, 120), (48, 220), (36, 44), (12, 32)] {
        let mut d = with_yarn(size);
        let steps =
            (0..20).map(|i| format!("Step {i:02} with so many words in it that they need more than one line of a phone, end{i:02}"));
        (d.agents[7].plan, d.agents[7].unfinished) = (Some((5, 25, String::new())), steps.take(12).collect());
        d.look();
        d.letters("/7");
        d.keys([Key::Enter, Key::Enter]);
        assert!(d.shows("LEFT ON ITS LIST 5 of 25"), "{size:?}\n{}", d.draw());
        let mut read = d.draw();
        for _ in 0..30 {
            d.keys([Key::PageDown]);
            read += &d.draw();
        }
        assert!((0..12).all(|i| read.contains(&format!("· Step {i:02}")) && read.contains(&format!("end{i:02}"))), "{size:?}\n{read}");
        assert!(read.contains("+8"), "{size:?}\n{read}");
    }
}

#[test]
fn what_is_left_is_no_finished_work() {
    let mut d = with_yarn(FULL);
    (d.agents[6].quiet, d.agents[6].ended) = (1200, d.agents[7].ended.clone());
    d.agents[7].note = "It is half done. I have no key.".into();
    d.screen.kept.last = clock::now() - 3600.0;
    d.look();
    assert!(d.shows("1 finished since you last looked"), "{}", d.draw());
    // In the overview it stands by itself, with what is left before what it has said, also once the user knows it.
    for _ in 0..2 {
        d.letters("o");
        let text = d.draw();
        let line = |words: &str| text.lines().position(|line| line.contains(words)).unwrap_or_else(|| panic!("{words}\n{text}"));
        assert!(line("◕ LEFT UNFINISHED 1") < line("2 left: Ask for the key · Push it"), "{text}");
        assert!(line("· Push it") < line("I have no key") && line("I have no key") < line("○ FINISHED 1"), "{text}");
        assert!(line("○ FINISHED 1") < line("Agent 6"), "{text}");
        d.letters("o");
    }
    // A question counts more; once that is read, so is the list.
    (d.agents[7].new, d.agents[7].asks) = (true, "Shall I ask for it?".into());
    assert!(!has_yarn(&mut d) && d.shows("Agent 7 has a question for you."), "{}", d.draw());
    d.screen.read.extend(d.agents[7].endings());
    assert!(!has_yarn(&mut d) && d.shows("Agent 7 still waits for your answer."), "{}", d.draw());
    // Both have just stopped, and only one of them is done.
    let stopped = d.agents.clone();
    d.agents[6..8].iter_mut().for_each(|a| (a.group, a.unfinished) = (Group::Working, vec![]));
    d.look();
    d.agents = stopped;
    d.look();
    assert!(d.shows("✓ Agent 6") && !d.shows("✓ Agent 7"), "{}", d.draw());
}

#[test]
fn an_hour_of_another_day_says_which() {
    let mut d = with_yarn(FULL);
    d.screen.kept.last = clock::now() - 3.0 * 86_400.0;
    stops_early(&mut d.agents[7], 2 * 86_400 + 600, &["Ask for the key"]);
    d.look();
    d.letters("o");
    assert!(d.shows("2 d    Agent 7"), "{}", d.draw());
}

#[test]
fn the_cat_is_with_the_latest_ball() {
    for size in [FULL, (36, 44)] {
        let mut d = with_yarn(size);
        d.agents.iter_mut().for_each(|a| a.quiet = 90_000);
        for (i, minutes) in [(2, 30), (4, 10), (7, 20)] {
            stops_early(&mut d.agents[i], 60 * minutes, &["Push it"]);
            (d.agents[i].usd, d.agents[i].pid) = (Some(9.0 - i as f64), Some(i as i32));
        }
        // In whatever order the list is.
        for sort in 0..crate::state::SORTS {
            d.screen.kept.sort = sort;
            d.look();
            d.screen.before = None;
            let grid = d.grid();
            let eye = grid.cells.iter().rposition(|cell| cell.style.color == Color::Eyes).unwrap() as i32;
            let (x, y) = (eye % size.1, eye / size.1);
            let ball = (x..x + 12).find(|x| is_yarn(&grid.cells[((y + 1) * size.1 + x) as usize])).unwrap();
            d.keys([Key::Tap(ball, y + 1)]);
            assert_eq!(d.screen.detail.as_ref().map(|open| open.row().name().to_owned()), Some("Agent 4".into()), "{size:?} {sort}");
            d.screen.detail = None;
            d.screen.read.clear();
            d.screen.reading.clear();
        }
    }
    // Whoever needs the user has a window, however many balls there are.
    let mut d = with_yarn((24, 80));
    d.agents = (0..40).map(|i| agent(&format!("{i}"), "idle")).collect();
    d.agents.iter_mut().for_each(|a| stops_early(a, 60, &["Push it"]));
    d.agents.push(agent("needy", "needs"));
    d.look();
    assert!(d.grid().cells.iter().any(|cell| cell.style.color == Color::Cat), "{}", d.draw());
}

#[test]
fn the_eyes_of_the_cat_touch_no_wall() {
    let mut d = Desk::new();
    for count in (1..40).chain([60, 90]) {
        d.agents = (0..count).map(|i| agent(&format!("agent-{i}"), "working")).collect();
        for (h, w) in
            [53, 40, 24, 14].into_iter().flat_map(|h| (76..240).step_by(11).map(move |w| (h, w))).chain([(36, 44), (9, 60), (7, 32)])
        {
            d.size = (h, w);
            d.look();
            let grid = d.grid();
            let eyes: Vec<usize> = (0..grid.cells.len()).filter(|i| grid.cells[*i].style.color == Color::Eyes).collect();
            let beside = eyes.iter().flat_map(|at| [at - 1, at + 1]).all(|at| grid.cells[at].style.color == Color::Window);
            assert!(eyes.len() == 2 && beside, "{count} {h}x{w}\n{}", d.draw());
        }
    }
}

#[test]
fn it_is_told_who_cannot_be_seen() {
    let machine = |name: &str, problem: &str, mute: bool| {
        let look = Snapshot { mute: if mute { vec!["Codex".into()] } else { vec![] }, ..Snapshot::default() };
        MachineLook::of(name, problem, problem.is_empty().then(|| look.into()))
    };
    let (away, closed) = ("not reachable, trying again", "Paseo is not running");
    for (machines, name, text) in [
        (vec![machine("here", "", false), machine("dev-01", away, false)], None, "Nochka cannot see dev-01 right now."),
        (vec![machine("here", "", false), machine("dev-01", away, false)], Some(""), "dev-01 cannot be seen right now."),
        // Several, one of them not because of its connection, or this computer itself.
        (vec![machine("one", away, false), machine("two", away, false)], None, "Nochka cannot see everyone right now."),
        (vec![machine("here", "", true), machine("dev-01", away, false)], None, "Nochka cannot see everyone right now."),
        (
            vec![machine("here", "Paseo is not responding.", false), machine("dev-01", "", false)],
            None,
            "Nochka cannot see everyone right now.",
        ),
        (vec![machine("one", away, false), machine("two", away, false)], Some(""), "Not everything is known right now."),
        // Where nothing is open there is nobody to see.
        (vec![machine("here", "", false), machine("dev-01", closed, false)], None, "All dark. Nobody is here."),
    ] {
        for size in [(40, 120), (24, 80), (36, 44)] {
            let mut d = Desk::new();
            (d.size, d.screen.kept.cat) = (size, name.map(str::to_owned));
            d.screen.looked(Ok(crate::machine::merged(machines.clone())));
            let eyes = d.eyes().2;
            assert!(if text.contains("All dark") { "▀▄" } else { "▔▂" }.contains(eyes), "{size:?} {text} {eyes}");
            let words = d.draw().replace(['█', '▀', '▄', '▂', '▔'], " ");
            assert!(words.split_whitespace().collect::<Vec<_>>().join(" ").contains(text), "{size:?} {text}\n{}", d.draw());
        }
    }
}

#[test]
fn every_computer_tells_how_much_room_its_disk_has() {
    let look = |cpu: f64, disk_free: f64| Snapshot {
        cpu,
        disk_free,
        disk_total: 2000.0,
        history: vec![cpu; 20],
        mem_free: Some(70),
        omp: true,
        today: Some(614.0),
        ..Snapshot::default()
    };
    for (lang, free) in [(Lang::En, "free"), (Lang::Tr, "boş")] {
        for name in ["dev-01", "a-long-name-it"] {
            let mut d = Desk::new();
            crate::lang::set(lang);
            let machine = |name: &str, look: Snapshot| MachineLook::of(name, "", Some(look.into()));
            let machines = vec![machine(tx("here"), look(49.0, 161.0)), machine(name, look(97.0, 1612.0))];
            for w in (80..260).step_by(3).chain([162]) {
                d.size = (53, w);
                d.screen.looked(Ok(crate::machine::merged(machines.clone())));
                let screen = d.draw();
                let line =
                    |what: String| screen.lines().find(|line| line.contains(&what)).unwrap_or_else(|| panic!("{w} {what}\n{screen}"));
                let lines = [line(format!("Disk 161 GB {free}")), line(format!("Disk 1612 GB {free}"))];
                // Below each other, and nothing of it is cut.
                let at = lines.map(|line| cells(line.split_once("Disk").unwrap().0));
                assert!(at[0] == at[1] && lines.iter().all(|line| cells(line) < w as usize), "{w}\n{screen}");
                if w == 162 && name == "dev-01" {
                    assert!(
                        lines[0].contains(&format!("{}  ▄▄▄▄▄▄▄▄▄  ", tx("calm"))) && lines[1].contains(&format!("{}  ", tx("very busy"))),
                        "{screen}"
                    );
                }
                // What omp has cost there comes last, for the sum stands below.
                assert!(!lines[0].contains(tx("omp today")) || lines[0].contains("▄▄▄▄▄▄▄▄▄▄"), "{w}\n{screen}");
            }
        }
    }
    crate::lang::set(Lang::En);
}

#[test]
fn only_the_light_moves() {
    use super::street::{LOW, Light, TALLEST, Window};
    // All on one computer.
    fn places<'a>(agents: &[(&'a str, &'a str, Light)], end: i32, high: i32, calm: bool) -> Vec<Window<'a>> {
        let agents: Vec<_> = agents.iter().map(|(id, full, light)| (*id, *full, *light, 0)).collect();
        super::street::places(&agents, &[0], 0, end, high, calm).0
    }
    for high in [TALLEST, LOW] {
        for count in [1, 2, 3, 5, 8, 13, 21, 40, 90] {
            for end in [20, 30, 50, 64, 82, 106, 131, 140] {
                // The first of them have a light. Whoever that is, the others keep their windows.
                let street = |first: usize, on: usize, marked: usize, calm: bool| {
                    let ids: Vec<String> =
                        [first].into_iter().chain((0..count).filter(|i| *i != first)).map(|i| format!("agent-{i}")).collect();
                    let light = |i: usize| match i {
                        _ if i < on => Light::On,
                        _ if i < on + marked => Light::Maybe,
                        _ => Light::Off,
                    };
                    let agents: Vec<_> = ids.iter().enumerate().map(|(i, id)| (id.as_str(), id.as_str(), light(i))).collect();
                    let windows = places(&agents, end, high, calm);
                    let place = format!("{high} {count} {end} {on} {marked} {calm}");
                    // They stand side by side, and none is outside.
                    assert!(windows.iter().all(|a| a.x >= 2 && a.w >= 2 && a.x + a.w <= end && (2..=high).contains(&a.h)), "{place}");
                    assert!(windows.windows(2).all(|two| two[0].x + two[0].w < two[1].x), "{place}");
                    // Nobody who needs the user is left out for one who does not.
                    let count_of = |light| windows.iter().filter(|a| a.light == light).count();
                    let (lit, marks) = (count_of(Light::On), count_of(Light::Maybe));
                    assert!(lit == on.min(count) || lit == windows.len(), "{place}");
                    assert!(marks == marked.min(count - lit) || lit + marks == windows.len(), "{place}");
                    // The cat is behind every light, or with the first of those who may need the user, or its eyes are seen.
                    let cats = if on > 0 { lit } else { usize::from(marked > 0) };
                    assert_eq!(windows.iter().filter(|a| a.large).count(), cats, "{place}");
                    assert_eq!(count_of(Light::Eyes), usize::from(calm), "{place}");
                    windows.into_iter().map(|a| (a.id.to_owned(), a.w, a.h)).collect::<Vec<_>>()
                };
                let dark = street(0, 0, 0, false);
                assert!(!dark.is_empty());
                for first in 0..count {
                    let (lit, faint) = (street(first, 1, 0, false), street(first, 0, 1, false));
                    assert_eq!(lit, faint, "{high} {count} {end}");
                    let name = format!("agent-{first}");
                    let others = |windows: &[(String, i32, i32)]| windows.iter().filter(|a| a.0 != name).cloned().collect::<Vec<_>>();
                    if [&dark, &lit].iter().all(|windows| windows.len() == count) {
                        assert_eq!(others(&dark), others(&lit), "{high} {count} {end} {first}");
                    }
                    // A ball of yarn moves none of them either, and the cat watches it if all is well.
                    let yarn = |id: &str| if id == name { Light::Yarn } else { Light::Off };
                    let ids: Vec<String> =
                        std::iter::once(first).chain((0..count).filter(|i| *i != first)).map(|i| format!("agent-{i}")).collect();
                    let agents: Vec<_> = ids.iter().map(|id| (id.as_str(), id.as_str(), yarn(id))).collect();
                    for calm in [false, true] {
                        let windows = places(&agents, end, high, calm);
                        let eyes: Vec<&str> = windows.iter().filter(|a| a.light == Light::Eyes).map(|a| a.id).collect();
                        assert_eq!(eyes, if calm { vec![name.as_str()] } else { vec![] }, "{high} {count} {end}");
                        assert!(windows.iter().all(|a| a.yarn == (a.id == name) && a.large == a.yarn), "{high} {count} {end} {first}");
                        let windows: Vec<_> = windows.iter().map(|a| (a.id.to_owned(), a.w, a.h)).collect();
                        assert_eq!(windows, lit, "{high} {count} {end} {first}");
                    }
                }
                // Nobody who would have a window beside a light loses it to the eyes of the cat.
                assert!(street(0, 0, 0, true).len() >= street(0, 1, 0, false).len(), "{high} {count} {end}");
                // Whoever deserves a look comes first and so has a window, with room for two eyes.
                let odd = (0..count).map(|i| (format!("agent-{i}"), if i == 0 { Light::Eyes } else { Light::Off })).collect::<Vec<_>>();
                let odd = odd.iter().map(|(id, light)| (id.as_str(), id.as_str(), *light)).collect::<Vec<_>>();
                let windows = places(&odd, end, high, false);
                let eyes = windows.iter().filter(|a| a.light == Light::Eyes).map(|a| (a.id, a.w >= 8)).collect::<Vec<_>>();
                assert_eq!(eyes, [("agent-0", true)], "{high} {count} {end}");
                assert!(windows.iter().all(|a| a.x + a.w <= end), "{high} {count} {end}");
                // Copies of a computer share the ids of their agents.
                let ids: Vec<String> = (0..count).map(|i| format!("{}/agent-{}", if i % 2 == 0 { "one" } else { "two" }, i / 2)).collect();
                let twins = ids.iter().map(|id| (id.as_str(), id.split_once('/').unwrap().1, Light::Off));
                let twins = twins.chain([("one/lit", "lit", Light::On)]).rev().collect::<Vec<_>>();
                let windows = places(&twins, end, high, false);
                assert!(
                    windows.iter().all(|a| a.x + a.w <= end) && (windows.len() == count + 1 || dark.len() < count + 1),
                    "{high} {count} {end}"
                );
                for (on, marked) in [(3, 0), (1, 1), (2, 4), (0, 40)] {
                    street(0, on, marked, false);
                }
            }
        }
    }
}

#[test]
fn the_street_fits_every_window() {
    let mut d = Desk::new();
    for count in [1, 2, 7, 20, 45, 90] {
        d.agents = (0..count)
            .map(|i| {
                let mut a = agent(&format!("agent-{i}"), ["needs", "working", "idle"][i % 3]);
                a.name = "名前 with wide letters ".repeat(1 + i % 4);
                (a.plan, a.unfinished) = (Some((0, 1, String::new())), if i % 3 == 2 { vec!["名前 ".repeat(40)] } else { vec![] });
                a
            })
            .collect();
        for w in (20..260).step_by(7) {
            for h in [4, 7, 11, 13, 14, 20, 28, 36, 50] {
                d.size = (h, w);
                d.look();
            }
        }
    }
}

#[test]
fn a_phone_acts_on_the_agent_it_shows_first() {
    let mut d = phone((26, 46), "git push");
    let mut lost = d.agents[1].clone();
    (lost.id, lost.full, lost.name, lost.project) = ("0".into(), "full-0".into(), "Aaa".into(), "Aaa".into());
    (lost.lost, lost.machine) = (true, Some("studio".into()));
    d.agents.insert(0, lost);
    d.look();
    d.screen.moved = false;
    d.look();
    d.letters("a");
    d.later();
    d.letters("n");
    assert_eq!(d.sent(), ["paseo permit deny full-b req-1"]);
}

#[test]
fn a_failure_is_not_dismissed_before_it_was_shown() {
    let mut d = Desk::new();
    d.screen.failures.push_back(Failure::Act("It failed".into()));
    assert!(d.shows("It failed"));
    d.read();
    d.screen.stalled(); // the terminal shows it only now
    d.letters("r");
    assert!(d.shows("It failed"));
    d.read();
    d.letters("r");
    assert!(!d.shows("It failed"));
}

#[test]
fn an_agent_that_is_gone_in_the_middle_of_its_work_is_told_until_that_was_seen() {
    let first = |d: &mut Desk| d.draw().lines().next().unwrap().trim().to_owned();
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    d.agents.remove(1);
    d.now.cut = vec![cut("Fix the cart")];
    d.look();
    assert_eq!(d.told(), ["Fix the cart: Ended in the middle of its work"]);
    assert!(first(&mut d).starts_with("All dark, but Fix the cart ended in the middle of its work.   1 working"), "{}", first(&mut d));
    assert_eq!(d.draw().matches("ended in the middle").count(), 1);
    d.letters("?");
    assert!(d.shows("! Fix the cart ended in the middle of its work")); // that page has no first sentence
    d.letters("?");
    d.agents[0].group = Group::Needs;
    d.look();
    assert!(first(&mut d).starts_with("Agent a needs you.") && d.shows("! Fix the cart ended in the middle of its work"));
    d.agents[0].group = Group::Working;
    d.size = (9, 60); // hardly any key does something there
    d.look();
    assert!(d.shows("All dark, but Fix the cart ended in the middle of its"));
    d.read();
    d.letters("j");
    d.look();
    assert!(d.shows("All dark. Nochka checked: nobody needs you."));
    d.size = FULL;
    d.look();
    assert!(!d.shows("Fix the cart")); // and not told again
    // Beside something else the last line has it, and says what happened whatever the name.
    let mut d = Desk::new();
    d.size = (24, 80);
    d.screen.kept.alerts = true;
    d.agents[0].group = Group::Needs;
    d.now.cut = vec![cut(&"Round the totals of the shopping cart once ".repeat(5))];
    d.look();
    assert!(d.shows("! Round the totals") && d.shows(" ended in the middle of its work"), "{}", d.draw());
    assert!(matches!(&d.told()[..], [told] if told.ends_with(": Ended in the middle of its work")));
    let long = Failure::Cut(vec![Cut { untitled: true, ..cut("A name that is far too long for this") }]);
    assert_eq!(long.text(60), "“A name that is… for this” ended in the middle of its work");
    assert_eq!(long.notice().0, "Shop"); // a locked screen may show it
}

fn cut(name: &str) -> Cut {
    let (id, name, project) = (name.into(), name.into(), "Shop".into());
    Cut { id, name, untitled: false, project, machine: None, paseo: false, at: "2026-12-31T10:00:00Z".into() }
}

#[test]
fn many_that_end_at_once_are_one_message() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    d.now.cut = ["Fix the cart", "Draw the map", "Pay the bills"].map(cut).into();
    d.look();
    let all = "3 agents ended in the middle of their work: Fix the cart";
    assert_eq!(d.told(), [format!("{all}, Draw the map, Pay the bills")]);
    assert!(d.shows(&format!("All dark, but {all}, Draw the map, Pay the bills.")), "{}", d.draw());
    d.size = (40, 100);
    assert!(d.shows(&format!("All dark, but {all}, Draw the map +1.")), "{}", d.draw());
    d.read();
    d.letters("j");
    d.look();
    assert!(!d.shows("ended in the middle") && d.screen.failures.is_empty());
    // What whodo could not do is told beside it, and hides it no more than it is hidden.
    d.screen.failures.push_back(Failure::Act("It failed".into()));
    d.now.cut = vec![cut("Write the docs")];
    d.look();
    assert!(d.shows("! It failed") && d.shows("All dark, but Write the docs ended in the middle of its work."), "{}", d.draw());
    // What ended on a computer that the user takes out now does not hold that up.
    let mut d = Desk::new();
    d.now.cut = vec![Cut { machine: Some("studio".into()), ..cut("Fix the cart") }];
    d.look();
    d.screen.tasks.clear();
    assert!(!d.screen.is_idle(|_| true) && d.screen.is_idle(|name| name != "studio"));
    // Each computer has a message of its own, or a loud one would hide what another one tells.
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    d.now.cut = ["Fix the cart", "Draw the map", "Pay the bills"].map(cut).into();
    d.now.cut[1].machine = Some("studio".into());
    d.look();
    let told = [
        "2 agents ended in the middle of their work: Fix the cart, Pay the bills",
        "Draw the map · studio: Ended in the middle of its work",
    ];
    assert_eq!(d.told(), told);
}

/// A computer that cannot be seen now, and who was there when it was seen last.
fn away(name: &str, ago: f64, agents: Vec<Agent>) -> MachineLook {
    let then = Snapshot { agents, ..Snapshot::default() };
    MachineLook { seen: Some(clock::now() - ago), then: Some(Arc::new(then)), ..MachineLook::of(name, "not reachable", None) }
}

fn present(name: &str, agents: Vec<Agent>) -> MachineLook {
    let look = Snapshot { agents, disk_free: 100.0, disk_total: 500.0, mem_free: Some(50), ..Snapshot::default() };
    MachineLook { seen: Some(clock::now()), ..MachineLook::of(name, "", Some(look.into())) }
}

/// The columns of all houses, and whether their blinds are down.
fn houses(d: &mut Desk) -> Vec<(usize, usize, bool)> {
    let grid = d.grid();
    let is_house = |cell: &crate::canvas::Cell| matches!(cell.style.color, Color::Window | Color::Edge | Color::Eyes);
    // The ground is right below the last line with one.
    let row = (0..grid.h).rev().map(|y| grid.row(y)).find(|row| row.iter().any(is_house)).unwrap_or_default();
    let mut all: Vec<(usize, usize, bool)> = vec![];
    for (x, cell) in row.iter().enumerate().filter(|(_, cell)| is_house(cell)) {
        match all.last_mut().filter(|(_, end, _)| *end == x) {
            Some((_, end, _)) => *end = x + 1,
            None => all.push((x, x + 1, cell.sign[0] == '▀')),
        }
    }
    all
}

#[test]
fn a_computer_that_cannot_be_seen_keeps_its_houses() {
    let work = || vec![agent("a", "working"), agent("b", "working"), agent("c", "idle")];
    for (size, others) in [((40, 100), 0), ((40, 100), 1), ((50, 180), 2), ((24, 90), 1)] {
        let mut d = Desk::new();
        (d.size, d.screen.kept.idle) = (size, false);
        let mut machines: Vec<MachineLook> = (0..others).map(|i| present(&format!("here-{i}"), vec![])).collect();
        machines.push(away("studio", 7200.0, work()));
        d.screen.looked(Ok(crate::machine::merged(machines)));
        // The cat looks out of one of them. Nobody lives where there are no agents, and who cannot be seen is in no list.
        let blinds: Vec<bool> = houses(&mut d).iter().map(|house| house.2).collect();
        assert!(blinds.len() == 2 && blinds.contains(&true), "{size:?} {others} {blinds:?}\n{}", d.draw());
        assert!(!d.shows("Agent a"), "{size:?} {others}\n{}", d.draw());
        assert!(d.shows("cannot see studio") && d.shows("! studio"), "{}", d.draw());
    }
    // Without anybody anywhere there is a house for the cat.
    let mut d = Desk::new();
    d.size = (40, 100);
    d.screen.looked(Ok(crate::machine::merged(vec![present("here-1", vec![]), present("here-2", vec![])])));
    assert_eq!(houses(&mut d).len(), 2, "{}", d.draw());
}

#[test]
fn whoever_needed_the_user_is_not_lost_with_his_computer() {
    let needs = || Agent { question: "git push".into(), doing: "Needs your permission".into(), ..agent("a", "needs") };
    for size in [(40, 124), (40, 50), (24, 90), (46, 150)] {
        let mut d = Desk::new();
        d.size = size;
        let mut lost = away("studio", 300.0, vec![needs(), agent("b", "working")]);
        lost.look = Some(Snapshot { agents: vec![needs()], ..Snapshot::default() }.into()); // as `Machine::look` leaves it
        d.screen.looked(Ok(crate::machine::merged(vec![present("here-1", vec![agent("c", "working")]), lost])));
        let page = d.draw();
        assert!(d.shows("Agent a may need you.") || size.1 < 60 && d.shows("Agent a"), "{size:?}\n{page}");
        assert!(d.shows("MAY NEED YOU") && (d.shows("last seen") || size.0 < 30) && !d.shows("Agent b"), "{size:?}\n{page}");
        if size.1 > 60 {
            // Its window is there once, and that of the one who was at work.
            assert_eq!(houses(&mut d).iter().filter(|house| house.2).count(), 1, "{size:?}\n{page}");
        }
    }
}

#[test]
fn a_question_on_a_lost_computer_is_told_once_and_rings_for_nobody() {
    let mut d = Desk::new();
    d.size = (40, 124);
    d.screen.kept.alerts = true;
    let (asks, ended) = ("Shall I push it?".to_owned(), Some(clock::stamp_of(clock::now() as i64 - 60)));
    let asked = || Agent { asks: asks.clone(), ended: ended.clone(), quiet: 60, new: true, ..agent("a", "idle") };
    let needs = || Agent { doing: "Needs your permission".into(), ..agent("b", "needs") };
    let look = |d: &mut Desk, is_lost: bool, agents: Vec<Agent>| {
        let mut studio = present("studio", agents.clone());
        if is_lost {
            studio = MachineLook { look: studio.look, ..away("studio", 300.0, agents) };
        }
        d.screen.looked(Ok(crate::machine::merged(vec![present("here-1", vec![]), studio])));
        std::mem::take(&mut d.screen.tasks).iter().filter(|task| matches!(task, Task::Notify(_))).count()
    };
    assert_eq!([1, 2, 3].map(|_| look(&mut d, false, vec![asked()])), [0, 0, 0]);
    // What a computer tells no more is no news, but it is once that is there again.
    assert_eq!([true, true, false].map(|is_lost| look(&mut d, is_lost, vec![asked(), needs()])), [0, 0, 1]);
    look(&mut d, true, vec![asked()]);
    assert!(d.shows("Agent a may need you.") && d.shows("Asks: Shall I push it?"), "{}", d.draw());
    d.letters("o");
    let page = d.draw();
    assert!(page.matches("Agent a").count() == 1 && page.contains(&asks) && !page.contains("FINISHED"), "{page}");
}

#[test]
fn one_that_may_be_off_worries_nobody() {
    let mut d = Desk::new();
    d.size = (40, 124);
    let mut off = away("laptop", 30.0, vec![]);
    (off.may_be_off, off.then) = (true, None);
    off.look = Some(Snapshot { agents: vec![agent("b", "working")], ..Snapshot::default() }.into());
    let here = || present("here-1", vec![agent("c", "working")]);
    d.screen.looked(Ok(crate::machine::merged(vec![here(), off.clone()])));
    assert!(d.shows("nobody needs you") && !d.shows("! laptop") && !d.screen.title("whodo").contains('?'), "{}", d.draw());
    d.letters("o");
    assert!(d.shows("○ laptop: not reachable, last seen ") && !d.shows("! laptop"), "{}", d.draw());
    // But nobody knows that all is well before whodo has tried.
    let begins = MachineLook { may_be_off: true, ..MachineLook::of("laptop", "connecting…", None) };
    let mut early = Desk::new();
    early.size = (40, 124);
    early.screen.looked(Ok(crate::machine::merged(vec![here(), begins])));
    assert!(early.shows("cannot see laptop") && !early.shows("nobody needs you"), "{}", early.draw());
    d.letters("o");
    (off.may_be_off, off.problem) = (true, MachineLook::of("", "its identity has changed", None).problem);
    off.problem = Some(crate::model::Problem::Barred("its identity has changed".into(), "Find out why: ssh laptop".into()));
    d.screen.looked(Ok(crate::machine::merged(vec![here(), off])));
    assert!(d.shows("cannot see laptop") && d.shows("! laptop") && d.shows("press o for help"), "{}", d.draw());
    // Many of them that are off are no problems.
    let many = (0..12).map(|i| MachineLook { may_be_off: true, ..away(&format!("a-long-name-{i}"), 9e5, vec![]) }).collect();
    (d.size, d.screen.selected) = ((36, 76), None);
    d.screen.looked(Ok(crate::machine::merged(many)));
    assert!(d.shows("machines not shown: ") && !d.shows("problems"), "{}", d.draw());
}

#[test]
fn how_much_follows_hides_no_roof() {
    // The window of each of these stands at the right end of that street.
    for id in ["e38", "f26", "f34"] {
        let mut d = Desk::new();
        d.size = (36, 100);
        d.agents = (0..30).map(|i| agent(&format!("w{i}"), "idle")).chain([agent(id, "needs")]).collect();
        d.look();
        d.screen.selected = Some(id.into());
        let grid = d.grid();
        let is_roof = |cell: &&crate::canvas::Cell| cell.sign[0] == '▄' && cell.style.color == Color::Head;
        let roof = (0..grid.h).map(|y| grid.row(y).iter().filter(is_roof).count()).max().unwrap();
        assert!(d.shows("↓ ") && roof as i32 == super::street::WIDTH, "{id}: {roof}\n{}", d.draw());
    }
}

#[test]
fn signs_say_all_of_it_and_move_no_house() {
    let studio = || away("studio", 7200.0, vec![agent("a", "working")]);
    for (lang, needed, worked) in [(Lang::En, "1 needed you then", "1 at work then"), (Lang::Tr, "seni bekleyen: 1", "1 agent çalışıyordu")]
    {
        let mut d = Desk::new();
        crate::lang::set(lang);
        d.size = (40, 100);
        d.screen.looked(Ok(crate::machine::merged(vec![present("here-1", vec![agent("c", "working")]), studio()])));
        assert!(d.shows(worked), "{}", d.draw());
        let mut all = studio();
        all.then = Some(Snapshot { agents: vec![agent("a", "needs")], ..Snapshot::default() }.into());
        d.screen.looked(Ok(crate::machine::merged(vec![present("here-1", vec![agent("c", "working")]), all])));
        assert!(d.shows(needed), "{}", d.draw());
        crate::lang::set(Lang::En);
    }
    let mut d = Desk::new();
    d.size = (40, 100);
    let mut with = |free: f64, cpu: f64| {
        let mut one = present("one", vec![agent("a", "working")]);
        one.look = Some(Snapshot { disk_free: free, cpu, ..(**one.look.as_ref().unwrap()).clone() }.into());
        d.screen.looked(Ok(crate::machine::merged(vec![one, present("two", vec![agent("b", "working")])])));
        houses(&mut d)
    };
    assert_eq!(with(100.0, 9.0), with(99.0, 100.0));
    d.screen.kept.sort = 3;
    d.size = (30, 100);
    assert!(d.shows("Machine ▴  Doing"), "{}", d.draw());
    let only = MachineLook { watch_only: true, ..present("two", vec![]) };
    d.size = (40, 124);
    d.screen.looked(Ok(crate::machine::merged(vec![present("one", vec![agent("a", "working")]), only])));
    assert!(d.shows("watch only"), "{}", d.draw());
}

#[test]
fn those_who_wait_and_those_who_have_ended_have_one_order() {
    let mut d = Desk::new();
    let of = |i: usize| {
        let (id, name) = (format!("x{i}"), format!("{:02}", i * 7 % 60));
        let maybe = Agent { doing: "May be waiting for your answer".into(), name: name.clone(), ..agent(&id, "waiting") };
        let asked = Agent { asks: "Shall I?".into(), new: true, name, ..agent(&id, "idle") };
        if i.is_multiple_of(2) { maybe } else { Agent { quiet: 60 + (i * 11 % 60) as i64, ..asked } }
    };
    d.agents = (0..60).map(of).collect();
    d.look();
    let view = d.screen.view.clone().unwrap();
    let all = d.screen.everybody(&view);
    assert!(all.iter().all(|a| d.screen.section(a) == Section::Maybe));
    let (waiting, ended) = all.split_at(30);
    assert!(waiting.iter().all(|a| a.group == Group::Waiting) && waiting.is_sorted_by_key(|a| &a.name));
    assert!(ended.iter().all(|a| a.group == Group::Idle) && ended.is_sorted_by_key(|a| a.quiet));
}

/// Who begins to ask while the user has read on is above the edge: he has not seen it, so he is told once he is gone.
#[test]
fn who_begins_to_ask_out_of_sight_is_told() {
    let (down, wheel) = (Key::Down, Key::Wheel(5));
    // A list on a phone, where the selected row stays in sight, or the wheel has turned it; and the two long pages.
    for (size, page, read_on) in [
        ((13, 60), "", down),
        ((21, 60), "", wheel.clone()),
        ((24, 80), "o", Key::PageDown),
        ((40, 120), "o", Key::PageDown),
        ((12, 80), "w", wheel),
    ] {
        let mut d = Desk::new();
        (d.size, d.screen.kept.alerts) = (size, true);
        let unknown = |i: i32| Agent { question: "?".into(), doing: "State unknown".into(), ..agent(&format!("m{i:02}"), "waiting") };
        let done = |i: i32| Agent {
            ended: Some(clock::stamp_of(clock::now() as i64 - 60)),
            note: "A word. ".repeat(40),
            ..agent(&format!("d{i}"), "idle")
        };
        d.agents = (0..6).map(|i| agent(&format!("{i:02}"), "working")).chain((0..20).map(unknown)).chain((0..12).map(done)).collect();
        d.look();
        d.look();
        d.keys([Key::Look]);
        d.letters(page);
        d.keys(std::iter::repeat_n(read_on, 11));
        d.screen.tasks.clear();
        (d.agents[5].group, d.agents[5].doing) = (Group::Needs, "Needs your permission".into());
        d.look();
        assert!(!d.shows("NEEDS YOU") && !d.shows("Agent 05"), "{size:?} {}", d.draw());
        d.keys([Key::Wheel(0), Key::Away]);
        d.look();
        d.look();
        assert_eq!(d.told(), ["Agent 05: Needs your permission"], "{size:?} {page} {}", d.draw());
    }
}

/// Nor does the page on which he writes to it tell him that it has begun to ask.
#[test]
fn who_begins_to_ask_behind_a_message_on_a_phone_is_told() {
    let mut d = Desk::new();
    (d.size, d.screen.kept.alerts) = ((36, 44), true);
    d.look();
    d.look();
    d.keys([Key::Look]);
    d.letters("mhello");
    (d.agents[1].group, d.agents[1].doing) = (Group::Needs, "Needs your permission".into());
    d.look();
    d.letters("!");
    assert!(d.shows("hello!") && !d.shows("Needs your permission"), "{}", d.draw());
    d.keys([Key::Away]);
    d.look();
    d.look();
    assert_eq!(d.told(), ["Agent b: Needs your permission"]);
}

/// Nor do its details, once he has read on there.
#[test]
fn who_begins_to_ask_above_the_details_that_are_read_is_told() {
    for (size, down) in [((24, 80), Key::PageDown), ((40, 120), Key::PageDown), ((36, 44), Key::Wheel(5))] {
        let mut d = Desk::new();
        (d.size, d.screen.kept.alerts) = (size, true);
        let long = "A word and another one. ".repeat(60);
        let steps = (0..30).map(|i| (None, "bash".into(), format!("echo {i}"))).collect();
        d.agents[1] = Agent { note: long.clone(), task: long.clone(), asked: long, steps, ..agent("b", "working") };
        d.look();
        d.look();
        d.keys([Key::Look, Key::Enter, down.clone(), down]);
        (d.agents[1].group, d.agents[1].doing) = (Group::Needs, "Needs your permission".into());
        d.look();
        assert!(!d.shows("Agent b") && !d.shows("Needs your permission"), "{size:?}\n{}", d.draw());
        d.keys([Key::Away]);
        d.look();
        d.look();
        assert_eq!(d.told(), ["Agent b: Needs your permission"], "{size:?}");
    }
}

#[test]
fn a_question_on_a_lost_computer_stays_in_the_list() {
    for size in [(36, 50), FULL] {
        let mut d = Desk::new();
        (d.size, d.screen.kept.idle) = (size, false);
        // However many have finished since.
        let done = |id: &str, quiet: i64| Agent { alone: true, quiet, ..agent(id, "idle") };
        let here = || (0..6).map(|i| done(&format!("h{i}"), 120 + i)).chain((0..5).map(|i| agent(&format!("w{i}"), "working"))).collect();
        let asked = || Agent { asks: "Shall I delete it?".into(), ..done("q", 900) };
        let lost = || MachineLook { look: present("studio", vec![asked()]).look, ..away("studio", 60.0, vec![asked()]) };
        for studio in [present("studio", vec![asked()]), lost()] {
            d.screen.looked(Ok(crate::machine::merged(vec![present("here", here()), studio])));
            assert!(d.shows("MAY NEED YOU") && d.shows("Shall I delete it?"), "{size:?} {}", d.draw());
        }
    }
}

#[test]
fn what_is_typed_takes_no_news_away() {
    for keys in ["mgo on", "/cart", "cLuna"] {
        let mut d = Desk::new();
        d.agents[2].group = Group::Needs; // so the first line tells something else
        d.look();
        d.now.cut = vec![cut("Fix the cart")];
        d.look();
        assert!(d.shows("Fix the cart ended in the middle of its work"));
        // The first key was on its way already, and the field lies over the news.
        for key in keys.chars() {
            clock::LATER.set(clock::LATER.get() + 0.3);
            d.letters(&key.to_string());
        }
        d.keys([Key::Esc]);
        assert!(d.shows("Fix the cart ended"), "{keys} {}", d.draw());
    }
    // In a window that is too small for the field nothing lies over them.
    let mut d = Desk::new();
    d.letters("/");
    d.size = (9, 80);
    d.keys([Key::Resize]);
    d.now.cut = vec![cut("Fix the cart")];
    d.look();
    assert!(d.shows("Fix the cart"), "{}", d.draw());
    for _ in 0..2 {
        clock::LATER.set(clock::LATER.get() + 1.0);
        d.letters(" ");
    }
    assert!(!d.shows("Fix the cart"), "{}", d.draw());
}

#[test]
fn a_tap_that_puts_a_warning_away_quits_nothing() {
    for size in [(36, 50), (44, 40), (60, 60)] {
        let mut d = phone(size, "git push");
        d.letters("mdraft");
        d.keys([Key::Esc]);
        d.letters(",");
        d.keys(std::iter::repeat_n(Key::Wheel(1), 20));
        d.screen.before = None;
        let line = |d: &mut Desk, words: &str| d.draw().lines().position(|line| line.contains(words)).unwrap() as i32;
        let quit = line(&mut d, "Quit");
        assert_eq!(d.screen.press(Key::Tap(6, quit), size.0, size.1), Flow::GoOn);
        d.screen.before = None;
        let warning = line(&mut d, "Your unsent");
        assert!(warning > quit + 1, "{}", d.draw());
        assert_eq!(d.screen.press(Key::Tap(6, warning), size.0, size.1), Flow::GoOn, "{size:?} {}", d.draw());
        assert!(!d.shows("Your unsent") && !d.screen.drafts.is_empty(), "{}", d.draw());
    }
}

#[test]
fn what_is_watched_only_says_so_below_its_houses() {
    for size in [(24, 90), (30, 110), (36, 80), (40, 110), (40, 136), (44, 150)] {
        let mut d = Desk::new();
        d.size = size;
        let machines = ["one", "two", "three"].map(|name| {
            let mut m = present(name, vec![agent(name, "working")]);
            m.look = Some(Snapshot { omp: true, today: Some(12.0), ..(**m.look.as_ref().unwrap()).clone() }.into());
            MachineLook { watch_only: name == "two", ..m }
        });
        d.screen.looked(Ok(crate::machine::merged(machines.into())));
        let page = d.draw();
        assert!(
            size.0 < 36 || size.1 >= SPLIT || page.contains("watch only") && page.matches("Memory 50%").count() == 3,
            "{size:?}\n{page}"
        );
    }
}

#[test]
fn nothing_stands_on_the_load_beside_a_wide_list() {
    for size in [(20, 212), (28, 240), (35, 220)] {
        let mut d = Desk::new();
        d.size = size;
        d.now.history = vec![40.0; 60];
        d.look();
        assert!(d.shows("last 3 min") && d.draw().lines().filter(|line| line.contains("Agent b")).count() == 2, "{size:?}\n{}", d.draw());
    }
}

#[test]
fn many_agents_still_live_with_their_computer() {
    for (size, count) in [((44, 150), 20), ((40, 100), 24)] {
        let mut d = Desk::new();
        d.size = size;
        let those = |of: &str| (0..count / 2).map(|i| agent(&format!("{of}{i}"), "working")).collect();
        d.screen.looked(Ok(crate::machine::merged(vec![present("here-1", those("a")), present("studio", those("b"))])));
        let houses = houses(&mut d);
        let apart = houses.windows(2).filter(|two| two[1].0 - two[0].1 > 2).count();
        assert_eq!((houses.len(), apart), (count, 1), "{size:?}\n{}", d.draw());
    }
}

#[test]
fn what_ends_on_another_computer_is_told_once() {
    use crate::model::MachineLook;
    let on = |mut cut: Cut, paseo: bool| {
        (cut.machine, cut.paseo) = (Some("studio".into()), paseo);
        cut
    };
    let mut d = Desk::new();
    let mut look = |cut: &[Cut], problem: &str, missing: bool| {
        let there = Snapshot { agents: vec![agent("a", "working")], cut: cut.into(), missing, ..Snapshot::default() };
        let there = (problem.is_empty()).then(|| Arc::new(there));
        let here = MachineLook::of("here", "", Some(Snapshot::default().into()));
        let machines = vec![here, MachineLook::of("studio", problem, there.clone())];
        d.screen.looked(Ok(View { now: there.map_or(Snapshot::default(), |s| (*s).clone()), machines }));
        let first = d.draw().lines().next().unwrap().split("   ").next().unwrap().trim().to_owned();
        let count = d.screen.failures.len();
        (first, count)
    };
    let dark = "All dark. Nochka checked: nobody needs you.";
    let gone = [on(cut("Fix the cart"), false)];
    assert_eq!(look(&[], "", false), (dark.into(), 0));
    assert_eq!(look(&[], "not reachable, trying again", false).0, "Nochka cannot see studio right now.");
    assert_eq!(look(&[], "", true).0, "Nochka cannot see everyone right now."); // it still looks for somebody
    let told = "All dark, but Fix the cart · studio ended in the middle of its work.";
    assert_eq!(look(&gone, "", false), (told.into(), 1));
    // It is away again before that is forgotten there.
    look(&[], "not reachable, trying again", false);
    assert_eq!(look(&gone, "", false), (told.into(), 1));
    look(&[], "", false);
    let of_paseo = ["Draw the map", "Pay the bills"].map(|name| on(cut(name), true));
    assert_eq!(look(&of_paseo, "", false).1, 2);
    d.read();
    d.letters("j");
    assert!(d.shows("All dark, but Paseo · studio was closed while 2 of its agents were at work."), "{}", d.draw());
}

#[test]
fn a_phone_tells_who_is_gone_wherever_the_user_is() {
    let gone = "Fix the cart ended in the middle";
    let words = |d: &mut Desk| {
        let page = d.draw().replace(['█', '▀', '▄'], " ");
        page.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    for size in [(36, 44), (30, 32), (14, 32)] {
        let mut d = Desk::new();
        d.size = size;
        d.agents.clear(); // it was the only one
        d.now.cut = vec![cut("Fix the cart")];
        d.look();
        assert!(words(&mut d).contains(&format!("All dark, but {gone} of its work.")), "{}", d.draw());
        d.read();
        d.keys([Key::Down]);
        assert!(!words(&mut d).contains(gone));
        d.size = size;
        d.agents = (1..40).map(|i| Agent { asks: String::new(), ..agent(&i.to_string(), "working") }).collect();
        d.now.cut.push(cut("Draw the map"));
        d.look();
        d.letters("/Agent 7\n");
        assert!(words(&mut d).contains("! Draw the map ended in the middle"), "{size:?}\n{}", d.draw()); // though it searches
        d.keys([Key::Esc]);
        d.screen.top = 5; // the sentence is above the edge
        assert!(words(&mut d).contains("Draw the map ended in the middle"), "{size:?}\n{}", d.draw());
    }
}

#[test]
fn turning_to_a_small_window_takes_no_message_away() {
    let mut d = Desk::new();
    d.size = (9, 40);
    d.now.cut = vec![cut("Fix the cart")];
    d.look();
    d.read();
    d.keys([Key::Look]);
    assert!(d.draw().split_whitespace().collect::<Vec<_>>().join(" ").contains("Fix the cart ended"), "{}", d.draw());
    d.letters("j");
    assert!(!d.shows("Fix the cart"));
    // Nor does a key while something else is told.
    d.now.cut.push(cut("Draw the map"));
    d.look();
    d.read();
    d.agents[0].group = Group::Needs;
    d.look();
    d.keys([Key::Down, Key::Down]);
    d.agents[0].group = Group::Working;
    d.look();
    assert!(d.draw().split_whitespace().collect::<Vec<_>>().join(" ").contains("Draw the map ended"), "{}", d.draw());
}

#[test]
fn paseo_that_is_closed_takes_its_agents_with_it() {
    let mut d = Desk::new();
    d.agents.truncate(1);
    d.now.off = Off::Closed;
    d.now.cut = ["Draw the map", "Pay the bills"].map(|name| Cut { paseo: true, ..cut(name) }).into();
    for _ in 0..2 {
        d.look();
        assert!(d.shows("All dark, but Paseo was closed while 2 of its agents were at work."), "{}", d.draw());
    }
    d.read();
    d.letters("j");
    d.look();
    assert!(!d.shows("were at work") && d.screen.failures.is_empty());
    // Until its user has seen it, that stays, even where there is nothing else to see any more.
    let mut d = Desk::new();
    d.now.cut = vec![Cut { paseo: true, ..cut("Draw the map") }];
    d.look();
    d.screen.looked(Err(Trouble::Closed));
    assert!(d.shows("Paseo is not running.") && d.shows("! Paseo was closed while 1 of its agents was at work"), "{}", d.draw());
}

#[test]
fn what_happened_is_told_to_its_end_on_every_width() {
    for (lang, end) in [(Lang::En, "of their work"), (Lang::Tr, "ortasında kapandı")] {
        for (h, w) in [12, 18, 36].into_iter().flat_map(|h| (32..110).map(move |w| (h, w))) {
            let mut d = Desk::new();
            crate::lang::set(lang);
            (d.size, d.now.time) = ((h, w), "18:15:07".into());
            d.look();
            d.screen.failures.push_back(Failure::Cut(vec![cut("Agent d"), cut("Agent e")]));
            let words = d.draw().replace(['█', '▀', '▄'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
            let names = words.contains("Agent d, Agent e.") || words.contains("Agent d, Agent e");
            assert!(words.contains(end) || names, "{lang:?} {h}x{w}\n{}", d.draw());
        }
    }
    crate::lang::set(Lang::En);
}

#[test]
fn everybody_who_is_gone_is_named() {
    let name = |i: usize| format!("Round the totals of the cart, part {i:02}");
    let of_width = |w: i32| [(24, w, 2), (24, w, 3), (24, w, 6), (40, w, 8)];
    for (h, w, count) in (32..=320).step_by(4).flat_map(of_width) {
        let mut d = Desk::new();
        d.size = (h, w);
        d.now.cut = (0..count).map(|i| cut(&name(i))).collect();
        d.look();
        let words = d.draw().replace(['█', '▀', '▄'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
        assert!((0..count).all(|i| words.contains(&name(i))), "{h}x{w}\n{}", d.draw());
        d.read();
        d.letters("j");
        assert!(!d.shows("part 00"));
    }
}

#[test]
fn a_note_hides_no_question_for_good() {
    for (h, w) in (12..44).step_by(3).flat_map(|h| [(h, 44), (h, 80), (h, 120)]) {
        let mut d = asked(1);
        let one = d.agents.pop().unwrap();
        let with = |i: usize| Agent { id: i.to_string(), full: i.to_string(), asks: format!("Is it number {i}?"), ..one.clone() };
        d.agents = (0..9).map(with).collect();
        d.size = (h, w);
        d.look();
        d.screen.failures.push_back(Failure::Cut((0..3).map(|i| cut(&format!("Round the totals of the cart, part {i}"))).collect()));
        d.letters("o");
        let page = d.draw();
        d.letters("o");
        for (i, a) in d.agents.iter().enumerate() {
            let is_read = d.screen.section(a) != Section::Maybe;
            assert_eq!(is_read, page.contains(&format!("number {i}?")), "{h}x{w} {i}\n{page}");
        }
    }
}

#[test]
fn a_page_that_closes_by_itself_was_not_read() {
    let mut d = Desk::new();
    let asks =
        Agent { asks: "Shall I push it?".into(), new: true, ended: Some(clock::stamp_of(clock::now() as i64)), ..d.agents[2].clone() };
    d.agents[2] = asks.clone();
    d.look();
    d.screen.selected = Some("c".into());
    d.letters("\n");
    d.agents.remove(2);
    d.look();
    d.agents.push(asks);
    d.look();
    assert!(d.shows("Agent c has a question for you."));
}

#[test]
fn a_second_request_is_news_too() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    d.look();
    let mut asks = |question: &str| {
        (d.agents[1].alone, d.agents[1].group, d.agents[1].doing) = (true, Group::Needs, "Needs your permission".into());
        d.agents[1].question = question.into();
        d.look();
        std::mem::take(&mut d.screen.tasks).len()
    };
    assert_eq!([asks(""), asks("make"), asks("make (+1)"), asks("git push"), asks("git push")], [1, 0, 0, 1, 0]);
    // It went on, and the next request is known only a look later: that is one, not two.
    (d.agents[1].group, d.agents[1].question) = (Group::Working, String::new());
    d.look();
    let mut asks = |question: &str| {
        (d.agents[1].group, d.agents[1].question) = (Group::Needs, question.into());
        d.look();
        std::mem::take(&mut d.screen.tasks).len()
    };
    assert_eq!([asks(""), asks("rm -r x"), asks("rm -r x")], [1, 0, 0]);
}

#[test]
fn an_unanswered_look_at_the_requests_ends_no_question() {
    let mut d = Desk::new();
    d.screen.kept.alerts = true;
    let asks = |d: &mut Desk, id: &str| {
        (d.agents[1].group, d.agents[1].doing) = (Group::Needs, "Needs your permission".into());
        let (tool, text) = ("bash".into(), "git push".into());
        d.agents[1].requests = vec![Request { id: id.into(), tool, text, complete: true, checking: false, input: String::new() }];
        d.look();
        std::mem::take(&mut d.screen.tasks).iter().filter(|task| matches!(task, Task::Notify(_))).count()
    };
    d.look();
    assert_eq!((asks(&mut d, "one") > 0, asks(&mut d, "one")), (true, 0));
    d.letters("a");
    (d.agents[1].group, d.agents[1].doing) = (Group::Waiting, "State unknown".into());
    d.agents[1].requests.clear();
    for _ in 0..4 {
        d.look();
    }
    assert!(d.screen.ask.is_some());
    assert_eq!(asks(&mut d, "one"), 0); // it is the same one
    assert!(asks(&mut d, "two") > 0); // answered elsewhere, and it asks again
}

#[test]
fn what_is_allowed_is_what_was_shown() {
    let mut d = Desk::new();
    for (key, last) in [("y", r#" --input={"command":"git push"}"#), ("n", "")] {
        d.asks(&["git push"]);
        d.agents[1].requests[0].input = r#"{"command":"git push"}"#.into();
        d.look();
        d.screen.answered.clear();
        d.letters("a");
        d.later();
        d.letters(key);
        let verb = if key == "y" { "allow" } else { "deny" };
        assert_eq!(d.sent(), [format!("paseo permit {verb} full-b req-1{last}")]);
    }
}

#[test]
fn a_request_that_is_still_checked_says_so() {
    let mut d = Desk::new();
    d.asks(&["git push"]);
    (d.agents[1].requests[0].complete, d.agents[1].requests[0].checking) = (false, true);
    d.look();
    d.letters("a");
    assert!(d.shows("Checking for a few seconds") && !d.shows("cannot verify"));
    d.later();
    d.letters("y");
    assert!(d.sent().is_empty());
}

/// Two agents at work on a laptop that goes to sleep without them, and an idle one, with the page for whoever leaves.
fn leaving() -> Desk {
    let mut d = Desk::new();
    for a in &mut d.agents {
        (a.may_ask, a.awake, a.tool) = (Some(false), if a.group == Group::Working { Awake::Yes } else { Awake::No }, "claude".into());
        a.limited_by = "Claude".into();
    }
    d.now.rest = Rest { nap: Nap::After(10), lid: Lid::Sleeps, ..Rest::default() };
    d.letters("w");
    d
}

fn limit(provider: &str, tier: &str, used: f64) -> Provider {
    let window = Window { key: 18000, tier: tier.into(), used, resets: clock::now() + 3700.0 };
    Provider { name: provider.into(), accounts: vec![Account { name: "me".into(), plan: String::new(), windows: vec![window] }] }
}

impl Desk {
    /// The page before the user goes, after this has changed.
    fn leaves(&mut self, change: impl Fn(&mut Desk)) -> String {
        change(self);
        self.look();
        self.words()
    }

    /// All words on the screen in one line, without what is drawn beside them.
    fn words(&mut self) -> String {
        let drawn = |word: &&str| word.contains(['█', '▀', '▄']);
        self.draw().split_whitespace().filter(|word| !drawn(word)).collect::<Vec<_>>().join(" ")
    }
}

#[test]
fn what_is_left_is_told_before_the_user_goes() {
    let mut d = with_yarn(FULL);
    d.letters("w");
    let one = "◕ Agent 7 has stopped, 2 left: Ask for the key · Push it";
    assert!(d.words().contains("Nobody is working.") && d.words().contains(one), "{}", d.draw());
    // It holds up nobody, so the light stays out.
    assert!(!d.grid().cells.iter().any(|cell| cell.style.color == Color::Cat || cell.style.color == Color::Dusk), "{}", d.draw());
    // Also once he knows, but not for longer than an hour.
    d.screen.read.extend(d.agents[7].endings());
    assert!(d.leaves(|_| ()).contains(one), "{}", d.draw());
    let both = d.leaves(|d| stops_early(&mut d.agents[3], 60, &["Push it"]));
    assert!(both.contains("◕ Agent 3, Agent 7 have stopped, with work left to do"), "{}", d.draw());
    let asks = d.leaves(|d| (d.agents[3].new, d.agents[3].asks) = (true, "Which one?".into()));
    assert!(asks.contains("Agent 3 has finished and asks: Which one?") && asks.contains(one), "{}", d.draw());
    assert!(!d.leaves(|d| d.agents[7].quiet = 4000).contains("has stopped"), "{}", d.draw());
    // A job that one has left behind ends with the computer.
    let busy = |d: &mut Desk| {
        stops_early(&mut d.agents[7], 60, &["Push it"]);
        d.agents[7].doing = "1 left, a job is still running".into();
    };
    assert!(!d.leaves(busy).contains("Nobody is working."), "{}", d.draw());
}

#[test]
fn one_that_paseo_has_closed_has_nothing_left_to_lose() {
    let mut d = Desk::new();
    let failed = Agent { alone: false, closed: true, found: true, pid: None, ..agent("f", "needs") };
    d.screen.kept.alerts = true;
    (0..3).for_each(|_| d.look());
    d.agents = vec![Agent { doing: "Failed and stopped".into(), question: String::new(), requests: vec![], ..failed }];
    d.look();
    assert!(d.shows("Agent f needs you.") && !d.shows("x stop") && d.screen.tasks.is_empty(), "{}", d.draw()); // told before
    d.letters("m");
    assert!(d.shows("Your message starts it again"), "{}", d.draw());
    d.keys([Key::Esc]);
    d.letters("w");
    assert!(!d.shows("IF YOU RESTART") && !d.shows("will stop"), "{}", d.draw());
}

#[test]
fn whether_the_user_can_go() {
    let sleeps = |some: &'static [usize]| move |d: &mut Desk| some.iter().for_each(|i| d.agents[*i].awake = Awake::No);
    let nap = |nap: Nap| {
        move |d: &mut Desk| {
            sleeps(&[0, 1])(d);
            d.now.rest.nap = nap;
        }
    };
    type Case<'a> = (&'a dyn Fn(&mut Desk), &'a [&'a str]);
    let cases: &[Case] = &[
        (
            &|_| {},
            &[
                "You can go. Leave the lid open.",
                "All 2 keep working.",
                "✓ no agent waits for you",
                "✓ no agent is set to ask for permissions",
                "awake as long as they work",
                "– usage limits are not known",
                "All 2 pause until you open it.",
            ],
        ),
        (&|d| d.now.rest.lid = Lid::Stays, &["You can go, and close the lid.", "The same as with the lid open."]),
        (&|d| d.now.rest.lid = Lid::Unknown, &["You can go. BEFORE", "whodo cannot tell what happens then."]),
        (&|d| d.now.rest.lid = Lid::None, &["You can go. BEFORE"]),
        (
            &|d| d.agents[0].group = Group::Needs,
            &["Agent a needs you before you go.", "Of 2 agents, 1 will keep working without you.", "▲ Agent a"],
        ),
        (
            &|d| {
                (d.agents[0].group, d.agents[0].doing, d.agents[0].question) =
                    (Group::Needs, "Needs your permission".into(), "git push".into())
            },
            &["▲ Agent a Needs your permission: git push"],
        ),
        (&|d| d.agents[0].stuck = true, &["Agent a may need you before you go.", "! Agent a may be stuck"]),
        (
            &|d| (d.agents[2].new, d.agents[2].asks) = (true, "Shall I?".into()),
            &["Agent c may need you before you go.", "? Agent c has finished and asks: Shall I?", "All 2 keep working"],
        ),
        // A question that was read is still open.
        (
            &|d| d.agents[2].asks = "Shall I?".into(),
            &["You can go, but Agent c waits for your answer.", "? Agent c waits for your answer: Shall I?", "All 2 keep working"],
        ),
        (
            &|d| {
                d.agents.push(agent("d", "idle"));
                d.agents[2..].iter_mut().for_each(|a| a.asks = "Shall I?".into())
            },
            &["You can go, but 2 agents wait for your answer."],
        ),
        (&|d| d.agents[0].may_ask = Some(true), &["You can go, but Agent a may stop.", "? Agent a may stop to ask for a permission"]),
        (&|d| d.agents[1].may_ask = None, &["You can go, but Agent b may stop.", "whodo cannot tell"]),
        // That is no setting, but whoever leaves should know it.
        (&|d| (d.agents[1].alone, d.agents[1].tool) = (true, "opencode".into()), &["– OpenCode may ask before it reads a .env file"]),
        // It sleeps for sure, once somebody is done, or once another program lets it.
        (&sleeps(&[0, 1]), &["Not yet:", "goes to sleep within 10 min.", "All 2 pause until you are back.", "! nothing keeps"]),
        (&sleeps(&[1]), &["You can go, but Agent b may stop.", "goes to sleep once Agent a is done"]),
        (
            &|d| {
                sleeps(&[1])(d);
                d.agents[2].awake = Awake::Yes
            },
            &["You can go, but Agent b may stop.", "awake: Agent a, Agent c"],
        ),
        (
            &|d| {
                sleeps(&[0, 1])(d);
                d.now.rest.held = vec!["Music".into()]
            },
            &["You can go, but 2 agents may stop.", "awake: Music"],
        ),
        (&nap(Nap::Dark), &["You can go, but 2 agents may stop.", "stays awake only while its display is on"]),
        (&nap(Nap::Unknown), &["You can go, but 2 agents may stop.", "whodo cannot tell whether"]),
        (&nap(Nap::Never), &["You can go. Leave the lid open.", "does not go to sleep by itself"]),
        (&nap(Nap::Kept), &["You can go. Leave the lid open.", "awake"]),
        // Claude Code lets go of it every now and then, which is enough unless somebody else holds on.
        (
            &|d| d.agents.iter_mut().for_each(|a| a.awake = Awake::Barely),
            &["You can go, but 2 agents may stop.", "? Claude Code keeps", "with a gap every 4 min", "none is sure to keep working"],
        ),
        (&|d| d.agents[0].awake = Awake::Barely, &["You can go, but Agent a may stop.", "goes to sleep once Agent b is done"]),
        (
            &|d| (d.agents[2].doing, d.agents[2].awake) = ("Done, but a job is still running".into(), Awake::Yes),
            &["You can go. Leave the lid open.", "All 3 keep working."],
        ),
        (
            &|d| {
                (d.agents[0].group, d.agents[1].over_ssh) = (Group::Needs, true);
            },
            &["Agent a needs you before you go.", "Of 2 agents, 1 will stop."],
        ),
        // One that is done has left something at work.
        (&|d| d.agents[2].subagents = vec!["look around".into()], &["You can go, but Agent c may stop.", "Of 3 agents, 2 will keep"]),
        // One that waits for the user may let it sleep any time.
        (
            &|d| {
                sleeps(&[0, 1])(d);
                (d.agents[2].group, d.agents[2].awake) = (Group::Needs, Awake::Yes)
            },
            &["Agent c needs you before you go.", "Of 3 agents, none is sure to keep working.", "awake: Agent c"],
        ),
        (
            &|d| d.now.rest.battery = Some((41, Some(130))),
            &["You can go, but", "runs on battery.", "41%, for about 2 h", "All 2 keep working, for now."],
        ),
        (&|d| d.now.rest.battery = Some((41, Some(30))), &["Not yet: the battery of", "will not last."]),
        (&|d| d.now.rest.battery = Some((12, None)), &["Not yet: the battery of", "will not last."]),
        (
            &|d| d.now.limits = vec![limit("Claude", "", 85.0)],
            &["You can go, but the Claude 5 h limit is near.", "! Claude 5 h limit 85% used", "All 2 keep working, for now."],
        ),
        (
            &|d| d.now.limits = vec![limit("Claude", "", 100.0)],
            &["You can go, but the Claude 5 h limit is used up.", "! Claude 5 h limit used up, next reset in 1 h", "Of 2 agents, none"],
        ),
        (
            &|d| d.now.limits = vec![limit("Claude", "", 20.0), limit("Codex", "", 100.0)],
            &["You can go. Leave the lid open.", "✓ no usage limit is near"],
        ),
        // One for some models matters to whoever uses them.
        (
            &|d| {
                d.now.limits = vec![limit("Claude", "opus", 99.5)];
                d.agents[0].model = "claude-opus-5-6".into()
            },
            &["the Claude Opus 5 h limit is used up.", "Of 2 agents, 1 will keep"],
        ),
        (&|d| d.now.disk_free = 2.0, &["You can go, but the disk is nearly full.", "2 GB left"]),
        (&|d| d.now.mute = vec!["Codex".into()], &["Not everything is known right now.", "? Codex does not tell its state"]),
        (&|d| d.now.off = crate::model::Off::Broken, &["Not everything is known right now.", "? Paseo is not responding"]),
        (&|d| d.now.missing = true, &["Not everything is known right now."]),
        (&|d| d.agents.retain(|a| a.id == "c"), &["You can go. Nobody is working."]),
        (
            &|d| d.agents[0].over_ssh = true,
            &[
                "You can go, but Agent a may stop.",
                "? Agent a may lose the SSH connection: whodo cannot tell whether the computer you connect from goes to sleep",
                "IF THE SSH CONNECTION ENDS 1 will stop, 1 will keep working. ! Agent a would go on in tmux",
            ],
        ),
    ];
    for size in [FULL, (60, 60), (90, 34)] {
        for (i, (change, says)) in cases.iter().enumerate() {
            let mut d = leaving();
            d.size = size;
            let page = d.leaves(change);
            // On a phone the title comes first.
            for words in says.iter().map(|words| if size.1 < super::PHONE { words.trim_end_matches(" BEFORE") } else { words }) {
                assert!(page.contains(words), "{size:?} {i}: no {words:?} in {page}");
            }
        }
    }
    let without = |change: &dyn Fn(&mut Desk), words: &str| assert!(!leaving().leaves(change).contains(words), "{words}");
    without(&|d| d.now.rest.lid = Lid::None, "CLOSE THE LID");
    without(&|d| d.agents[2].asks = "Shall I?".into(), "no agent waits for you");
    // Of a week there is a lot left at 85%.
    let week = |used: f64| {
        leaving().leaves(|d| {
            d.now.limits = vec![limit("Claude", "", used)];
            d.now.limits[0].accounts[0].windows[0].key = 7 * 86400;
        })
    };
    assert!(week(85.0).contains("✓ no usage limit is near") && week(96.0).contains("limit is near."));
    // Of two accounts omp takes the one with room; which one Claude Code uses nobody knows.
    let two = |tool: &str| {
        leaving().leaves(|d| {
            d.agents.iter_mut().for_each(|a| (a.tool, a.model) = (tool.into(), "claude-opus-5-6".into()));
            let more = limit("Claude", "", 100.0).accounts;
            d.now.limits = vec![limit("Claude", "", 10.0)];
            d.now.limits[0].accounts.extend(more);
        })
    };
    let page = two("omp");
    assert!(page.contains("✓ no usage limit is near: 1 of 2 Claude accounts used up, omp takes another"), "{page}");
    assert!(two("claude").contains("limit is used up."));
    // A limit that is not known is not far away, and one for other models is none.
    without(&|d| d.now.limits = vec![limit("Codex", "", 2.0)], "no usage limit");
    without(&|d| d.now.limits = vec![limit("Claude", "opus", 100.0)], "used up");
    // In a wide window two ways stand side by side, and what comes third below them.
    let mut d = leaving();
    d.size = (48, 142);
    d.leaves(|d| d.agents[0].over_ssh = true);
    let (page, line) = (d.draw(), |page: &str, words: &str| page.lines().position(|line| line.contains(words)).unwrap());
    assert_eq!(line(&page, "IF YOU WALK AWAY"), line(&page, "IF YOU CLOSE THE LID"), "{page}");
    assert!(line(&page, "IF THE SSH CONNECTION ENDS") > line(&page, "✓ no agent waits for you"), "{page}");
    // What was known some time ago is no answer.
    let mut d = leaving();
    d.screen.at -= 30.0;
    assert!(d.shows("Not everything is known right now.") && !d.shows("IF YOU"));
}

#[test]
fn nobody_goes_in_false_comfort() {
    let mut d = leaving();
    let (working, idle) = ([Group::Working, Group::Waiting], [Group::Needs, Group::Idle]);
    let naps = [Nap::Never, Nap::Kept, Nap::Unknown, Nap::Dark, Nap::After(3)];
    // One battery, limit, doubt or question at a time, also one that was read.
    let odd = [
        (None, 0.0, false, "", true),
        (Some((90, None)), 0.0, false, "", true),
        (None, 99.0, false, "", true),
        (None, 0.0, true, "", true),
        (None, 0.0, false, "Shall I?", true),
        (None, 0.0, false, "Shall I?", false),
    ];
    for group in working.into_iter().chain(idle) {
        for may_ask in [None, Some(false), Some(true)] {
            for awake in [Awake::No, Awake::Barely, Awake::Yes] {
                for (nap, (battery, used, stuck, asks, new)) in naps.into_iter().flat_map(|nap| odd.map(|odd| (nap, odd))) {
                    let (stuck, asks) = (stuck && group == Group::Waiting, if group == Group::Idle { asks } else { "" });
                    let page = d.leaves(|d| {
                        let a = &mut d.agents[0];
                        (a.group, a.may_ask, a.awake, a.stuck, a.new, a.asks) = (group, may_ask, awake, stuck, new, asks.into());
                        (d.now.rest.nap, d.now.rest.battery, d.now.limits) = (nap, battery, vec![limit("Claude", "", used)]);
                    });
                    // The other one is at work, asks for nothing and keeps the computer awake.
                    let is_fine = match group {
                        Group::Needs => false,
                        Group::Idle => asks.is_empty(),
                        _ => !stuck && may_ask == Some(false) && (awake == Awake::Yes || matches!(nap, Nap::Never | Nap::Kept)),
                    };
                    let is_fine = is_fine && battery.is_none() && used < 80.0;
                    assert_eq!(
                        page.starts_with("You can go. Leave the lid open."),
                        is_fine,
                        "{group:?} {may_ask:?} {awake:?} {nap:?}: {page}"
                    );
                    let away = page.split("IF YOU").nth(1).unwrap();
                    assert_eq!(!["▲ ", "? ", "! "].iter().any(|mark| away.contains(mark)), is_fine, "{page}");
                }
            }
        }
    }
}

#[test]
fn leaving_agents_on_several_computers() {
    let mut d = leaving();
    let far = Snapshot { rest: Rest { nap: Nap::After(15), ..Rest::default() }, ..Snapshot::default() };
    let here = d.now.clone();
    let see = |d: &mut Desk, awake: Awake, problem: &str| {
        for (a, name) in d.agents.iter_mut().zip(["here", "studio", "here"]) {
            a.machine = Some(name.into());
        }
        d.agents[1].awake = awake;
        let machine = |name: &str, problem: &str, look: &Snapshot| MachineLook::of(name, problem, Some(look.clone().into()));
        let machines = vec![machine("here", "", &here), machine("studio", problem, &far)];
        d.screen.looked(Ok(View { now: Snapshot { agents: d.agents.clone(), ..Snapshot::default() }, machines }));
        d.words()
    };
    let page = see(&mut d, Awake::Yes, "");
    assert!(
        page.starts_with("You can go. Leave the lid open.") && page.contains("IF YOU CLOSE THE LID 1 will pause, 1 will keep working."),
        "{page}"
    );
    let page = see(&mut d, Awake::No, "");
    assert!(
        page.starts_with("Not yet: studio goes to sleep within 15 min.") && page.contains("! Agent b nothing keeps studio awake"),
        "{page}"
    );
    // What was started from here over SSH is lost when this computer sleeps, also if nothing else runs here.
    d.agents[1].over_ssh = true;
    let page = see(&mut d, Awake::Yes, "");
    assert!(page.contains("IF YOU CLOSE THE LID 1 will pause, 1 may stop."), "{page}");
    d.agents[0].group = Group::Idle;
    d.agents[0].awake = Awake::No;
    let page = see(&mut d, Awake::Yes, "");
    assert!(page.starts_with("You can go, but Agent b may stop."), "{page}");
    assert!(
        page.contains("? Agent b may lose the SSH connection: nothing keeps") && page.contains("IF YOU CLOSE THE LID Your agent may stop."),
        "{page}"
    );
    // The battery of this one matters for it too, and so does not knowing anything about this one.
    d.now.rest = Rest { nap: Nap::Kept, battery: Some((9, Some(20))), ..here.rest.clone() };
    let mut laptop = here.clone();
    laptop.rest = d.now.rest.clone();
    let machine = |name: &str, look: Option<&Snapshot>| {
        MachineLook::of(name, if look.is_some() { "" } else { "Paseo is not running" }, look.map(|look| look.clone().into()))
    };
    for (look, says) in [(Some(&laptop), "Not yet: the battery of"), (None, "You can go, but Agent b may stop.")] {
        let machines = vec![machine("here", look), machine("studio", Some(&far))];
        d.screen.looked(Ok(View { now: Snapshot { agents: d.agents[1..].to_vec(), ..Snapshot::default() }, machines }));
        let page = d.words();
        assert!(page.starts_with(says), "{page}");
    }
    for (name, problem) in [("here", "Paseo is not responding"), ("studio", "connecting…")] {
        let machines = [("here", &here), ("studio", &far)];
        let machines =
            machines.map(|(known, look)| MachineLook::of(known, if known == name { problem } else { "" }, Some(look.clone().into())));
        let machines = machines.into();
        d.screen.looked(Ok(View { now: Snapshot { agents: vec![], ..Snapshot::default() }, machines }));
        let page = d.words();
        assert!(page.starts_with("Not everything is known right now.") && page.contains(&format!("? {name} {problem}")), "{page}");
    }
    // Nobody is counted twice, and one computer that is switched off does not hide the answer about the others.
    d.agents[1].awake = Awake::No;
    assert!(see(&mut d, Awake::No, "").starts_with("Not yet: studio goes to sleep within 15 min."));
    d.agents[1].over_ssh = false;
    let page = see(&mut d, Awake::Yes, "not reachable, trying again");
    assert!(
        page.starts_with("You can go, but studio cannot be reached.") && page.contains("? studio not reachable, trying again"),
        "{page}"
    );
    assert!(page.contains("Your agent keeps working, for now.") && !page.contains("✓"), "{page}");
}

#[test]
fn what_ends_with_an_app_and_with_a_restart() {
    let page = |ends: [Option<&str>; 2], change: &dyn Fn(&mut Desk)| {
        let mut d = leaving();
        d.size = (90, 100);
        d.leaves(|d| {
            for (a, app) in d.agents.iter_mut().zip(ends) {
                (a.ends_with, a.tool) = (app.map(str::to_owned), "codex".into());
            }
            change(d);
        })
    };
    let quit = "IF YOU QUIT";
    for (ends, says) in [
        ([Some("Paseo"), Some("Paseo")], &["IF YOU QUIT PASEO All 2 stop. With Paseo's setting"][..]),
        (
            [Some("Paseo"), Some("Terminal")],
            &["IF YOU QUIT PASEO AND TERMINAL All 2 stop. ! Paseo Agent a ! Terminal Agent b With Paseo's"],
        ),
        ([Some(""), Some("Terminal")], &["IF YOU QUIT TERMINAL 1 will stop, 1 will keep working. ! Terminal Agent b In a terminal,"]),
        ([Some(""), Some("")], &["IF YOU CLOSE THEIR WINDOWS That stops nobody. They run without a window."]),
        // Where one of them runs is not known, so nobody can tell that it goes on.
        ([None, Some("Terminal")], &["IF YOU QUIT TERMINAL 1 will stop, 1 may stop. ! Terminal Agent b ? Agent a whodo cannot tell"]),
    ] {
        let page = page(ends, &|d| (d.agents[0].alone, d.agents[1].alone) = (ends[0] != Some("Paseo"), ends[1] != Some("Paseo")));
        assert!(says.iter().all(|words| page.contains(words)), "{ends:?} {page}");
        assert!(page.contains("RESTART THIS"), "{page}");
    }
    let nothing = page([None, None], &|_| {});
    assert!(!nothing.contains(quit) && !nothing.contains("THEIR WINDOWS"), "{nothing}");
    let three = page([Some("Ghostty"), Some("Terminal")], &|d| {
        let more = Agent { ends_with: Some("kitty".into()), ..agent("d", "working") };
        d.agents.push(more);
    });
    assert!(three.contains("IF YOU QUIT THEIR APPS All 3 stop. ! Ghostty Agent a ! Terminal Agent b ! kitty Agent d"), "{three}");

    // A restart ends all that runs here, and with it the work in /tmp.
    let some = [Some("Paseo"), Some("Terminal")];
    let restart = page(some, &|d| (d.agents[0].in_tmp, d.agents[1].alone) = (true, true));
    let told = [
        "All 2 stop. ! Agent a works in /tmp, which a restart empties",
        "Those in Paseo go on after your message",
        "Those in a terminal can be opened again: codex resume",
    ];
    assert!(told.iter().all(|words| restart.contains(words)), "{restart}");
    let restart = page(some, &|d| d.now.resumes = true);
    assert!(restart.contains("Paseo tells its agents to go on once it runs again.") && !restart.contains("in /tmp"), "{restart}");
    // What runs on another computer goes on, unless it does so in a connection from here.
    let far = page(some, &|d| d.agents[0].machine = Some("studio".into()));
    assert!(far.contains("IF YOU QUIT TERMINAL 1 will stop, 1 will keep working.") && !far.contains("PASEO"), "{far}");
    let far = page(some, &|d| (d.agents[0].machine, d.agents[0].over_ssh) = (Some("studio".into()), true));
    for way in ["IF YOU QUIT TERMINAL", "RESTART THIS"] {
        let rest = far.split(way).nth(1).unwrap();
        let end = rest.find("1 will stop, 1 may stop.").zip(rest.find("? Agent a may lose the SSH connection"));
        assert!(end.is_some_and(|(count, why)| count < 20 && why < 200), "{way} {far}");
    }
    let only_far = page(some, &|d| {
        d.agents.remove(1);
        (d.agents[0].machine, d.agents[0].over_ssh) = (Some("studio".into()), true);
    });
    assert!(only_far.contains("Your agent may stop. ? Agent a may lose the SSH connection") && !only_far.contains(quit), "{only_far}");
    let nobody = page(some, &|d| d.agents.retain(|a| a.id == "c"));
    assert!(!nobody.contains(quit) && !nobody.contains("RESTART"), "{nobody}");
    // Where there is little room a line has to do, but what would be lost is told.
    let mut d = leaving();
    for (size, whole) in [((24, 80), false), ((60, 80), true), ((60, 46), false)] {
        d.size = size;
        let page = d.leaves(|d| {
            for a in &mut d.agents {
                (a.ends_with, a.in_tmp) = (Some("Paseo".into()), true);
            }
        });
        let short = page.contains("IF YOU QUIT PASEO All 2 stop.") && page.contains("Agent a, Agent b work in /tmp");
        assert!(short && page.contains("With Paseo's setting") == whole, "{size:?} {}", d.draw());
    }
    d.size = (60, 46);
    let page = d.leaves(|d| d.agents[0].ends_with = None);
    assert!(page.contains("1 will stop, 1 may stop. ? Agent a whodo cannot tell"), "{page}");
}

/// omp goes on with another account, but only with one that has room, and only on the computer that has it.
#[test]
fn which_account_has_room() {
    let account = |name: &str, used: [f64; 2]| {
        let windows = [18000, 7 * 86400].into_iter().zip(used);
        let window = |(key, used)| Window { key, tier: String::new(), used, resets: clock::now() + key as f64 + 60.0 };
        Account { name: name.into(), plan: String::new(), windows: windows.map(window).collect() }
    };
    let claude = |accounts: &[Account]| vec![Provider { name: "Claude".into(), accounts: accounts.to_vec() }];
    let page = |tool: &str, accounts: &[Account]| {
        leaving().leaves(|d| {
            d.agents.iter_mut().for_each(|a| a.tool = tool.into());
            d.now.limits = claude(accounts);
        })
    };
    // Each of them has used up another window: on average there is half of both left.
    let none = page("omp", &[account("a", [100.0, 20.0]), account("b", [0.0, 100.0])]);
    assert!(none.starts_with("You can go, but the Claude limit is used up."), "{none}");
    assert!(none.contains("Of 2 agents, none") && none.contains("! Claude limit used up, next reset in 5 h"), "{none}");
    let one = page("omp", &[account("a", [100.0, 20.0]), account("b", [0.0, 90.0])]);
    assert!(one.starts_with("You can go. Leave the lid open.") && one.contains("1 of 2 Claude accounts used up"), "{one}");

    // The account that another computer has does not help here, and one that both have is told once.
    let far = |here: &[Account], studio: &[Account]| {
        let mut d = leaving();
        for (a, name) in d.agents.iter_mut().zip(["here", "studio", "here"]) {
            (a.machine, a.tool) = (Some(name.into()), "omp".into());
        }
        let look = |limits: &[Account]| {
            let limits = if limits.is_empty() { vec![] } else { claude(limits) };
            let rest = Rest { nap: Nap::Never, ..Rest::default() };
            Some(std::sync::Arc::new(Snapshot { limits, rest, ..Snapshot::default() }))
        };
        let machine = |name: &str, look| MachineLook::of(name, "", look);
        let machines = vec![machine("here", look(here)), machine("studio", look(studio))];
        let mut limits = vec![];
        [here, studio].iter().filter(|own| !own.is_empty()).for_each(|own| crate::limits::add(&mut limits, &claude(own)));
        d.screen.looked(Ok(View { now: Snapshot { agents: d.agents.clone(), limits, ..Snapshot::default() }, machines }));
        d.words()
    };
    let (full, free) = ([account("a", [100.0, 20.0])], [account("b", [10.0, 10.0])]);
    let page = far(&full, &free);
    assert!(page.starts_with("You can go, but the Claude 5 h limit is used up."), "{page}");
    assert!(page.contains("! Claude 5 h limit · here used up") && page.contains("Of 2 agents, 1 will keep"), "{page}");
    let page = far(&full, &full);
    assert!(page.contains("! Claude 5 h limit · here, studio used up") && page.matches("used up,").count() == 1, "{page}");
    // What nobody on its own computer knows is no comfort, but what others know is still a warning.
    let page = far(&free, &[]);
    assert!(page.contains("– usage limits are not known") && !page.contains("no usage limit is near"), "{page}");
    assert!(far(&[], &full).contains("Of 2 agents, none"));
    // Another computer may have heard of the same account later.
    let (late, early) = ([account("a", [100.0, 20.0])], [account("a", [20.0, 20.0])]);
    let page = far(&early, &late);
    assert!(page.starts_with("You can go, but the Claude 5 h limit is used up.") && page.contains("Of 2 agents, none"), "{page}");

    // Two accounts may look alike; each of them is one, however many computers there are.
    let alike = [account("a", [10.0, 20.0]), account("a", [100.0, 20.0])];
    let page = far(&alike, &free);
    assert!(page.contains("1 of 2 Claude accounts used up, omp takes another · here"), "{page}");

    // Two models, and each account has room for one of them.
    let page = leaving().leaves(|d| {
        for (a, model) in d.agents.iter_mut().zip(["claude-opus-5-6", "claude-sonnet-5-6"]) {
            (a.tool, a.model) = ("omp".into(), model.into());
        }
        let window = |tier: &str, used| Window { key: 604_800, tier: tier.into(), used, resets: clock::now() + 9e4 };
        let account =
            |opus, sonnet| Account { name: "a".into(), plan: String::new(), windows: vec![window("opus", opus), window("sonnet", sonnet)] };
        d.now.limits = claude(&[account(100.0, 0.0), account(0.0, 100.0)]);
    });
    assert!(page.contains("✓ no usage limit is near") && !page.contains("accounts used up"), "{page}");
}

#[test]
fn a_wide_window_shows_more() {
    let mut d = Desk::new();
    let reply = "Done, in three steps:\n· the cart\n· the bill, which took longer than the others because of the rounding of each of its parts\n· the rest";
    let old = agent("d", "idle");
    d.agents.push(old);
    d.agents[1].note = reply.into();
    d.agents[1].task = "Fix the cart. ".repeat(60);
    (d.agents[3].note, d.agents[3].ended) = (reply.into(), Some(clock::stamp_of(clock::now() as i64 - 60)));
    d.now.hourly = (0..24).map(f64::from).collect();
    d.now.today = Some(276.0);
    let line = |page: &str, words: &str| page.lines().position(|line| line.contains(words)).unwrap_or_else(|| panic!("{words}: {page}"));
    // The list has both, and what the agent said keeps its lines where these fit.
    d.size = (55, 222);
    d.look();
    let page = d.draw();
    assert_eq!(line(&page, "· the bill"), line(&page, "· the cart") + 1, "{page}");
    // The page of an agent: its words on the left, what it uses on the right.
    d.letters("\n");
    let page = d.draw();
    assert_eq!(line(&page, "LATEST REPLY"), line(&page, "RESOURCES"), "{page}");
    assert_eq!(line(&page, "· the bill"), line(&page, "· the cart") + 1, "{page}");
    // All of its task is there, and in a narrow window it begins there.
    assert_eq!(page.matches("cart.").count(), 60, "{page}");
    d.size = (24, 100);
    let page = d.draw();
    assert!(line(&page, "LATEST REPLY") < line(&page, "RESOURCES") && page.matches("cart.").count() < 60, "{page}");
    d.keys([Key::Esc]);
    // However long its reply is, some of its steps are in sight.
    d.agents[1].steps = vec![(None, "bash".into(), "npm test".into())];
    (d.agents[1].note, d.agents[1].task) = ("A long reply. ".repeat(70), String::new());
    d.size = (15, 190);
    d.look();
    d.letters("\n");
    assert!(d.shows("LATEST STEPS") && d.shows("npm test"), "{}", d.draw());
    d.keys([Key::Esc]);
    d.agents[1].note = reply.into();
    d.look();
    // The overview: who finished on the left, and what it cost on the right.
    d.letters("o");
    d.size = (55, 222);
    let page = d.draw();
    assert_eq!(line(&page, "FINISHED"), line(&page, "COST TODAY"), "{page}");
    assert_eq!(line(&page, "· the bill"), line(&page, "· the cart") + 1, "{page}");
    d.size = (55, 150);
    let page = d.draw();
    assert!(line(&page, "FINISHED") < line(&page, "COST TODAY"), "{page}"); // what the user came back for
}

#[test]
fn nothing_in_the_overview_hides_another_thing() {
    // All that happened, at the narrowest width with two columns: a warning, an empty list, and as many limits as there are.
    let mut d = Desk::new();
    d.size = (20, 170);
    (d.now.disk_free, d.now.disk_total) = (1.0, 100.0);
    let window = |key, tier: &str| Window { key, tier: tier.into(), used: 100.0, resets: clock::now() + 1300.0 };
    let windows = vec![window(18000, ""), window(604_800, ""), window(604_800, "opus"), window(604_800, "sonnet")];
    d.now.limits = vec![Provider { name: "Claude".into(), accounts: vec![Account { name: "me".into(), plan: "Max 20x".into(), windows }] }];
    (d.now.hourly, d.now.today) = ((0..24).map(f64::from).collect(), Some(276.0));
    d.look();
    d.letters("o");
    let page = d.draw();
    let is_alone = |text: &str| page.lines().any(|line| line.trim() == text);
    assert!(page.contains("! Disk space is low: 1 GB left  ") && is_alone("No agent has finished, and none seems stuck."), "{page}");
    assert!(page.contains("7 d Sonnet") && page.matches("100%  21 min").count() == 4, "{page}");
    // Long names end where the next column begins, and the computer is still told.
    let mut ended = agent("d", "idle");
    (ended.project, ended.ended) = ("p".repeat(120), Some(clock::stamp_of(clock::now() as i64 - 60)));
    ended.machine = Some("studio".into());
    d.agents.push(ended);
    for (size, name) in [((55, 170), "Agent d"), ((55, 100), "Agent d"), ((55, 170), "A very long name ")] {
        d.size = size;
        d.agents.last_mut().unwrap().name = name.repeat(if name.len() > 9 { 12 } else { 1 });
        d.look();
        let page = d.draw();
        let line = page.lines().find(|line| line.contains(name.trim())).unwrap();
        let place = line.find("… · studio").or(line.find("  · studio")).unwrap_or_else(|| panic!("{size:?} {page}"));
        assert!(line[..place].chars().count() < 100, "{size:?} {line}");
    }
}

#[test]
fn as_many_limits_as_there_are_have_room() {
    for kinds in 1..=7 {
        let mut d = Desk::new();
        let window = |i: i64| Window { key: 3600 * i, tier: String::new(), used: 100.0, resets: clock::now() + 1300.0 };
        let account = Account { name: "me".into(), plan: String::new(), windows: (1..=kinds).map(window).collect() };
        d.now.limits = vec![Provider { name: "Claude".into(), accounts: vec![account] }];
        d.size = (60, 170);
        d.look();
        d.letters("o");
        let page = d.draw();
        assert_eq!(page.matches("100%  21 min").count() as i64, kinds, "{page}");
    }
}

#[test]
fn a_question_with_a_long_number_is_read_only_whole() {
    let mut d = asked(1);
    d.agents[2].asks = "1234567890123456789012. Shall I push?".into();
    d.size = (20, 32);
    d.look();
    d.letters("o");
    assert!(d.draw().split_whitespace().collect::<String>().contains("1234567890123456789012.ShallIpush?"), "{}", d.draw());
}

#[test]
fn a_tap_on_the_computer_opens_the_overview() {
    for h in [11, 12, 20, 40] {
        let mut d = Desk::new();
        d.size = (h, 100);
        d.now.limits = vec![limit("Claude", "", 40.0)];
        d.look();
        let line = d.draw().lines().position(|line| line.contains("Claude 40%")).unwrap_or_else(|| panic!("{h} {}", d.draw()));
        d.screen.before = None; // it has stood there for a while
        d.keys([Key::Tap(5, line as i32)]);
        assert!(d.shows("OVERVIEW"), "{h} {}", d.draw());
    }
}

#[test]
fn a_question_counts_as_read_in_a_wide_window_too() {
    for (keys, size) in [("o", (55, 222)), ("\n", (55, 222)), ("o", (55, 120)), ("\n", (55, 120))] {
        let mut d = asked(1);
        d.size = size;
        d.look();
        d.screen.selected = Some("c".into());
        d.letters(keys);
        assert!(d.shows("Shall I push it?"));
        assert_eq!(d.screen.section(&d.agents[2]), Section::Maybe);
        d.keys([Key::Esc]);
        assert!(d.screen.section(&d.agents[2]) != Section::Maybe, "{keys:?} {size:?}");
    }
}

#[test]
fn the_list_is_sorted_by_computer_where_there_are_several() {
    let mut d = Desk::new();
    let order = |d: &mut Desk| {
        let page = d.draw();
        let mut found: Vec<(usize, &str)> =
            ["Agent a", "Agent b", "Agent d"].iter().filter_map(|name| Some((page.find(name)?, *name))).collect();
        found.sort();
        found.iter().map(|(_, name)| name.chars().last().unwrap()).collect::<String>()
    };
    d.agents = vec![agent("a", "working"), agent("b", "working"), agent("d", "working")];
    d.look();
    d.letters("sss"); // load, cost, and name again: with one computer there is nothing else
    assert!(d.shows("Sorted by project and name") && d.screen.kept.sort == 0);
    for (a, name) in d.agents.iter_mut().zip(["studio", "here", "studio"]) {
        a.machine = Some(name.into());
    }
    let look = |d: &mut Desk| {
        let machines = ["here", "studio"].map(|name| MachineLook::of(name, "", Some(Snapshot::default().into()))).into();
        d.screen.looked(Ok(View { now: Snapshot { agents: d.agents.clone(), ..Snapshot::default() }, machines }));
    };
    look(&mut d);
    assert_eq!(order(&mut d), "abd");
    d.letters("sss");
    assert!(d.shows("Sorted by machine") && d.shows("Machine ▴") && !d.shows("Agent ▴"), "{}", d.draw());
    assert_eq!(order(&mut d), "bad");
    // Kept from there, it is by name where only this computer is left.
    d.agents.iter_mut().for_each(|a| a.machine = None);
    d.look();
    assert!(d.shows("Agent ▴") && order(&mut d) == "abd");
}

#[test]
fn the_list_shows_the_load_that_it_is_sorted_by() {
    let mut d = Desk::new();
    d.agents = vec![agent("a", "working"), agent("b", "working")];
    // One was busy for half a minute and rests just now, the other one has just begun.
    (d.agents[0].cpu, d.agents[0].history) = (0.0, vec![30.0; 10]);
    (d.agents[1].cpu, d.agents[1].history) = (50.0, [vec![0.0; 9], vec![50.0]].concat());
    d.screen.kept.sort = 1;
    d.size = (40, 120);
    d.look();
    let page = d.draw();
    let line = |name: &str| page.lines().enumerate().find(|(_, line)| line.contains(name)).unwrap();
    assert!(line("Agent a").0 < line("Agent b").0, "{page}");
    assert!(line("Agent a").1.contains(" 30%") && line("Agent b").1.contains(" 5%"), "{page}");
}

#[test]
fn whoever_waits_is_named_in_the_first_line() {
    let mut d = Desk::new();
    (d.agents[2].name, d.agents[2].new, d.agents[2].asks) = ("Tax rules for 2027".into(), true, "Shall I?".into());
    for w in [76, 80, 86, 110, 222] {
        d.size = (30, w);
        d.look();
        assert!(d.draw().starts_with("  Tax rules for 2027 has a question for you.   2 working"), "{}", d.draw());
    }
    d.agents[2].name = "a long name of an agent ".repeat(4);
    d.now.off = crate::model::Off::Broken;
    for w in [76, 90, 222] {
        d.size = (30, w);
        d.look();
        let page = d.draw();
        let first = page.lines().next().unwrap();
        assert!(
            first.contains("…") && first.contains(" has a question for you. ") && first.ends_with("! Paseo is not responding"),
            "{page}"
        );
    }
}

#[test]
fn the_page_before_leaving_opens_and_closes() {
    let mut d = leaving();
    assert!(d.shows("IF YOU WALK AWAY") && d.screen.tasks.iter().any(|task| matches!(task, Task::Leave)));
    d.letters("a"); // no order from here
    assert!(!d.shows("IF YOU WALK AWAY") && d.sent().is_empty());
    d.letters("w");
    d.keys([Key::Esc]);
    assert!(!d.shows("IF YOU WALK AWAY") && d.shows("Agent a"));
    let mut d = phone((26, 46), "git push");
    d.tap("More");
    d.tap("Before you go");
    assert!(d.shows("Agent b needs you before you go."));
    d.keys((0..30).map(|_| Key::Down));
    assert!(d.shows("can stop it."));
    d.tap("‹");
    assert!(d.shows("Before you go") && d.screen.menu, "{}", d.draw());
    // However many need the user, the rest of the page is not far.
    let mut d = leaving();
    d.agents = (0..30).map(|i| agent(&format!("{i}"), "needs")).collect();
    d.look();
    assert!(d.shows("30 agents need you before you go.") && d.shows("+") && d.shows("IF YOU CLOSE THE LID"));
    for size in [(1, 1), (4, 20), (12, 32), (14, 80), (24, 80), (50, 250)] {
        d.size = size;
        d.look();
    }
}

/// Docker with a container of agent b that is ill, and one of nobody.
fn docker() -> Desk {
    use crate::model::Health;
    let one = |name: &str, users: &[&str], health| Container {
        name: name.into(),
        image: "postgres:17".into(),
        health,
        age: 7200.0,
        cpu: Some(1.0),
        mem: Some(0.2),
        project: "Ledger".into(),
        used_by: users.iter().map(|name| name.to_string()).collect(),
    };
    let mut d = Desk::new();
    let all = vec![one("ledger-old-1", &[], Health::Fine), one("ledger-db-1", &["Agent b"], Health::Unhealthy)];
    d.agents[1].containers = vec![Container { used_by: vec![], ..all[1].clone() }];
    d.agents[1].doing = "Running tests".into();
    let row = Other {
        id: "other Docker".into(),
        name: "Docker".into(),
        cpu: 1.0,
        mem: 2.4,
        history: vec![],
        jobs: vec![("Docker".into(), 1.0, 2.4, 9000.0)],
        containers: all,
        machine: None,
    };
    d.now.others = vec![row];
    d.look();
    d
}

#[test]
fn docker_tells_who_uses_it() {
    let mut d = docker();
    assert!(d.shows("1 container for Agent b, 1 other"));
    d.keys([Key::Enter]); // the agent
    let page = d.draw();
    assert!(page.contains("CONTAINERS") && page.contains("ledger-db-1 · postgres:17  unhealthy") && !page.contains("ledger-old"));
    d.keys([Key::Char('x')]);
    assert!(d.shows("Its containers may keep running."));
    d.keys([Key::Esc, Key::Esc, Key::Down, Key::Down, Key::Enter]);
    let page = d.draw();
    let at = |text: &str| page.find(text).unwrap_or_else(|| panic!("{text} in {page}"));
    assert!(!page.contains("PROCESSES") && at("2.4 GB   containers: 0.4 GB") < at("CONTAINERS"));
    // What the agent does tells whether it still needs them; each goes by the name with which Docker can stop it.
    assert!(at("  Agent b  Running tests") < at("    ledger-db-1 · ") && at("    ledger-db-1 · ") < at("  No known agent  yours"));
    // The project stands beside one of nobody if the name does not tell it.
    assert!(at("  No known agent") < at("    ledger-old-1 · postgres:17  ") && !page.contains("postgres:17  Ledger"));
    d.now.others[0].containers[0].name = "cache".into();
    d.look();
    assert!(d.draw().contains("cache · postgres:17  Ledger"));
    // Where there is no room for all, what is wrong matters more than the image, and the name more than anything.
    for (w, told) in [(48, "    ledger-db-1  unhealthy  "), (36, "    ledger-db-1  unhealthy\n      postgre…  ")] {
        d.size = (40, w);
        assert!(d.draw().contains(told), "{}", d.draw());
    }
    d.now.others[0].containers[1].name = "ledger-database-of-yesterday".into();
    d.look();
    assert!(d.draw().contains("    ledger-database-of-yesterday\n      unhealthy\n      postgre…  "), "{}", d.draw());
    d.size = (40, 200);
    assert!(d.draw().lines().any(|line| line.starts_with("  CONTAINERS"))); // no empty half on its left
    d.size = FULL;
    d.keys([Key::Esc]);
    // Its own program may go by another name here: then nobody can tell what it needs.
    d.now.others[0].jobs.clear();
    d.look();
    assert!(d.draw().lines().any(|line| line.contains("1 other") && line.contains('–') && !line.contains('%')));
    d.keys([Key::Enter]);
    assert!(!d.shows("RESOURCES"));
}

#[test]
fn for_whom_containers_run_in_a_line() {
    let d = docker();
    let told = |users: &[&[&str]], room| {
        let of = |users: &&[&str]| Container {
            used_by: users.iter().map(|name| name.to_string()).collect(),
            ..d.now.others[0].containers[0].clone()
        };
        let containers = users.iter().map(of).collect();
        super::details::in_docker(Row::Other(&Other { containers, ..d.now.others[0].clone() }), room)
    };
    let (a, b): (&[&str], &[&str]) = (&["Agent a"], &["Agent b"]);
    assert_eq!(told(&[], 40), "");
    assert_eq!(told(&[&[]], 40), "1 container, no known agent");
    assert_eq!(told(&[&[], &[], a, a], 60), "2 containers for Agent a, 2 others");
    assert_eq!(told(&[&[], &[], a, a], 30), "2 containers for Ag…, 2 others");
    assert_eq!(told(&[a, b, b, &[]], 60), "1 container for Agent a, 2 for Agent b, 1 other");
    assert_eq!(told(&[a, b, b, &[]], 40), "3 containers for 2 agents, 1 other");
    assert_eq!(told(&[&["Agent a", "Agent b"]], 40), "1 container for Agent a and Agent b");
}

#[test]
fn the_search_finds_what_runs_in_docker() {
    let mut d = docker();
    for size in [(40, 200), (40, 90), (40, 48)] {
        d.size = size;
        // Its row, what runs there, and who uses that.
        for search in ["/docker\n", "/postgres\n", "/ledger-db\n"] {
            d.letters(search);
            let page = d.draw();
            assert!(page.contains("Agent b") && page.contains("OTHER LOAD") && !page.contains("Agent a"), "{search} {page}");
            d.keys([Key::Esc]);
        }
        d.letters("/ledger-old\n");
        let page = d.draw();
        // A phone tells whether all is well where the list begins, but not while something is searched for.
        let calm = size.1 < PHONE && page.contains("Nobody needs");
        assert!(!page.contains("WORKING") && page.contains("OTHER LOAD") && !page.contains("Nothing matches") && !calm, "{page}");
        d.keys([Key::Enter]);
        assert!(d.draw().contains("ledger-old-1 · "));
        d.keys([Key::Esc, Key::Esc]);
        d.letters("/mongodb\n");
        assert!(d.draw().contains("Nothing matches"));
        d.keys([Key::Esc]);
    }
}

// ---- what three readings of the rules for such screens have changed

/// The first line says who needs the user, so one key leads there, whatever is open or selected.
#[test]
fn one_key_leads_to_who_asks() {
    for (at, keys) in ["", "o", "w", "/Agent c\n", "\nw", "\no", "a", "", "a", "o", "w"].into_iter().enumerate() {
        let mut d = Desk::new();
        d.agents[1].group = Group::Needs;
        d.asks(&["git push"]);
        if at >= 7 {
            d.agents[2].asks = "Which color?".into(); // a question is not answered with a yes: the button says what it is for
        }
        (d.screen.selected, d.screen.moved) = (Some("c".into()), true);
        d.look();
        if keys != "a" {
            d.letters(keys);
            assert!(d.shows("a allow or deny"), "{keys} {}", d.draw());
            d.letters("a");
        } else {
            d.letters("a");
        }
        assert_eq!(d.screen.ask.as_ref().map(|ask| ask.agent.id.as_str()), Some("b"), "{keys}");
        d.later();
        d.letters("y");
        assert_eq!(d.sent(), ["paseo permit allow full-b req-1"], "{keys}");
    }
    // In the details of another one it would be taken for a question of that one.
    let mut d = Desk::new();
    d.agents[1].group = Group::Needs;
    d.asks(&["git push"]);
    (d.screen.selected, d.screen.moved) = (Some("c".into()), true);
    d.letters("\na");
    assert!(d.screen.ask.is_none() && d.shows("It is not asking for permission"), "{}", d.draw());
    // The overview names the first one, whoever is selected behind it.
    let mut d = Desk::new();
    for at in [0, 1] {
        d.agents[at].group = Group::Needs;
        d.agents[at].requests =
            vec![Request { id: "r".into(), tool: "bash".into(), text: "ls".into(), complete: true, checking: false, input: "".into() }];
    }
    d.look();
    for (keys, expected) in [("", "b"), ("o", "a"), ("w", "a")] {
        (d.screen.selected, d.screen.moved, d.screen.ask) = (Some("b".into()), true, None);
        d.letters(keys);
        d.letters("a");
        assert_eq!(d.screen.ask.as_ref().map(|ask| ask.agent.id.as_str()), Some(expected), "{keys}");
    }
}

/// Paseo may take half a minute, and until then the list goes on saying that the agent waits.
#[test]
fn what_is_on_its_way_is_told_until_it_has_arrived() {
    for size in [FULL, (36, 44)] {
        let mut d = Desk::new();
        d.size = size;
        d.agents[1].group = Group::Needs;
        d.asks(&["git push"]);
        d.letters("a");
        d.later();
        d.letters("y");
        let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
        for _ in 0..3 {
            d.look();
            assert!(d.shows("◐ Sending…"), "{size:?} {}", d.draw());
        }
        assert!(size != FULL || d.shows("Enter details"), "{}", d.draw()); // and what can be done meanwhile
        // On a phone that stands where the button was, and not that Paseo is the place for it.
        assert!(size == FULL || d.shows("Your answer is on its way") && !d.shows("Answer in Paseo"), "{}", d.draw());
        d.letters("a");
        assert!(d.screen.ask.is_none() && d.shows("Your answer is on its way"), "{}", d.draw());
        assert_eq!(d.screen.unconfirmed().as_deref(), Some("Agent b"));
        d.screen.acted(*ask, Outcome::Done);
        assert!(!d.shows("Sending…") && d.shows("✓ Allowed: Agent b") && d.screen.unconfirmed().is_none());
    }
}

#[test]
fn after_an_answer_the_next_step_is_named() {
    let asked = |yes: bool| {
        let mut d = Desk::new();
        let request =
            Request { id: "other".into(), tool: "bash".into(), text: "ls".into(), complete: true, checking: false, input: "".into() };
        (d.agents[0].group, d.agents[0].requests) = (Group::Needs, vec![request]);
        d.agents[1].group = Group::Needs;
        d.asks(&["git push"]);
        d.letters("\na"); // in its details
        assert_eq!(d.screen.ask.as_ref().unwrap().agent.id, "b");
        d.later();
        d.letters(if yes { "y" } else { "n" });
        let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
        d.agents[1].requests.clear();
        d.agents[1].group = Group::Working;
        d.look();
        d.screen.acted(*ask, Outcome::Done);
        d
    };
    let mut d = asked(true);
    assert!(d.shows("✓ Allowed: Agent b   a next: Agent a"), "{}", d.draw());
    d.letters("a");
    assert_eq!(d.screen.ask.as_ref().unwrap().agent.id, "a");
    // A no alone does not tell it what to do instead.
    let mut d = asked(false);
    assert!(d.shows("✓ Denied: Agent b   m tell it why"), "{}", d.draw());
    d.letters("m");
    assert!(d.screen.ask.as_ref().is_some_and(|ask| ask.agent.id == "b" && ask.kind == Kind::Message));
    // That is said only as long as m means the one that was denied.
    let mut d = asked(false);
    d.keys([Key::Down]);
    assert!(d.screen.selected.as_deref() != Some("b") && d.shows("✓ Denied: Agent b") && !d.shows("tell it why"), "{}", d.draw());
    // The same one can ask for the next thing at once.
    let mut d = Desk::new();
    d.agents[1].group = Group::Needs;
    d.asks(&["git push", "git push --tags"]);
    d.letters("a");
    d.later();
    d.letters("y");
    let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
    d.screen.acted(*ask, Outcome::Done);
    assert!(d.shows("✓ Allowed: Agent b   a its next request"), "{}", d.draw());
    // And so it is, whoever stands before it in the list.
    let wants =
        |id: &str| Request { id: id.into(), tool: "bash".into(), text: "ls".into(), complete: true, checking: false, input: "".into() };
    (d.agents[0].group, d.agents[0].requests) = (Group::Needs, vec![wants("x")]);
    for (size, by_taps) in [(FULL, false), ((40, 60), true)] {
        d.size = size;
        d.asks(&["git push", "git push --tags"]);
        d.screen.answered.clear();
        if by_taps {
            d.letters("o");
            d.screen.before = None;
            d.tap("Agent b"); // its details, by way of the overview
        } else {
            d.screen.select("b".into());
            d.letters("\n");
        }
        d.letters("a");
        d.later();
        d.letters("y");
        let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!() };
        d.screen.acted(*ask, Outcome::Done);
        d.look();
        assert!(d.shows(if by_taps { "✓ Allowed: Agent b" } else { "✓ Allowed: Agent b   a its next request" }), "{}", d.draw());
        if by_taps {
            d.tap("Allow or deny")
        } else {
            d.letters("a")
        }
        assert_eq!(d.screen.ask.as_ref().map(|ask| ask.agent.id.as_str()), Some("b"), "{size:?}");
        d.keys([Key::Esc, Key::Esc, Key::Esc]);
    }
}

/// Another one may be selected than the one whose button stands in front.
#[test]
fn a_button_names_only_a_key_that_does_the_same() {
    let wants =
        |id: &str| Request { id: id.into(), tool: "bash".into(), text: "ls".into(), complete: true, checking: false, input: "".into() };
    let mut d = Desk::new();
    d.size = (36, 60);
    for at in [0, 1] {
        (d.agents[at].group, d.agents[at].requests) = (Group::Needs, vec![wants("x")]);
    }
    d.look();
    for (selected, is_named) in [("a", true), ("b", false), ("c", true)] {
        d.screen.selected = Some(selected.into());
        assert_eq!(d.shows("a  Allow or deny"), is_named, "{selected} {}", d.draw());
        let before = d.screen.ask.take().is_some();
        d.letters("a");
        assert!(!before && (d.screen.ask.take().unwrap().agent.id == "a") == is_named, "{selected}");
    }
}

/// One that has stopped with something left: the third is idle, and has done two of three steps.
fn stopped(size: (i32, i32)) -> Desk {
    let mut d = Desk::new();
    d.size = size;
    (d.agents[2].plan, d.agents[2].unfinished) = (Some((2, 3, String::new())), vec!["Test on Android".into()]);
    (d.screen.selected, d.screen.moved) = (Some("c".into()), true);
    d.look();
    d
}

#[test]
fn a_message_for_what_is_left_is_there_already() {
    let text = "Go on with what is left: Test on Android";
    for (keys, sent) in [("m\n", text), ("mhello\n", "hello"), ("m \n", ""), ("m", "")] {
        let mut d = stopped(FULL);
        d.letters("m");
        assert!(d.shows(text) && d.shows("Enter use this   → change it"), "{}", d.draw());
        d.letters(&keys[1..]);
        if sent.is_empty() {
            assert!(!d.screen.ask.as_ref().unwrap().sure, "{keys:?}");
            continue;
        }
        d.later();
        d.letters("y");
        assert_eq!(d.sent(), [format!("paseo send --no-wait --behavior queue --prompt={sent} full-c")], "{keys:?}");
    }
    // It can be changed, and is no draft as long as it is not.
    let mut d = stopped(FULL);
    d.letters("m");
    d.keys([Key::Right]);
    d.letters("!\n");
    assert!(d.shows(&format!("{text}!")) && d.shows("Send this message?"));
    // Given up again it is no text of his own, however far he was with it.
    for keys in [&[Key::Esc][..], &[Key::Enter, Key::Esc], &[Key::Right, Key::Esc], &[Key::Char('!'), Key::Esc]] {
        let mut d = stopped(FULL);
        d.letters("m");
        d.keys(keys.to_vec());
        let is_own = keys[0] == Key::Char('!');
        assert_eq!((d.screen.drafts.is_empty(), d.screen.may_leave()), (!is_own, !is_own), "{keys:?}");
        assert!(d.shows(if is_own { "Once more to quit" } else { "Canceled. Nothing was sent" }), "{keys:?} {}", d.draw());
    }
    // Three taps and no keyboard.
    let mut d = stopped((36, 44));
    d.letters("m");
    d.screen.before = None;
    assert!(d.shows("Go on with what is left: Test on"));
    d.tap("Continue");
    d.later();
    d.tap("Send");
    assert_eq!(d.sent().len(), 1);
    // One that has asked something is not told to go on as if it had not.
    let mut d = stopped(FULL);
    d.agents[2].asks = "Shall I use the new one?".into();
    d.look();
    d.letters("m");
    assert!(d.screen.ask.as_ref().unwrap().offer.is_none() && d.shows("Type your message"), "{}", d.draw());
    // Nobody is told to go on with nothing.
    let mut d = Desk::new();
    d.letters("m\n");
    assert!(!d.screen.ask.as_ref().unwrap().sure && !d.shows("Go on with"));
}

#[test]
fn q_leads_back_from_a_question_and_answers_nothing() {
    for key in ["x", "a"] {
        let mut d = Desk::new();
        d.agents[1].group = Group::Needs;
        d.asks(&["git push"]);
        d.letters(key);
        d.letters("q"); // the rest of a paste
        assert!(d.screen.ask.is_some());
        d.later();
        d.letters("q");
        assert!(d.screen.ask.is_none() && d.sent().is_empty() && d.screen.view.is_some());
    }
    let mut d = Desk::new();
    d.letters("mq");
    assert_eq!(&*d.screen.ask.as_ref().unwrap().text, "q");
}

/// Loads change at every look. Rows that trade places all the time can neither be read nor chosen.
#[test]
fn rows_keep_their_places_for_a_while() {
    let order = |d: &mut Desk| {
        let page = d.draw();
        let rows = page.lines().filter(|line| line.contains(" GB"));
        rows.filter_map(|line| line.split("Agent ").nth(1)?.chars().next()).filter(|c| "ab".contains(*c)).collect::<String>()
    };
    let loads = |d: &mut Desk, a: f64, b: f64| {
        (d.agents[0].history, d.agents[1].history) = (vec![a; 10], vec![b; 10]);
        d.look();
    };
    let mut d = Desk::new();
    d.screen.kept.sort = 1;
    d.screen.loads.clear();
    loads(&mut d, 30.0, 10.0);
    assert_eq!(order(&mut d), "ab");
    loads(&mut d, 10.0, 30.0);
    assert_eq!(order(&mut d), "ab");
    d.screen.weighed -= 40.0;
    loads(&mut d, 10.0, 30.0);
    assert_eq!(order(&mut d), "ab"); // the user has just pressed a key
    d.screen.kept.last -= 10.0;
    loads(&mut d, 10.0, 30.0);
    assert_eq!(order(&mut d), "ba");
    // Who is new stands where its load belongs, and the key that sorts does so at once.
    loads(&mut d, 50.0, 20.0);
    d.agents.push(Agent { history: vec![25.0; 10], ..agent("n", "working") });
    d.look();
    let place = |d: &mut Desk, name: &str| d.draw().find(name).unwrap();
    assert!(place(&mut d, "Agent b") < place(&mut d, "Agent n") && place(&mut d, "Agent n") < place(&mut d, "Agent a"), "{}", d.draw());
    d.letters("sss");
    assert_eq!((d.screen.kept.sort, order(&mut d).as_str()), (1, "ab"));
}

#[test]
fn a_scrolled_list_says_which_group_it_is_in() {
    let mut d = Desk::new();
    d.size = (24, 80);
    d.agents.extend((0..60).map(|i| agent(&format!("w{i:02}"), "working")));
    d.look();
    let titles = |d: &mut Desk| d.draw().lines().position(|line| line.contains("Doing")).unwrap();
    assert!(!d.shows("↑"));
    for (key, times) in [(Key::Down, 15), (Key::PageDown, 1)] {
        d.keys(vec![key; times]);
        let page = d.draw();
        let first = page.lines().nth(titles(&mut d) + 1).unwrap();
        assert!(first.contains("● WORKING 62 ─") && first.contains("↑ ") && first.ends_with(" more"), "{page}");
        // What comes next can be seen before the user is there.
        let at = page.lines().position(|line| line.contains('▌')).unwrap();
        assert!(page.lines().skip(at + 1).take(3).all(|line| line.contains("Agent w")), "{page}");
    }
    // Every row is counted once: those above, those in sight and those below.
    let page = d.draw();
    let number = |sign: &str| page.split(sign).nth(1).unwrap().split(' ').next().unwrap().parse::<usize>().unwrap();
    let seen = page.lines().skip(titles(&mut d)).filter(|line| line.contains("Agent ") && !line.contains("Doing")).count();
    assert_eq!(number("↑ ") + seen + number("↓ "), d.agents.len(), "{page}");
    // A page leaves out no row.
    let chosen = |d: &Desk| d.screen.selected.clone().unwrap();
    d.keys([Key::Home]);
    let rows: Vec<String> = d.screen.rows_here(&d.screen.view.clone().unwrap()).iter().map(|row| row.id().to_owned()).collect();
    let before = rows.iter().position(|id| *id == chosen(&d)).unwrap();
    let seen = d.draw().matches("Agent w").count() + 2;
    d.keys([Key::PageDown]);
    let after = rows.iter().position(|id| *id == chosen(&d)).unwrap();
    assert!(after > before && after - before <= seen, "{before} {after} {seen}");
}

#[test]
fn the_cat_blinks_when_the_last_light_goes_out() {
    let mut d = Desk::new();
    d.agents[1].group = Group::Needs;
    d.look();
    d.agents[0].group = Group::Needs;
    d.look();
    assert!(d.screen.blink().is_none());
    d.agents[1].group = Group::Working;
    d.look();
    assert!(d.screen.blink().is_none()); // another one is still lit
    d.agents[0].group = Group::Working;
    d.look();
    assert!(d.screen.blink().is_some() && d.shows("All dark."));
    d.screen.touched = None;
    d.look();
    assert!(d.screen.blink().is_none());
}

/// A load is worth a color only where the computer is busy: there it tells who makes it slow.
#[test]
fn a_load_is_red_only_on_a_busy_computer() {
    let mut d = Desk::new();
    d.agents[0].history = vec![30.0; 10];
    for (cpu, color) in [(44.0, Color::Ok), (88.0, Color::Bad)] {
        d.now.cpu = cpu;
        for keys in ["", "\n"] {
            d.screen.selected = Some("a".into());
            d.look();
            d.letters(keys);
            let grid = d.grid();
            let cells: Vec<_> = grid.cells.windows(3).filter(|three| three.iter().map(|c| c.sign[0]).eq("30%".chars())).collect();
            let has = |color| cells.iter().any(|three| three[0].style.color == color);
            assert!(has(color) && (has(Color::Bad) == (color == Color::Bad)), "{cpu} {}", d.draw());
            d.letters(keys);
        }
    }
}

#[test]
fn buttons_name_their_keys_for_whoever_goes_by_keys() {
    let mut d = phone((36, 60), "git push");
    assert!(!d.shows("a  Allow or deny") && !d.shows("all keys"));
    d.keys([Key::Down, Key::Up]);
    assert!(d.shows("a  Allow or deny") && d.shows("Tab next button   ? all keys"), "{}", d.draw());
    d.letters("\n");
    assert!(d.shows("x Stop") && d.shows("m Message") && d.shows("a  Allow or deny"), "{}", d.draw());
    d.letters("a");
    let place = |d: &mut Desk| d.draw().lines().find_map(|line| line.split_once("Allow").map(|(before, _)| cells(before)));
    let before = place(&mut d);
    assert!(!d.shows("y  Allow")); // it does not count yet
    d.later();
    assert!(d.shows("y  Allow") && d.shows("n  Deny") && d.shows("Esc  Later"), "{}", d.draw());
    assert_eq!(place(&mut d), before);
    d.tap("Later"); // a finger has no use for them
    assert!(!d.shows("m Message") && d.shows("Message"), "{}", d.draw());
    // In the smallest window there is no room, and what one answer has every other one has, too.
    for (w, named) in [(32, false), (44, true)] {
        let mut d = phone((12, w), "git push");
        d.letters("ja");
        d.later();
        assert!(["y  Allow", "n  Deny"].iter().all(|text| d.shows(text) == named), "{w} {}", d.draw());
    }
    // What is typed tells nothing: a phone has letters.
    let mut d = phone((36, 44), "git push");
    d.screen.typing = true;
    d.letters("Agent");
    assert!(!d.screen.by_keys);
}

#[test]
fn a_section_of_one_is_that_agent() {
    let mut d = Desk::new();
    d.size = (40, 44);
    d.agents[1].group = Group::Waiting;
    d.screen.moved = false;
    d.look();
    d.screen.before = None;
    d.tap("WAITING");
    assert!(d.screen.detail.is_some() && d.shows("Agent b") && !d.shows("WORKING"), "{}", d.draw());
    d.tap("‹ AGENTS");
    d.agents.push(agent("w", "waiting"));
    d.look();
    d.screen.before = None;
    d.tap("WAITING");
    assert!(d.screen.folder.is_some() && d.shows("Agent w"), "{}", d.draw());
}

#[test]
fn a_kept_message_can_be_thrown_away_on_a_phone() {
    let mut d = phone((36, 44), "git push");
    d.letters("mhello there");
    d.keys([Key::WordLeft]);
    d.tap("Cancel");
    assert!(d.shows("Not sent. Your text is kept"));
    d.letters("m");
    assert!(d.shows("hello there"));
    d.tap("Clear");
    assert!(d.screen.ask.as_ref().unwrap().text.is_empty() && !d.shows("Clear") && d.shows("Type your message"), "{}", d.draw());
    // Whoever touches what he has written does not throw it away.
    for h in 12..20 {
        let mut d = phone((h, 44), "git push");
        d.letters("mhello there, this is a message that goes on in the next line and there again");
        let page = d.draw();
        for (y, line) in page.lines().enumerate().filter(|(_, line)| line.contains("hello") || line.contains("goes on")) {
            d.keys([Key::Tap(cells(line) as i32 - 2, y as i32)]);
            assert!(!d.screen.ask.as_ref().unwrap().text.is_empty(), "{h}\n{page}");
        }
    }
}

/// Two may be on their way to the same agent, and the later one can arrive first.
#[test]
fn what_has_arrived_is_what_was_sent() {
    let mut d = Desk::new();
    let send = |d: &mut Desk, keys: &str| {
        d.letters(keys);
        d.later();
        d.letters("y");
        let Some(Task::Act(ask, _)) = d.screen.tasks.pop() else { panic!("{}", d.draw()) };
        *ask
    };
    let message = send(&mut d, "mhello\n");
    let stop = send(&mut d, "x");
    assert!(d.shows("◐ Stopping…"));
    d.screen.acted(stop, Outcome::Done);
    d.screen.said_until = 0.0;
    assert!(d.shows("◐ Sending…") && d.screen.unconfirmed().is_some(), "{}", d.draw());
    // What he has written meanwhile stays, too, if it comes back.
    d.letters("mand more");
    d.keys([Key::Esc]);
    d.screen.acted(message, Outcome::Failed);
    assert!(d.screen.unconfirmed().is_none() && d.shows("Message not sent"));
    d.read();
    d.letters("jkm");
    assert!(d.shows("hello and more"), "{}", d.draw());
    // In the order in which he wrote it, whatever comes back first.
    for is_open in [true, false] {
        let mut d = Desk::new();
        let (first, second) = (send(&mut d, "mfirst\n"), send(&mut d, "msecond\n"));
        if is_open {
            d.letters("mthird");
        }
        for ask in [second, first] {
            d.screen.acted(ask, Outcome::Failed);
        }
        d.keys(if is_open { vec![Key::Esc] } else { vec![] });
        d.screen.failures.clear();
        d.letters("m");
        assert!(d.shows(if is_open { "first second third" } else { "first second" }), "{}", d.draw());
    }
}

#[test]
fn a_new_user_hears_who_lives_there() {
    for (size, text) in [((36, 44), "Welcome. Each agent has a window."), (FULL, "Welcome. Each window below is an agent.")] {
        let mut d = Desk::new();
        (d.size, d.screen.welcome, d.screen.moved) = (size, true, false);
        d.look();
        let flat = d.draw().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains(text) && flat.contains("Nochka, the cat, sits there."), "{}", d.draw());
        d.keys([Key::Down]);
        assert!(!d.shows("Welcome"));
    }
}

#[test]
fn whoever_has_no_agent_yet_can_look_around() {
    for size in [(30, 110), (36, 44), (12, 32), (20, 60)] {
        let mut d = Desk::new();
        (d.size, d.screen.view) = (size, None);
        d.screen.looked(Err(Trouble::Missing));
        assert!(d.shows("ook around"), "{size:?} {}", d.draw());
        assert_eq!(d.screen.press(Key::Char('d'), size.0, size.1), Flow::Demo);
    }
    let mut d = Desk::new();
    assert_eq!(d.screen.press(Key::Char('d'), 40, 120), Flow::GoOn);
}

#[test]
fn a_mistake_in_the_settings_is_told_until_it_is_right() {
    let mut d = Desk::new();
    d.screen.note(Own::Settings, Some("line 3: what is that".into()));
    assert!(d.shows("! line 3: what is that"));
    d.screen.note(Own::Settings, Some("line 4: and that".into())); // another change, still wrong
    assert!(d.shows("! line 4") && !d.shows("line 3") && d.screen.is_idle(|_| true)); // nothing is lost if whodo begins anew
    d.screen.note(Own::Settings, None);
    assert!(!d.shows("line 4") && d.screen.seen.is_none());
    d.screen.fail(Failure::Act("It failed".into()));
    d.screen.note(Own::Settings, None);
    assert!(d.shows("! It failed"));
    // That nothing can be written down holds on, whatever the settings say.
    let mut d = Desk::new();
    d.screen.note(Own::State, Some("cannot write".into()));
    d.screen.note(Own::Settings, Some("line 3".into()));
    d.screen.note(Own::Settings, None);
    assert!(d.shows("! cannot write"));
}

/// The language was changed on a phone, and whodo begins anew: until there is something to see, its keys are those of that page.
#[test]
fn whoever_has_just_changed_the_language_can_leave() {
    for error in [None, Some(Trouble::Broken)] {
        let mut d = Desk::new();
        (d.size, d.screen.view, d.screen.error) = ((36, 44), None, error);
        d.screen.spoke(true);
        assert_eq!((d.shows("Quit"), d.screen.press(Key::Char('q'), 36, 44)), (true, Flow::Quit), "{}", d.draw());
    }
    let mut d = Desk::new();
    d.size = (20, 40);
    d.screen.spoke(true);
    assert!(d.screen.menu && d.draw().lines().any(|line| line.starts_with("▌   Language")), "{}", d.draw());
}

/// On a phone an agent can move away from under the eyes, and the next key would be for one that is not in sight.
#[test]
fn whoever_is_chosen_stays_in_sight() {
    let mut d = phone((12, 32), "git push");
    d.keys([Key::Down, Key::Up]);
    d.agents[1].group = Group::Working;
    d.agents[1].requests.clear();
    d.agents[1].question.clear();
    d.look();
    let chosen = d.screen.selected.clone().unwrap();
    let lit = |d: &mut Desk| d.draw().lines().any(|line| line.starts_with('▌'));
    assert!(chosen == "b" && lit(&mut d), "{}", d.draw());
    // Unless he has scrolled away from it.
    (d.agents[0].group, d.agents[0].question) = (Group::Needs, "git push".into());
    d.look();
    d.keys([Key::End]);
    d.keys([Key::Wheel(-30)]);
    d.look();
    assert!(!lit(&mut d) && d.screen.top == 0, "{}", d.draw());
}

#[test]
fn a_long_first_look_shows_that_it_goes_on() {
    let mut d = Desk::new();
    (d.screen.view, d.screen.began) = (None, clock::mono() - 7.5);
    assert!(d.shows("Loading your agents… 7 s") && d.screen.next_change() < 1.0);
}

#[test]
fn a_path_keeps_its_end() {
    use crate::text::clip_path;
    for (text, room, expected) in [
        ("src/screen/details.rs", 30, "src/screen/details.rs"),
        ("crates/shop/src/checkout/payment.rs", 24, "…/checkout/payment.rs"),
        ("averyveryverylongname/file.rs", 12, "…/file.rs"),
        ("a/averyveryverylongname.rs", 12, "…longname.rs"),
        ("cargo test --all/some", 12, "cargo test …"),
    ] {
        assert_eq!(clip_path(text, room), expected);
        assert!(cells(&clip_path(text, room)) <= room);
    }
}

/// The title of its group says already that it waits.
#[test]
fn what_an_agent_waits_for_is_whole() {
    let mut d = Desk::new();
    (d.agents[1].group, d.agents[1].doing) = (Group::Waiting, "Waiting for its background job".into());
    for a in &mut d.agents {
        (a.machine, a.name) = (Some("studio".into()), format!("{} with a name that is a good deal longer than most", a.name));
    }
    for (size, expected) in [((40, 200), "  Waiting for its background job "), ((40, 140), "  Background job  ")] {
        d.size = size;
        let machines = ["here", "studio"].map(|name| MachineLook::of(name, "", Some(Snapshot::default().into()))).into();
        d.screen.looked(Ok(View { now: Snapshot { agents: d.agents.clone(), ..Snapshot::default() }, machines }));
        assert!(d.shows(expected), "{}", d.draw());
    }
}

/// What loses a message has to be pressed twice, with nothing in between, and has to be in sight when it is told.
#[test]
fn a_warning_holds_for_the_same_key_right_after_it() {
    let kept = |size| {
        let mut d = Desk::new();
        d.agents[1].group = Group::Needs;
        d.asks(&["git push"]);
        d.size = size;
        d.letters("mdraft");
        d.keys([Key::Esc]);
        d
    };
    let press = |d: &mut Desk, c: char| {
        let flow = d.screen.press(Key::Char(c), d.size.0, d.size.1);
        d.draw();
        flow
    };
    let mut d = kept(FULL);
    for (key, flow) in [('q', Flow::GoOn), ('l', Flow::GoOn), ('q', Flow::GoOn), ('o', Flow::GoOn), ('q', Flow::GoOn), ('q', Flow::GoOn)] {
        assert_eq!(press(&mut d, key), flow, "{key}"); // the second last one only closes the overview
    }
    d.keys([Key::Look, Key::Resize]); // these are no keys
    assert_eq!(press(&mut d, 'q'), Flow::Quit);
    let mut d = kept(FULL);
    assert!(press(&mut d, 'l') == Flow::GoOn && press(&mut d, 'l') == Flow::Speak(Lang::Tr));
    // Something has failed meanwhile: that can wait, for the next key loses a text.
    let mut d = kept(FULL);
    d.screen.fail(Failure::Act("Message not sent".into()));
    d.screen.fail(Failure::Act("It failed".into()));
    assert!(d.shows("Message not sent") && !d.screen.may_leave() && d.shows("Once more to quit") && !d.shows("not sent"), "{}", d.draw());
    assert!(d.screen.may_leave());
    // What is typed after it is a new message, and Ctrl+C asks again.
    d.letters("qm123");
    assert!(!d.screen.may_leave() && d.shows("Once more to quit") && d.screen.may_leave());
    // Wherever the user is, he reads it before it counts.
    for size in [(24, 80), FULL, (36, 44), (12, 32)] {
        for keys in ["", "a", "x", "m", "mmore", "/", "/b", "c", "?", "o", "w", "\n", "\n?", ","] {
            let mut d = kept(size);
            d.letters(keys);
            assert!(!d.screen.may_leave(), "{size:?} {keys:?}");
            let flat = d.draw().split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(flat.contains("Your unsent message would be lost. Once more to quit"), "{size:?} {keys:?} {}", d.draw());
            assert!(d.screen.may_leave(), "{size:?} {keys:?}");
        }
    }
    // Also where there is hardly any room.
    for (size, text) in [((4, 20), "q again loses draft"), ((3, 20), "q again loses draft"), ((2, 10), "20×4")] {
        let mut d = kept(FULL);
        d.letters("mmore");
        d.size = size;
        assert!(press(&mut d, 'q') == Flow::GoOn && d.shows(text), "{size:?} {}", d.draw());
        assert!(press(&mut d, 'x') == Flow::GoOn && press(&mut d, 'q') == Flow::GoOn, "{size:?}");
        assert_eq!(press(&mut d, 'q'), Flow::Quit, "{size:?}");
    }
}

/// Page by page every row is seen, and nothing that an agent asks stands there without its name.
#[test]
fn no_page_leaves_a_row_out() {
    let mut d = Desk::new();
    let groups = [
        (1, Group::Needs, "working"),
        (3, Group::Idle, "asks"),
        (12, Group::Working, ""),
        (1, Group::Waiting, ""),
        (3, Group::Idle, "left"),
    ];
    let groups = groups.into_iter().chain([(9, Group::Idle, "")]);
    d.agents = groups
        .flat_map(|(count, group, kind)| (0..count).map(move |_| (group, kind)))
        .enumerate()
        .map(|(i, (group, kind))| Agent {
            group,
            name: format!("Row {i:02}"),
            asks: if kind == "asks" { "Shall I ask a question that is longer than any line has room for? ".repeat(2) } else { "".into() },
            plan: (kind == "left").then(|| (1, 2, String::new())),
            unfinished: if kind == "left" { vec!["something that is long enough for a second line, or nearly so".into()] } else { vec![] },
            quiet: 60,
            ..agent(&format!("r{i:02}"), "idle")
        })
        .collect();
    let all: std::collections::BTreeSet<String> = d.agents.iter().map(|a| a.name.clone()).collect();
    for size in (10..40).step_by(3).flat_map(|h| [(h, 76), (h, 150)]) {
        for (first, key) in [(Key::Home, Key::PageDown), (Key::End, Key::PageUp)] {
            d.size = size;
            d.look();
            d.keys([first]);
            let mut seen = std::collections::BTreeSet::new();
            for _ in 0..all.len() {
                let page = d.draw();
                let lines: Vec<String> = page.lines().map(|line| line.chars().skip(4).collect()).collect();
                seen.extend(lines.iter().filter(|line| line.starts_with("Row ")).map(|line| line[..6].to_owned()));
                if let Some(at) = lines.iter().position(|line| line.contains('↑') && line.contains("──")) {
                    assert!(lines[at + 1].starts_with("Row "), "{size:?} {key:?}\n{page}");
                }
                assert!(page.lines().any(|line| line.starts_with(" ▌  Row ")), "{size:?} {key:?}\n{page}");
                d.keys([key.clone()]);
            }
            assert_eq!(seen, all, "{size:?} {key:?}");
        }
    }
}

/// What is told lies over the last lines of a phone. The next key is about the selected one, so that is never below it.
#[test]
fn news_hide_nobody_who_is_selected() {
    for size in [(12, 32), (16, 40), (24, 60)] {
        let mut d = phone(size, "git push");
        let lit = |d: &mut Desk| d.draw().lines().any(|line| line.starts_with('▌'));
        for _ in 0..d.agents.len() {
            d.keys([Key::Down]);
            d.screen.say("Something that takes more than one line of a narrow window to be said whole", false);
            assert!(lit(&mut d) && d.shows("! Something"), "{size:?} {}", d.draw());
            d.keys([Key::Enter, Key::Esc]);
            assert!(lit(&mut d), "{size:?} {}", d.draw());
        }
        // Nor is the row that he has just tapped and is to tap again.
        d.letters("mdraft");
        d.keys([Key::Esc]);
        d.letters(",");
        d.keys(std::iter::repeat_n(Key::Wheel(1), 20));
        let press = |d: &mut Desk, at: Option<i32>| {
            d.screen.before = None;
            let page = d.draw();
            let is_quit = |line: &str| line.trim_start_matches('▌').trim_start().starts_with("Quit");
            let y = at.unwrap_or_else(|| page.lines().position(is_quit).unwrap_or_else(|| panic!("{page}")) as i32);
            (d.screen.press(Key::Tap(6, y), size.0, size.1), y)
        };
        let (flow, y) = press(&mut d, None);
        assert_eq!((flow, press(&mut d, None).0), (Flow::GoOn, Flow::Quit), "{size:?} {}", d.draw());
        // Or the finger stays where it was, though the warning lies there now.
        d.screen.warned = None;
        assert_eq!([Some(y); 2].map(|at| press(&mut d, at).0), [Flow::GoOn, Flow::Quit], "{size:?} {}", d.draw());
    }
}

#[test]
fn what_a_narrow_window_says_of_keys_is_no_tab() {
    let mut d = phone((24, 60), "git push");
    d.keys([Key::Down]);
    d.tap("? all keys");
    assert!(d.screen.help, "{}", d.draw());
    d.keys([Key::Esc, Key::Down]);
    let page = d.draw();
    let x = page.lines().last().unwrap().find("q quit").unwrap() as i32;
    assert_eq!(d.screen.press(Key::Tap(cells(&page.lines().last().unwrap()[..x as usize]) as i32, 23), 24, 60), Flow::Quit);
    // For a finger the whole height is the tab.
    let mut d = phone((24, 60), "git push");
    d.draw();
    d.keys([Key::Tap(50, 23)]);
    assert!(d.screen.menu);
}

#[test]
fn back_leads_out_of_a_group_and_clear_ends_the_search() {
    let searched = || {
        let mut d = phone((24, 60), "git push");
        d.tap("WORKING");
        d.letters("/agent w\n");
        d.screen.before = None;
        assert!(d.screen.folder.is_some() && d.shows("Search: agent w") && d.shows("Clear"), "{}", d.draw());
        d
    };
    let mut d = searched();
    d.tap("‹ AGENTS");
    assert!(d.screen.folder.is_none() && &*d.screen.query == "agent w", "{}", d.draw());
    let mut d = searched();
    d.tap("Clear");
    assert!(d.screen.folder.is_some() && d.screen.query.is_empty(), "{}", d.draw());
}

#[test]
fn a_name_takes_as_many_letters_as_have_room_and_loses_none() {
    for (before, pasted, expected) in
        [("1234567890123456", "ABC", "1234567890123456"), ("abcdefghijklmno", "123", "1abcdefghijklmno"), ("Lu", "na\nMia", "na MiaLu")]
    {
        let mut d = Desk::new();
        d.screen.kept.cat = Some(before.into());
        d.letters("c");
        d.keys([Key::Home, Key::Paste(pasted.into())]);
        assert_eq!(d.screen.naming.as_deref(), Some(expected));
        assert!(d.shows(&format!("{} / 16", expected.len())), "{}", d.draw());
    }
    let mut d = Desk::new();
    d.letters("c");
    assert!(d.shows("Enter save   Esc"));
    d.keys([Key::DeleteBefore]);
    assert!(d.shows("Enter save: no name"), "{}", d.draw());
    // A word can be deleted from its front.
    d.screen.kept.cat = Some("Miss Kitty".into());
    d.keys([Key::Esc]);
    d.letters("c");
    d.keys([Key::Home]);
    d.keys(std::iter::repeat_n(Key::Delete, 4));
    assert_eq!(d.screen.naming.as_deref(), Some(" Kitty"));
    d.keys([Key::End, Key::Char('!'), Key::Enter]);
    assert_eq!(d.screen.kept.cat.as_deref(), Some("Kitty!"));
}

/// A word that only the project or a tool has would leave the user wondering why he sees that row.
#[test]
fn a_row_says_why_it_was_found() {
    let mut d = Desk::new();
    (d.agents[1].project, d.agents[2].tools) = ("Shop front".into(), vec!["Browser".into()]);
    for (size, query, why, is_said) in [
        ((24, 80), "shop", "Shop front", true),
        (FULL, "shop", "Shop front", false),
        (FULL, "brow", "Browser", true),
        (FULL, "agent", "Browser", false),
    ] {
        d.size = size;
        d.look();
        d.letters(&format!("/{query}\n"));
        let row = d.draw().lines().find(|line| line.contains(if why == "Browser" { "Agent c" } else { "Agent b" })).unwrap().to_owned();
        let doing = d.draw().lines().find_map(|line| line.find("Doing")).unwrap();
        assert_eq!(row[doing..].contains(why), is_said, "{size:?} {query}\n{}", d.draw());
        d.keys([Key::Esc]);
    }
}

/// A word on what the numbers are is never worth one of the numbers.
#[test]
fn more_room_never_shows_less() {
    for lang in [Lang::En, Lang::Tr] {
        crate::lang::set(lang);
        for machines in [false, true] {
            let view = crate::demo::view(machines, &Default::default());
            for most in [1, 3] {
                let count = |w| {
                    let lines = super::header::status_lines(&view, w, most).concat();
                    assert!(lines.iter().all(|part| part.x + wide(&part.text) < w), "cut at {w}");
                    lines.iter().map(|part| part.text.matches('%').count()).sum::<usize>()
                };
                let counts: Vec<usize> = (76..200).map(count).collect();
                assert!(counts.is_sorted(), "{machines} {most} {counts:?}");
            }
        }
        let view = crate::demo::view(false, &Default::default());
        let fits = |parts: Parts| parts.iter().all(|part| part.x + wide(&part.text) <= 32);
        assert!(super::header::limit_lines(&view, 32).into_iter().skip(2).all(fits));
    }
    crate::lang::set(Lang::En);
}

#[test]
fn a_note_is_shorter_where_it_would_be_cut() {
    let mut d = Desk::new();
    d.now.shared = vec![("src/api.ts".into(), vec!["A name that takes some room".into(), "Another one of that kind".into()])];
    for (size, text) in [
        (FULL, "api.ts, changed by A name that takes some room and Another one"),
        ((24, 80), "Same file  api.ts, by 2 agents"),
        ((36, 44), "Same file: api.ts, by 2 agents"),
    ] {
        d.size = size;
        d.look();
        assert!(d.shows(text), "{size:?} {}", d.draw());
    }
}

#[test]
fn no_word_touches_the_edge_of_its_button() {
    for lang in [Lang::En, Lang::Tr] {
        for w in 32..76 {
            let mut d = phone((16, w), "git push");
            crate::lang::set(lang);
            d.tap(tx("Allow or deny"));
            d.keys([Key::Esc]); // from the question to the list
            d.screen.select("b".into());
            d.letters("\n");
            for by_keys in [false, true] {
                d.screen.by_keys = by_keys;
                let page = d.draw();
                let line = page.lines().nth(14).unwrap_or_else(|| panic!("{page}"));
                let word = [tx("Allow or deny"), tx("Review")].into_iter().find(|word| line.contains(word)).unwrap();
                let (before, behind) = line.split_once(word).unwrap();
                assert!(before.ends_with(' ') && before.contains('‹') && behind.chars().all(|c| c == ' '), "{w} {by_keys}\n{page}");
                let grid = d.grid();
                let filled = grid.row(14).iter().filter(|cell| cell.style.color == Color::Button).count() as i32;
                assert!(filled >= wide(word) + 2, "{w} {by_keys} {filled}\n{page}");
            }
        }
    }
    crate::lang::set(Lang::En);
}

#[test]
fn the_way_to_an_agent_is_a_whole_word_on_every_phone() {
    for lang in [Lang::En, Lang::Tr] {
        crate::lang::set(lang);
        for w in 32..76 {
            let mut d = Desk::new();
            d.size = (16, w);
            d.screen.looked(Ok(crate::demo::view(false, &Default::default())));
            d.letters("/tax\n\n");
            for by_keys in [false, true] {
                d.screen.by_keys = by_keys;
                let page = d.draw();
                let bar = page.lines().nth(14).unwrap().trim_end();
                assert!([tx("Open"), tx("Answer in Paseo")].iter().any(|word| bar.ends_with(word)), "{w} {by_keys}\n{page}");
            }
        }
    }
    crate::lang::set(Lang::En);
}

#[test]
fn a_mark_covers_no_name() {
    let mut d = phone((36, 44), "git push");
    d.letters("mhello");
    while !matches!(d.screen.finger, Some((Hit::Key(Key::Clear), _))) {
        d.keys([Key::Next]);
    }
    assert_eq!(d.draw().matches('▌').count(), 1, "{}", d.draw());
}

/// With taps what things mean comes before the keys that nobody has there.
#[test]
fn the_help_of_a_phone_begins_with_what_it_has() {
    let order = |d: &mut Desk| {
        d.letters("?");
        let mut text = String::new();
        for _ in 0..60 {
            text += &d.draw();
            d.keys([Key::PageDown]);
        }
        [tx("TAPS"), tx("WINDOWS"), tx("NAVIGATION")].map(|title| text.find(&format!("{title} ─")))
    };
    let mut d = phone((36, 44), "git push");
    d.screen.typing = true; // letters that are no keys
    d.keys([Key::Esc]);
    (d.screen.by_keys, d.screen.help) = (false, true);
    d.screen.typing = false;
    let mut pages = String::new();
    for _ in 0..40 {
        pages += &d.draw();
        d.keys([Key::Wheel(8)]);
    }
    let at = |title: &str| pages.find(title).unwrap_or_else(|| panic!("no {title}"));
    assert!(at("TAPS ─") < at("WINDOWS ─") && at("WINDOWS ─") < at("NAVIGATION ─"));
    let mut d = Desk::new();
    let [taps, words, keys] = order(&mut d);
    assert!(taps.is_none() && keys < words);
}
