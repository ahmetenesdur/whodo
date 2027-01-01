use serde_json::json;

use super::*;

fn agent() -> Value {
    let mut a = json!({"id": "a", "alone": false, "pid": null, "group": "working", "stuck": false, "new": false, "requests": [], "ended": null, "failing": false,
        "plan": null, "priced": true, "jobs": [], "found": true, "cpu": 1.0, "mem": 0, "tools": [], "services": [], "steps": [[null, "bash", "ls"]], "quiet": 0,
        "context": 0, "usd": null, "today": null, "subs_usd": null, "subagents": [], "subs_total": 0, "shared": [], "thinking": null});
    for key in ["full", "server", "name", "project", "doing", "question", "note", "task", "asked", "model"] {
        a[key] = json!("A");
    }
    a
}

fn look(agents: Value) -> Vec<u8> {
    let look = json!({"time": "", "cpu": 1, "omp": true, "off": "", "shared": [], "today": null, "hourly": [], "mem_free": 50, "disk_free": 1, "disk_total": 2,
        "others": [], "agents": agents});
    json!({"look": look}).to_string().into_bytes()
}

fn machine() -> Machine {
    crate::lang::set(crate::lang::Lang::En);
    Machine::new(&MachineRule { name: "one".into(), ssh: "one".into() })
}

#[test]
fn unchanged_facts_are_sent_once_and_kept() {
    let mut one = machine();
    one.link.hear(&look(json!([agent()]))).unwrap();
    one.link.hear(&look(json!([{"id": "a", "cpu": 2}]))).unwrap();
    let seen = |one: &mut Machine| one.look().look.unwrap().agents.iter().map(|a| (a.name.clone(), a.history.clone())).collect::<Vec<_>>();
    assert_eq!(seen(&mut one), [("A".to_owned(), vec![2.0])]);
    assert_eq!(seen(&mut one)[0].1, [2.0, 2.0]);
    one.link.hear(&look(json!([]))).unwrap();
    assert_eq!(seen(&mut one), []);
}

#[test]
fn who_is_gone_on_another_computer_is_told_with_its_name() {
    let mut one = machine();
    let mut said: Value = serde_json::from_slice(&look(json!([agent()]))).unwrap();
    let gone = |i: usize| json!({"id": i.to_string(), "name": "Fix the cart", "untitled": false, "at": ""});
    said["look"]["cut"] = (0..5000).map(gone).collect();
    one.link.hear(said.to_string().as_bytes()).unwrap();
    let now = merged(vec![one.look()]).now;
    assert!(now.omp && now.cut.len() == 100);
    assert_eq!((now.cut[0].id.as_str(), now.cut[0].machine.as_deref()), ("one/0", Some("one")));
}

