//! What a server may say at most. Whoever has taken one over can send anything, and that must cost the user neither the view of
//! his other computers nor the memory of this one. An honest helper stays far below all of this.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::{Map, Value};

use crate::clock;
use crate::model::Snapshot;
use crate::text::width_of;
use crate::words::plainly;

/// Letters of a text, of a name, and of what an agent asks to run: that is shown in full before it is allowed.
const TEXT: usize = 4000;
const NAME: usize = 200;
const ORDER: usize = 200_000;
/// Marks on one letter. No language needs more, and heaps of them make a text that is hardly seen megabytes long.
const MARKS: usize = 4;
/// Entries of a list.
const LIST: usize = 500;
/// What is a name, wherever it stands.
const NAMES: [&str; 14] =
    ["app", "ends_with", "full", "id", "image", "limited_by", "model", "name", "plan", "project", "server", "thinking", "tier", "tool"];

/// Take out of a text what no honest one has; whether there was any of it.
fn cut(text: &mut String, most: usize) -> bool {
    if text.is_ascii() {
        let is_long = text.len() > most;
        text.truncate(most);
        return is_long;
    }
    let (mut letters, mut marks) = (0, 0);
    let keeps = |c: &char| {
        marks = if width_of(*c) == 0 { marks + 1 } else { 0 };
        letters += 1;
        letters <= most && marks <= MARKS
    };
    let kept: String = text.chars().filter(keeps).collect();
    let is_cut = kept.len() < text.len();
    if is_cut {
        *text = kept;
    }
    is_cut
}

fn tame(value: &mut Value, most: usize) {
    match value {
        Value::String(text) => _ = cut(text, most),
        Value::Array(all) => {
            all.truncate(LIST);
            all.iter_mut().for_each(|one| tame(one, most));
        }
        Value::Object(all) => all.iter_mut().for_each(|(key, value)| tame(value, if NAMES.contains(&key.as_str()) { NAME } else { most })),
        _ => {}
    }
}

/// All that is told about a computer besides its agents.
pub fn look(look: &mut Map<String, Value>) {
    look.values_mut().for_each(|value| tame(value, TEXT));
}

/// What is told about an agent: only what an agent has, for it is kept until the connection ends. Its numbers are of plain letters,
/// and another program gets them from here.
pub fn agent(agent: &mut Map<String, Value>) {
    static FIELDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
        let one = crate::demo::view(false, &Default::default()).now.agents.swap_remove(0);
        serde_json::to_value(one).ok().and_then(|one| one.as_object().map(|one| one.keys().cloned().collect())).unwrap_or_default()
    });
    agent.retain(|key, _| FIELDS.contains(key));
    for (key, value) in agent.iter_mut() {
        if let ("id" | "full" | "server", Value::String(text)) = (key.as_str(), &mut *value) {
            text.retain(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\\'));
        }
        if key != "requests" {
            tame(value, if NAMES.contains(&key.as_str()) { NAME } else { TEXT });
            continue;
        }
        let Some(requests) = value.as_array_mut() else { continue };
        requests.truncate(LIST);
        for request in requests {
            let is_cut = ["text", "input"].map(|key| match request.get_mut(key) {
                Some(Value::String(text)) => cut(text, ORDER),
                _ => false,
            });
            if is_cut.contains(&true) {
                request["complete"] = false.into(); // nobody allows what is not shown in full
            }
            tame(request, ORDER);
        }
    }
}

/// Numbers that no computer has would push everything else off the screen, and who ended at a time that is still to come would
/// always be the latest. `there`: what its clock says.
pub fn sober(s: &mut Snapshot, there: i64) {
    let within = |value: &mut f64, most: f64| *value = value.clamp(0.0, most);
    let known = |value: &mut Option<f64>| value.iter_mut().for_each(|value| *value = value.clamp(0.0, 1e7));
    let calm = |value: &mut i64| *value = (*value).clamp(0, 100_000_000_000);
    within(&mut s.cpu, 100.0);
    [&mut s.disk_free, &mut s.disk_total].into_iter().for_each(|disk| within(disk, 1e7));
    s.mem_free = s.mem_free.map(|free| free.clamp(0, 100));
    s.hourly.iter_mut().for_each(|usd| within(usd, 1e7));
    known(&mut s.today);
    s.mute.iter_mut().for_each(|name| *name = plainly(name));
    let containers = s.agents.iter_mut().flat_map(|a| &mut a.containers).chain(s.others.iter_mut().flat_map(|o| &mut o.containers));
    for c in containers {
        within(&mut c.age, 1e10);
        [&mut c.cpu, &mut c.mem].into_iter().for_each(known);
    }
    let jobs = s.agents.iter_mut().flat_map(|a| &mut a.jobs).chain(s.others.iter_mut().flat_map(|o| &mut o.jobs));
    for (_, cpu, mem, age) in jobs {
        within(cpu, 100.0);
        within(mem, 1e7);
        within(age, 1e10);
    }
    for o in &mut s.others {
        within(&mut o.cpu, 100.0);
        within(&mut o.mem, 1e7);
        o.name = plainly(&o.name);
    }
    for a in &mut s.agents {
        within(&mut a.cpu, 100.0);
        within(&mut a.mem, 1e7);
        [&mut a.usd, &mut a.today, &mut a.subs_usd].into_iter().for_each(known);
        [&mut a.quiet, &mut a.went_on, &mut a.context].into_iter().for_each(calm);
        a.plan.iter_mut().flat_map(|(done, all, _)| [done, all]).for_each(calm);
        a.ended.take_if(|at| clock::moment(at) > there + 60);
    }
    s.limits.iter_mut().for_each(|p| p.name = plainly(&p.name));
    for window in s.limits.iter_mut().flat_map(|p| &mut p.accounts).flat_map(|a| &mut a.windows) {
        window.tier = plainly(&window.tier);
        within(&mut window.used, 1000.0);
        within(&mut window.resets, 1e11);
        calm(&mut window.key);
    }
}
