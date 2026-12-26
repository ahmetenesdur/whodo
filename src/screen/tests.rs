//! Messages, stops and permissions reach a real agent, so nothing but the user's own answer may send one.

use serde_json::json;

use super::*;
use crate::canvas::Canvas;
use crate::model::Snapshot;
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
    size: (i32, i32),
}

impl Desk {
    /// Two agents at work and an idle one; the second is selected.
    fn new() -> Desk {
        crate::lang::set(Lang::En);
        let screen = Screen::new(State { idle: true, last: clock::now(), ..State::default() });
        let agents = vec![agent("a", "working"), agent("b", "working"), agent("c", "idle")];
        let mut desk = Desk { screen, agents, size: FULL };
        desk.look();
        desk.keys([Key::Down]);
        desk
    }

    fn look(&mut self) {
        let now = Snapshot {
            agents: self.agents.clone(),
            mem_free: Some(50),
            disk_free: 90.0,
            disk_total: 100.0,
            omp: true,
            ..Snapshot::default()
        };
        self.screen.looked(Ok(View { now, machines: vec![] }));
        self.draw();
    }

    fn draw(&mut self) -> String {
        let mut c = Canvas::new(self.size.0, self.size.1);
        self.screen.draw(&mut c);
        (0..self.size.0).map(|y| c.grid.text(y).trim_end().to_owned() + "\n").collect()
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
    }

    /// The commands that would run now.
    fn sent(&mut self) -> Vec<String> {
        let commands = std::mem::take(&mut self.screen.tasks).into_iter().filter_map(|task| match task {
            Task::Act(_, command) => Some(command.join(" ")),
            _ => None,
        });
        commands.collect()
    }

    fn asks(&mut self, texts: &[&str]) {
        let request = |(i, text): (usize, &&str)| Request {
            id: format!("req-{}", i + 1),
            tool: "bash".into(),
            text: text.to_string(),
            complete: !text.contains("elided"),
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
    d.letters("m-run the tests\n");
    d.later();
    assert!(d.sent().is_empty() && d.shows("Send this message?"));
    d.agents.remove(1); // the list moving under the question changes nothing
    d.look();
    d.letters("y");
    assert_eq!(d.sent(), ["paseo send --no-wait --behavior steer --prompt=-run the tests full-b"]);
}

#[test]
fn other_keys_send_nothing() {
    let mut d = Desk::new();
    d.letters("x");
    d.later();
    d.letters("\nxn q");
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
    assert_eq!(d.screen.ask.as_ref().unwrap().text, "one two[2J y ");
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
    d.letters("y");
    assert_eq!(d.sent().len(), 1);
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
    assert_eq!(shown[..2], ["# just a comment", "rm\\x1b[8m a\\u202eb\\u200b"]);
    assert!(shown.iter().all(|line| cells(line) <= 56));
    assert_eq!(shown[2..].concat(), "x".repeat(200) + "END" + &"漢".repeat(100) + "END");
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
        (before, command[5].clone())
    };
    assert_eq!(send("hello", false), (String::new(), "--prompt=hello".into()));
    assert_eq!(send(" world", true), ("hello".into(), "--prompt=hello world".into()));
    assert_eq!(send("next", true).0, "");
    d.letters("mhalf");
    d.keys([Key::Esc, Key::Up]);
    d.letters("m");
    assert_eq!(d.screen.ask.as_ref().unwrap().text, ""); // the draft was for another agent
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
        d.screen.agents(&view).iter().map(|a| a.id.clone()).collect::<String>()
    };
    (d.screen.kept.idle, d.screen.selected) = (false, Some("a".into()));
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
    assert!(d.screen.tasks.is_empty() && d.shows("It runs in a terminal on studio"));
}

#[test]
fn taps() {
    let mut d = Desk::new();
    d.size = (40, 48);
    let screen = d.draw();
    let line = |text: &str| screen.lines().position(|l| l.contains(text)).unwrap() as i32;
    let (row, stop) = (line("Agent a"), line("x stop"));
    let at = screen.lines().nth(stop as usize).unwrap().find("x stop").unwrap() as i32;
    d.keys([Key::Tap(20, row)]);
    assert_eq!((d.screen.selected.as_deref(), d.screen.detail.is_some()), (Some("a"), true));
    d.keys([Key::Wheel(1)]);
    d.keys([Key::Esc, Key::Wheel(1)]);
    assert_eq!(d.screen.selected.as_deref(), Some("b"));
    d.keys([Key::Tap(at, stop)]);
    assert!(d.screen.ask.is_some());
    d.keys([Key::Tap(20, row)]); // what is under the question does not react
    assert!(d.screen.ask.is_some() && d.screen.selected.as_deref() == Some("b"));
}

#[test]
fn a_notification_is_sent_once_and_names_no_command() {
    let mut d = Desk::new();
    let mut told = |alerts: bool, change: fn(&mut Agent)| {
        d.screen.kept.alerts = alerts;
        change(&mut d.agents[1]);
        d.look();
        let texts = std::mem::take(&mut d.screen.tasks).into_iter().map(|task| match task {
            Task::Notify(text) => text,
            other => panic!("{other:?}"),
        });
        texts.collect::<Vec<_>>()
    };
    let needs = |a: &mut Agent| (a.group, a.doing, a.question) = (Group::Needs, "Needs your permission".into(), "rm -r secret".into());
    let works = |a: &mut Agent| a.group = Group::Working;
    assert!(told(false, needs).is_empty()); // not asked for
    told(false, works);
    let texts = told(true, needs);
    assert!(texts.len() == 1 && texts[0].contains("Agent b") && !texts[0].contains("secret"), "{texts:?}");
    assert!(told(true, needs).is_empty() && told(true, |a| a.question = "ls".into()).is_empty() && told(true, works).is_empty());
    assert_eq!(told(true, needs).len(), 1);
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
    assert!(d.shows("Project") && d.shows("Doing") && !d.shows(&"p".repeat(20)));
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
            let screen: String = d.draw().lines().map(str::trim).collect();
            assert!(screen.contains(name) && screen.contains("y yes"), "{w} {key}: {screen}");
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
    let machine = |i: i32, off| crate::model::MachineLook { name: format!("a-long-machine-{i}"), problem: String::new(), look: look(off) };
    use crate::model::Off;
    let now = Snapshot { agents: d.agents.clone(), ..Snapshot::default() };
    d.size = (12, 32);
    d.screen.looked(Ok(View { now: now.clone(), machines: vec![machine(1, Off::No), machine(2, Off::Broken)] }));
    assert!(d.shows("no response"));
    let silent = crate::model::MachineLook { problem: "Paseo is not responding.".into(), look: None, ..machine(1, Off::No) };
    d.screen.looked(Ok(View { now: now.clone(), machines: vec![silent] }));
    assert!(d.shows("no response"));
    let machines = (1..=5).map(|i| machine(i, if i < 4 { Off::Broken } else { Off::No })).collect();
    d.screen.looked(Ok(View { now, machines }));
    assert!(d.shows("not shown: 3, problems: 1"));
}
