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
fn a_paseo_that_was_closed_between_two_looks_is_noticed() {
    let mut one = machine();
    let mut hear = |off: &str| {
        let mut said: Value = serde_json::from_slice(&look(json!([]))).unwrap();
        said["look"]["off"] = off.into();
        one.link.hear(said.to_string().as_bytes()).unwrap();
        (off.is_empty()).then(|| one.look().look.unwrap().off)
    };
    // Of two answers only the last one is seen, and that it was closed stood in the first.
    assert_eq!([hear(""), hear("closed"), hear(""), hear("")], [Some(Off::No), None, Some(Off::Closed), Some(Off::No)]);
}

#[test]
fn a_far_end_gets_back_what_it_knew() {
    let mut said: Value = serde_json::from_slice(&look(json!([agent()]))).unwrap();
    said["going"] = json!({"one": {"pid": 5}});
    let one = machine();
    let (pipe, sent) = mpsc::sync_channel(9);
    let hello = || {
        one.link.state().pipe = Some(pipe.clone());
        one.link.hear(br#"{"far":"ready"}"#).unwrap();
        String::from_utf8(sent.try_iter().last().unwrap().bytes).unwrap()
    };
    assert_eq!(hello().lines().count(), 1); // the rules alone
    one.link.hear(said.to_string().as_bytes()).unwrap();
    one.link.hear(&look(json!([]))).unwrap(); // nothing new about that
    assert_eq!(hello().lines().nth(1), Some(r#"{"going":{"one":{"pid":5}}}"#));
    said["going"] = json!({"one": "x".repeat(2_000_000)});
    one.link.hear(said.to_string().as_bytes()).unwrap();
    assert!(hello().len() < 100_000);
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
        (a["id"], a["note"]) = (json!(id.to_string()), json!("a".repeat(MOST as usize / 5)));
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
        [a.ended.as_deref(), a.steps[0].0.as_deref()].map(|at| clock::moment(at.unwrap()) - now)
    };
    let near = |found: [i64; 2]| (found[0] + 60).abs() <= 1 && (found[1] + 90).abs() <= 1;
    let first = hear(7200);
    assert!(near(first), "{first:?}");
    assert_eq!(hear(7195), first); // the way took longer this time
    assert_eq!(hear(3), [7140, 7110]); // its clock is right now: times are what they say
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