#[test]
fn a_far_end_gets_back_what_it_knew() {
    let mut said: Value = serde_json::from_slice(&look(json!([agent()]))).unwrap();
    said["going"] = json!({"one": {"pid": 5}});
    let one = machine();
    let (pipe, sent) = mpsc::sync_channel(9);
    let hello = || {
        (one.link.state().pipe, one.link.state().greeting) = (Some(pipe.clone()), Greeting::None);
        one.link.hear(br#"{"far":"ready"}"#).unwrap();
        let first = sent.try_iter().last().unwrap().bytes;
        assert_eq!(first.iter().position(|b| *b == b'\n'), Some(first.len() - 1)); // all in one line
        serde_json::from_slice::<Value>(&first).unwrap()
    };
    assert!(hello()["load"].is_array() && hello()["going"].is_null());
    one.link.hear(said.to_string().as_bytes()).unwrap();
    one.link.hear(&look(json!([]))).unwrap(); // nothing new about that
    assert_eq!(hello()["going"], said["going"]);
    // More than any computer has, and what it had told before is no longer so.
    said["going"] = json!({"one": "x".repeat(2_000_000)});
    one.link.hear(said.to_string().as_bytes()).unwrap();
    assert!(hello()["going"].is_null());
}

#[test]
fn an_outage_is_no_load() {
    let mut one = machine();
    let seen = |one: &mut Machine| one.look().look.unwrap().agents[0].history.clone();
    one.link.hear(&look(json!([agent()]))).unwrap();
    assert_eq!((seen(&mut one), seen(&mut one)), (vec![1.0], vec![1.0, 1.0]));
    // What was known last is still shown, but nobody knows what it does now.
    one.link.state().problem = "gone".into();
    assert_eq!((seen(&mut one), seen(&mut one)), (vec![1.0, 1.0], vec![1.0, 1.0]));
    one.link.state().problem.clear();
    one.well -= 30.0;
    assert_eq!(seen(&mut one), [1.0]);
}

#[test]
fn another_format_is_told_and_does_no_harm() {
    let changes = [
        ("cpu", json!("2")),
        ("group", json!("new")),
        ("steps", json!([[1, 2]])),
        ("name", json!(null)),
        ("usd", json!("1")),
        ("ended", json!("yesterday")),
    ];
    for (key, wrong) in changes {
        let mut a = agent();
        a[key] = wrong;
        assert!(machine().link.hear(&look(json!([a]))).is_err(), "{key}");
    }
    let mut a = agent();
    a.as_object_mut().unwrap().remove("failing");
    assert!(machine().link.hear(&look(json!([a]))).is_err());
    assert!(machine().link.hear(&look(json!(5))).is_err());
    for greeting in [&b"Welcome to Ubuntu\n"[..], b"[1]", b"{}", b"", b"\xff\xfe"] {
        assert!(machine().link.hear(greeting).unwrap().is_none());
    }
}

#[test]
fn what_is_kept_of_a_machine_has_an_end() {
    let one = machine();
    let long = |id: usize| {
        let mut a = agent();
        let request = json!({"id": "", "tool": "", "text": "a".repeat(MOST as usize / 20), "complete": true});
        (a["id"], a["requests"]) = (json!(id.to_string()), json!(vec![request; 4]));
        a
    };
    // Each line is short enough, but it tells of one more every time.
    let mut hear = |count: usize| {
        let known = (0..count - 1).map(|id| json!({"id": id.to_string()}));
        one.link.hear(&look(known.chain([long(count - 1)]).collect())).is_ok()
    };
    assert_eq!([1, 2, 3, 4, 5].map(&mut hear), [true, true, true, true, false]);
}

#[test]
fn a_clock_that_is_wrong_over_there_is_no_news() {
    let now = clock::now() as i64;
    let mut one = machine();
    // Its agent finished 60 seconds ago, by a clock that is so far ahead when the look arrives.
    let mut hear = |ahead: i64| {
        let mut a = agent();
        (a["group"], a["ended"], a["steps"]) =
            (json!("idle"), json!(clock::stamp_of(now + 7200 - 60)), json!([[clock::stamp_of(now + 7200 - 90), "bash", "ls"]]));
        let mut look: Value = serde_json::from_slice(&look(json!([a]))).unwrap();
        look["now"] = json!(now + ahead);
        one.link.hear(look.to_string().as_bytes()).unwrap();
        let view = merged(vec![one.look()]);
        let a = &view.now.agents[0];
        [a.ended.as_deref(), a.steps[0].0.as_deref()].map(|at| at.map(|at| clock::moment(at) - now))
    };
    let first = hear(7200);
    assert!(matches!(first, [Some(-61..=-59), Some(-91..=-89)]), "{first:?}");
    assert_eq!(hear(7195), first); // the way took longer this time
    // Its clock is right now: times are what they say, and nobody has ended tomorrow.
    assert_eq!(hear(3), [None, Some(7110)]);
}

#[test]
fn problems_from_over_there() {
    for (sent, expected) in [
        ("closed", "Paseo is not running"),
        ("missing", "no Claude Code, Codex, OpenCode, omp or Paseo found"),
        ("x", "Paseo is not responding."),
    ] {
        let mut one = machine();
        one.link.hear(&look(json!([]))).unwrap();
        one.link.hear(json!({"problem": sent}).to_string().as_bytes()).unwrap();
        let seen = one.look();
        assert_eq!((seen.problem.as_str(), seen.look.is_none()), (expected, true));
    }
    assert!(machine().link.hear(br#"{"far":"SunOS sun4v"}"#).unwrap().unwrap().contains("SunOS sun4v"));
}

#[test]
fn a_silent_connection_is_noticed() {
    let mut one = machine();
    one.link.hear(&look(json!([]))).unwrap();
    for (ago, shown, problem) in [(40.0, true, false), (50.0, true, true), (100.0, false, true)] {
        one.link.state().at = Some(clock::mono() - ago);
        let seen = one.look();
        assert_eq!((seen.look.is_some(), !seen.problem.is_empty()), (shown, problem), "{ago}");
    }
}

#[test]
fn machines_come_together() {
    let mut looks = vec![];
    for name in ["one", "two"] {
        let mut one = Machine { name: name.into(), ..machine() };
        one.link.hear(&look(json!([agent()]))).unwrap();
        looks.push(one.look());
    }
    looks[1].problem = "gone".into();
    looks.push(MachineLook { name: "three".into(), problem: "gone".into(), look: None });
    let view = merged(looks);
    let seen: Vec<(&str, &str, bool)> = view.now.agents.iter().map(|a| (a.id.as_str(), a.machine.as_deref().unwrap(), a.lost)).collect();
    assert_eq!(seen, [("one/a", "one", false), ("two/a", "two", true)]);
    assert_eq!((view.machines.len(), view.now.today), (3, None));
}

/// Lines as somebody would send them who has taken a server over. An honest helper stays far below all of this.
mod hostile {
    use super::*;

    fn seen(one: &mut Machine) -> Snapshot {
        (*one.look().look.expect("it is still seen")).clone()
    }

    #[test]
    fn names_of_fields_take_memory_too() {
        let one = machine();
        one.link.hear(&look(json!([agent()]))).unwrap();
        for i in 0..40 {
            let mut more = json!({"id": "a"});
            more[format!("{i}{}", "x".repeat(900_000))] = json!(0);
            let _ = one.link.hear(&look(json!([more])));
        }
        let kept: usize = one.link.state().rows.values().flat_map(|row| row.keys()).map(String::len).sum();
        assert!(kept < 10_000, "{kept}");
    }

    #[test]
    fn a_text_of_marks_does_not_hold_up_the_screen() {
        let mut one = machine();
        let mut a = agent();
        (a["group"], a["asks"]) = (json!("idle"), json!(format!("a{}", "\u{301}".repeat(6000)).repeat(100)));
        one.link.hear(&look(json!([a]))).unwrap();
        let asks = &seen(&mut one).agents[0].asks;
        assert!(asks.len() < 20_000, "{}", asks.len());
        // Nor does one on this computer.
        let began = clock::mono();
        let lines = crate::text::wrap(&format!("a{}", "\u{301}".repeat(1000)).repeat(500), 80, Some(2));
        assert!(lines.len() == 2 && clock::mono() - began < 1.0, "{}", clock::mono() - began);
    }

    #[test]
    fn the_helper_is_sent_once() {
        let one = machine();
        let (pipe, sent) = mpsc::sync_channel(64);
        one.link.state().pipe = Some(pipe);
        let asks: Vec<bool> = (0..5).map(|_| matches!(one.link.hear(br#"{"far":"ready"}"#), Ok(None))).collect();
        assert_eq!((asks, sent.try_iter().count()), (vec![true, false, false, false, false], 1));
    }

    #[test]
    fn nothing_is_longer_than_it_ever_is() {
        let mut one = machine();
        let mut said: Value = serde_json::from_slice(&look(json!([agent()]))).unwrap();
        let many = |value: Value| Value::Array(vec![value; 20_000]);
        let job = json!({"name": "x", "cpu": 1, "mem": 1, "age": 1});
        let other = |i: usize| json!({"id": format!("o{i}"), "name": "x", "cpu": 9, "mem": 1, "jobs": []});
        let look_of = &mut said["look"];
        look_of["mute"] = many(json!("x".repeat(20)));
        look_of["shared"] = many(json!(["a", ["b"]]));
        look_of["others"] = (0..20_000).map(other).collect();
        (look_of["cpu"], look_of["disk_free"], look_of["mem_free"]) = (json!(1e300), json!(1e300), json!(i64::MAX));
        let a = &mut look_of["agents"][0];
        (a["jobs"], a["tools"], a["name"], a["steps"]) =
            (many(job), many(json!("x")), json!("n".repeat(9_000)), many(json!([null, "bash", "ls"])));
        (a["cpu"], a["mem"], a["usd"]) = (json!(1e300), json!(1e300), json!(1e300));
        if let Err(Unknown) = one.link.hear(said.to_string().as_bytes()) {
            return; // that is fine, too
        }
        let s = seen(&mut one);
        let a = &s.agents[0];
        assert!([s.mute.len(), s.shared.len(), s.others.len(), a.jobs.len(), a.tools.len(), a.steps.len()].iter().all(|n| *n <= 500));
        assert!(a.name.chars().count() <= 200 && s.cpu <= 100.0 && a.cpu <= 100.0 && s.disk_free < 1e8 && a.mem < 1e8);
    }

    #[test]
    fn a_request_that_is_cut_cannot_be_allowed() {
        for text in ["x".repeat(900_000), format!("ls{}", "\u{301}".repeat(9))] {
            let mut one = machine();
            let mut a = agent();
            a["requests"] = json!([{"id": "r", "tool": "bash", "text": text, "complete": true}]);
            one.link.hear(&look(json!([a]))).unwrap();
            assert!(!seen(&mut one).agents[0].requests[0].complete);
        }
    }

    #[test]
    fn nobody_ended_tomorrow() {
        let mut one = machine();
        let mut a = agent();
        (a["group"], a["ended"]) = (json!("idle"), json!("9999-12-31T23:59:59Z"));
        let mut said: Value = serde_json::from_slice(&look(json!([a]))).unwrap();
        said["now"] = json!(clock::now() as i64);
        one.link.hear(said.to_string().as_bytes()).unwrap();
        assert_eq!(seen(&mut one).agents[0].ended, None);
    }
}
