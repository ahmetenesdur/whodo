//! The far end: whodo on another machine, started over SSH. It writes a line of JSON for every look at that computer and
//! carries out orders. `machine` is the other side.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::act::Outcome;
use crate::collector::Collector;
use crate::config::{self, Rules};
use crate::model::Trouble;
use crate::screen::EVERY;
use crate::{act, clock, json as records, run, sys};

/// Seconds without a word from the other side after which this ends.
const SILENCE: f64 = 90.0;

/// SSH starts without the user's own PATH; ask an interactive shell for it.
pub fn find_programs() {
    if ["paseo", "omp", "claude"].iter().all(|program| run::which(program).is_some()) {
        return;
    }
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    let mut command = Command::new(shell);
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let said = run::run_for(15, command.args(["-lic", r#"printf "\n%s=%s\n" WHODO_PATH "$PATH""#]));
    let said = said.map(|done| String::from_utf8_lossy(&done.out).into_owned()).unwrap_or_default();
    if let Some(path) = said.lines().rev().find_map(|line| line.strip_prefix("WHODO_PATH=")) {
        // SAFETY: called before the first thread is started.
        unsafe { std::env::set_var("PATH", path) };
    }
}

pub fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    if out.write_all((records::printed(message, false) + "\n").as_bytes()).and_then(|()| out.flush()).is_err() {
        std::process::exit(0); // nobody listens any more
    }
}

/// Run until the connection ends.
pub fn serve() -> ! {
    let mut first = String::new();
    let _ = std::io::stdin().lock().read_line(&mut first);
    config::set(serde_json::from_str::<Rules>(&first).unwrap_or_default());
    find_programs();
    let mut collector = Collector::default();
    collector.frugal = config::rules().frugal;
    let heard = Arc::new(Mutex::new(clock::mono()));
    // Who was at work here before the connection was lost.
    let known = Arc::new(Mutex::new(Value::Null));
    let (wake, woken) = mpsc::channel();
    let (heard_there, known_there, look_again) = (heard.clone(), known.clone(), collector.look_again.clone());
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            *heard_there.lock().unwrap() = clock::mono();
            let Some(mut order) = records::parse(line.as_bytes()).filter(Value::is_object) else { continue };
            if order["going"].is_object() {
                *known_there.lock().unwrap() = order["going"].take();
            }
            if !order["id"].is_u64() {
                continue;
            }
            let (wake, look_again) = (wake.clone(), look_again.clone());
            std::thread::spawn(move || {
                let command: Vec<String> = records::list(&order["command"]).map(records::text).collect();
                // Whoever is on the other side: only what whodo does to agents.
                let known = command.first().is_some_and(|program| ["paseo", "opencode"].contains(&program.as_str()));
                let well = match if known { act::act(&command) } else { Outcome::Failed } {
                    Outcome::Done => Some(true),
                    Outcome::Failed => Some(false),
                    Outcome::Unknown => None,
                };
                send(&json!({"done": order["id"], "well": well}));
                look_again.store(true, Ordering::Release);
                let _ = wake.send(());
            });
        }
        std::process::exit(0);
    });
    // What the first look tells counts as known to the user.
    let _ = collector.snapshot();
    collector.wait_for_programs();
    let (mut sent, mut limits, mut going) = (HashMap::new(), Value::Null, Value::Null);
    while clock::mono() - *heard.lock().unwrap() < SILENCE {
        while woken.try_recv().is_ok() {}
        let before = sys::children_time();
        let was_there = known.lock().unwrap().take();
        if !was_there.is_null() {
            collector.remember(&was_there);
        }
        match collector.snapshot().map(|s| serde_json::to_value(s).unwrap_or_default()) {
            Ok(mut look) => {
                shorten(&mut look, &mut sent, &mut limits);
                let mut message = json!({"look": look, "now": clock::now() as i64});
                let at_work = collector.at_work();
                if at_work != going {
                    message["going"] = at_work.clone();
                    going = at_work;
                }
                send(&message);
                if collector.costed < 2 && !collector.frugal {
                    collector.costed += 1;
                    continue;
                }
            }
            Err(why) => send(&json!({"problem": word(why)})),
        }
        let _ = woken.recv_timeout(Duration::from_secs_f64(pause(sys::children_time() - before)));
    }
    std::process::exit(0)
}

/// Seconds to wait after a look that took so much time: looking may take a twentieth of a small server, not more.
pub fn pause(used: f64) -> f64 {
    let least = if config::rules().frugal { 5.0 } else { EVERY };
    (20.0 * used / sys::cores()).clamp(least, 15.0)
}

fn word(why: Trouble) -> &'static str {
    match why {
        Trouble::Closed => "closed",
        Trouble::Missing => "missing",
        Trouble::Broken => "broken",
    }
}

/// Leave out what the other side knows: agents carry only what changed since the last look, and it keeps the graphs.
fn shorten(look: &mut Value, sent: &mut HashMap<String, Map<String, Value>>, limits: &mut Value) {
    let Some(look) = look.as_object_mut() else { return };
    look.remove("history");
    if look.get("limits") == Some(limits) {
        look.remove("limits");
    } else {
        *limits = look.get("limits").cloned().unwrap_or_default();
    }
    for other in look.get_mut("others").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        other.remove("history");
    }
    let mut now = HashMap::new();
    for agent in look.get_mut("agents").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        agent.remove("history");
        let id = agent.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let whole = agent.clone();
        if let Some(before) = sent.get(&id) {
            agent.retain(|key, v| key == "id" || before.get(key) != Some(v));
        }
        now.insert(id, whole);
    }
    *sent = now;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_are_sent() {
        let (mut sent, mut limits) = (HashMap::new(), Value::Null);
        let look = |cpu: f64| json!({"history": [1], "limits": [], "others": [{"id": "o", "history": [1]}], "agents": [{"id": "a", "name": "A", "cpu": cpu, "history": [1]}]});
        let mut first = look(1.0);
        shorten(&mut first, &mut sent, &mut limits);
        assert_eq!(first, json!({"limits": [], "others": [{"id": "o"}], "agents": [{"id": "a", "name": "A", "cpu": 1.0}]}));
        let mut second = look(2.0);
        shorten(&mut second, &mut sent, &mut limits);
        assert_eq!(second, json!({"others": [{"id": "o"}], "agents": [{"id": "a", "cpu": 2.0}]}));
    }
}
