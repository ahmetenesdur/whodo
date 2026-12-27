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
fn problems_from_over_there() {
    for (sent, expected) in
        [("closed", "Paseo is not running"), ("missing", "no Claude Code, Codex, omp or Paseo found"), ("x", "Paseo is not responding.")]
    {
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
