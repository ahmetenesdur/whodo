//! `whodo --watch`: who needs the user, for programs that show it elsewhere, such as the plugin for Tern. It writes a line of
//! JSON at the start and whenever something in it changes, and while someone waits after every look, so that a reader knows
//! how things are. It takes no orders. Commands, questions and replies are left out:
//! nobody knows where a reader shows them.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::app::{look, machines};
use crate::collector::Collector;
use crate::far::{find_programs, pause, send};
use crate::lang::tx;
use crate::model::{Agent, Group, Off, View};
use crate::screen::Screen;
use crate::text::clip;
use crate::{clock, config, sys, words};

#[derive(Debug, Default, PartialEq, Serialize)]
struct Line {
    /// Of this format; new fields may come without a new number.
    v: u8,
    /// Whoever needs the user, as whodo sorts them.
    needs: Vec<Need>,
    /// Whoever may need the user; from outside nobody can be sure.
    maybe: Vec<Need>,
    /// How many are at work, by place.
    working: BTreeMap<String, usize>,
    /// What should be watched, but cannot be seen now: its agents may be missing here.
    unseen: Vec<String>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Need {
    /// The same for the same agent, and nothing to read out of.
    id: String,
    /// Its title; without one its project, since the words of the user are not for this.
    name: String,
    project: String,
    /// `claude`, `codex`, `omp` or what Paseo calls it.
    tool: String,
    place: String,
    /// Empty for this computer.
    machine: String,
    /// `permission`, `question` or nothing.
    kind: &'static str,
    /// Unix seconds.
    since: i64,
    /// Whether its log tells since when; otherwise that is when it was first seen so.
    dated: bool,
}

/// Where an agent is answered.
fn place(a: &Agent, variable: &impl Fn(i32, &str) -> Option<String>) -> String {
    if !a.alone {
        return "Paseo".into();
    }
    let pids = a.pid.as_ref().map_or(&a.near[..], std::slice::from_ref);
    let mut places = pids.iter().filter(|_| machine(a).is_empty()).map(|pid| terminal(&|name| variable(*pid, name)));
    // Whichever it is of several, where all of them are is where it is.
    places.next().filter(|first| places.all(|other| other == *first)).unwrap_or_else(|| "a terminal".into())
}

/// The terminal that a process was started in, by its variables.
fn terminal(of: &dyn Fn(&str) -> Option<String>) -> String {
    // A terminal passes on what it was started with, so the name comes before the other signs.
    match of("TERM_PROGRAM").as_deref() {
        Some("tern") => "Tern".into(),
        Some("tmux") => "tmux".into(),
        // Paseo's own terminals give themselves that name.
        Some("kitty") if of("PASEO_TERMINAL_ID").is_some() => "a Paseo terminal".into(),
        _ if of("REX_BLOCK").is_some() => "Rex".into(),
        Some("Apple_Terminal") => "Terminal".into(),
        Some("iTerm.app") => "iTerm2".into(),
        Some("vscode") => "VS Code".into(),
        Some("ghostty") => "Ghostty".into(),
        Some(name) => clip(name, 20).into(),
        None => "a terminal".into(),
    }
}

fn machine(a: &Agent) -> &str {
    a.machine.as_deref().filter(|name| *name != tx("here")).unwrap_or_default()
}

/// What an agent asks for, and since when.
#[derive(Default)]
struct Wait {
    sure: bool,
    question: String,
    since: i64,
}

/// `waits`: what each agent asked for in the last line.
fn line(view: &View, now: i64, waits: &mut HashMap<String, Wait>, variable: impl Fn(i32, &str) -> Option<String>) -> Line {
    let mut line = Line { v: 1, ..Line::default() };
    let agents = || view.now.agents.iter().filter(|a| !a.lost);
    let asks = |a: &Agent| a.group == Group::Needs || Screen::may_need(a);
    waits.retain(|id, _| agents().any(|a| a.id == *id && asks(a)));
    for a in agents() {
        if asks(a) {
            let sure = a.group == Group::Needs;
            // Without how many more there are.
            let more = |rest: &str| rest.strip_suffix(')').is_some_and(|n| n.parse::<usize>().is_ok());
            let question = a.question.rsplit_once(" (+").filter(|(_, rest)| more(rest)).map_or(a.question.as_str(), |(first, _)| first);
            let wait = waits.entry(a.id.clone()).or_default();
            // What a subagent asks is not in the log of its parent, nor since when.
            let child = question.is_empty() && !a.subagents.is_empty();
            // Answered and asked again between two looks. The words may come a little later than the question.
            if wait.since == 0 || wait.sure != sure || !wait.question.is_empty() && !question.is_empty() && wait.question != question {
                wait.since = if child { now } else { now - a.quiet.max(0) };
            }
            wait.sure = sure;
            if !question.is_empty() {
                wait.question = question.into();
            }
            let need = Need {
                id: format!("{}/{}", machine(a), a.full), // the same with other machines or without
                name: a.title().into(),
                project: a.project.clone(),
                tool: a.tool.clone(),
                place: place(a, &variable),
                machine: machine(a).into(),
                kind: words::call(a),
                since: wait.since,
                dated: a.ended.is_some() && !child,
            };
            if sure { &mut line.needs } else { &mut line.maybe }.push(need);
        } else if a.group == Group::Working {
            *line.working.entry(place(a, &variable)).or_default() += 1;
        }
    }
    for (computer, name) in view.computers() {
        let paseo = (computer.off == Off::Broken).then(|| "Paseo".to_owned());
        line.unseen.extend(paseo.into_iter().chain(computer.mute.iter().cloned()).map(|what| what + &name));
    }
    // The user closed it, or there is none: nothing is missing.
    let fine = [tx("Paseo is not running"), tx("no Claude Code, Codex, omp or Paseo found")];
    for m in view.machines.iter().filter(|m| !m.problem.is_empty() && !fine.contains(&m.problem.as_str())) {
        match m.name.as_str() {
            name if name != tx("here") => line.unseen.push(name.into()),
            _ if m.problem == tx("Paseo is not responding.") => line.unseen.push("Paseo".into()),
            _ => {}
        }
    }
    line
}

/// When the configuration was changed last.
pub fn configured() -> Option<SystemTime> {
    config::FILE.metadata().and_then(|about| about.modified()).ok()
}

/// Run until nobody listens. `with`: when the configuration this runs with was changed last.
pub fn serve(with: Option<SystemTime>) -> ! {
    find_programs(); // before the first thread
    // Who started this may be gone without a word; the end of its pipe tells. Another input means nothing.
    if sys::is_pipe(0) {
        std::thread::spawn(|| {
            let mut unread = [0; 4096];
            while std::io::stdin().lock().read(&mut unread).is_ok_and(|n| n > 0) {}
            std::process::exit(0);
        });
    }
    let mut machines = machines();
    let mut collector = Collector::default();
    collector.frugal = true;
    let (mut told, mut waits, mut looks) = (None, HashMap::new(), 0);
    loop {
        if !sys::is_read(1) {
            std::process::exit(0);
        }
        if configured() != with {
            // Other machines, perhaps: begin again as the same process, so that nobody notices.
            let failed = Command::new(std::env::current_exe().unwrap_or_else(|_| "whodo".into())).arg("--watch").exec();
            eprintln!("whodo: {failed}");
            std::process::exit(1);
        }
        let used = sys::children_time();
        // No agents anywhere is an answer too.
        let view = look(&mut collector, &mut machines).unwrap_or_else(|why| {
            let mut view = View::default();
            view.now.off = if why == crate::model::Trouble::Broken { Off::Broken } else { Off::No };
            view
        });
        let line = line(&view, clock::now() as i64, &mut waits, sys::variable);
        // The first look may come before the programs have answered.
        looks += 1;
        if looks > 1 && (told.as_ref() != Some(&line) || !line.needs.is_empty()) {
            send(&serde_json::to_value(&line).unwrap_or_default());
            told = Some(line);
        }
        std::thread::sleep(Duration::from_secs_f64(if looks < 3 { 1.0 } else { pause(sys::children_time() - used) }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use crate::model::MachineLook;

    #[test]
    fn a_line_tells_who_where_and_since_when() {
        let mut view = demo::view(false, &HashMap::new());
        let first = view.now.agents.iter().position(|a| a.group == Group::Needs).unwrap();
        view.now.agents.truncate(first + 1);
        view.now.agents.drain(..first);
        let mut a = view.now.agents[0].clone();
        (a.id, a.alone, a.pid, a.quiet) = ("b".into(), true, Some(7), 30);
        view.now.agents.push(a.clone());
        let tern = |_: i32, name: &str| (name == "TERM_PROGRAM" || name == "REX_BLOCK").then(|| "tern".to_owned());
        let mut since = HashMap::new();
        let said = line(&view, 1000, &mut since, tern);
        let of = |line: &Line| line.needs.iter().map(|n| (n.place.clone(), n.kind, n.since)).collect::<Vec<_>>();
        assert_eq!(of(&said)[1], ("Tern".into(), "permission", 970));
        assert_eq!(of(&said)[0].0, "Paseo");
        assert!(said.needs[1].dated && said.needs[1].id == format!("/{}", a.full), "{said:?}");
        let text = serde_json::to_string(&said).unwrap();
        assert!(!text.contains("git push") && !text.contains(&a.task), "{text}");
        // The first words of the user are no title.
        (view.now.agents[1].name, view.now.agents[1].untitled) = ("Buy the se…".into(), true);
        assert_eq!(line(&view, 1065, &mut since, tern).needs[1].name, view.now.agents[1].project);
        view.now.agents[1] = a.clone();
        // Later nothing is new.
        view.now.agents[1].quiet = 95;
        assert_eq!(line(&view, 1065, &mut since, tern), said);
        // Answered, and asked for something else before the next look.
        (view.now.agents[1].question, view.now.agents[1].quiet) = ("rm -r x".into(), 2);
        let again = line(&view, 1070, &mut since, tern);
        assert_eq!((again.needs[1].since, &again.needs[1].id), (1068, &said.needs[1].id));
        // A subagent asks: the log of its parent does not tell what, nor since when.
        let mut parent = a.clone();
        (parent.id, parent.question, parent.quiet, parent.subagents) = ("p".into(), String::new(), 1200, vec!["agent-1".into()]);
        view.now.agents.push(parent);
        let child = line(&view, 1070, &mut since, tern);
        assert_eq!((child.needs[2].since, child.needs[2].dated), (1070, false));
        view.now.agents.pop();
        // Work is counted by place, on another machine without a guess at the terminal.
        view.now.agents[1].group = Group::Working;
        view.now.agents[1].machine = Some("studio".into());
        let said = line(&view, 1070, &mut since, tern);
        assert_eq!((said.needs.len(), said.working), (1, BTreeMap::from([("a terminal".to_owned(), 1)])));
        // What may wait is neither work nor peace.
        (view.now.agents[1].group, view.now.agents[1].question) = (Group::Waiting, "git push".into());
        let said = line(&view, 1070, &mut since, tern);
        assert_eq!((said.maybe.len(), said.working.len()), (1, 0));
        // Which of two windows it is may be unknown, but not where, if both are there.
        let mut b = a.clone();
        (b.pid, b.near) = (None, vec![7, 8]);
        assert_eq!(place(&b, &tern), "Tern");
        let kitty = |name: &str| (name == "TERM_PROGRAM").then(|| "kitty".to_owned());
        assert_eq!(terminal(&kitty), "kitty");
        let paseo = |name: &str| kitty(name).or(["PASEO_TERMINAL_ID", "REX_BLOCK"].contains(&name).then(String::new));
        assert_eq!(terminal(&paseo), "a Paseo terminal");
        assert_eq!(place(&b, &|pid, name| tern(pid, name).filter(|_| pid == 7)), "a terminal");
        // One that cannot be reached is told, and not whatever it said last.
        (view.now.agents[0].lost, view.now.off) = (true, Off::Broken);
        let said = line(&view, 1070, &mut since, tern);
        assert_eq!((said.needs.len(), said.unseen), (0, vec!["Paseo".to_owned()]));
        // A server without anything open lacks nothing.
        let machine = |name: &str, problem: &str| MachineLook { name: name.into(), problem: problem.into(), look: None };
        view.machines = vec![machine("closed", tx("Paseo is not running")), machine("away", tx("not reachable, trying again"))];
        assert_eq!(line(&view, 1070, &mut since, tern).unseen, ["away"]);
    }
}
