//! `whodo --watch`: who does what, what is finished, who needs the user and what loads the computers, for programs that show
//! it elsewhere, such as the plugins for Paseo and Tern. It writes a line of JSON at the start and whenever something in it
//! changes, after every look while someone waits, and at least once a minute, so that a reader knows how things are. It
//! takes no orders. Tasks, commands, questions, replies and the names the user gave to jobs are left out: nobody knows where
//! a reader shows them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::time::Duration;

use serde::Serialize;

use crate::app::{look, machines};
use crate::collector::Collector;
use crate::far::{CALMLY, find_programs, pause, send};
use crate::lang::tx;
use crate::model::{Agent, Group, Off, Snapshot, View};
use crate::screen::Screen;
use crate::{clock, config, lang, run, state, sys, words};

pub mod tmux;

#[derive(Debug, Default, PartialEq, Serialize)]
struct Line {
    /// Of this format; new fields may come without a new number.
    v: u8,
    /// Whoever needs the user, as whodo sorts them.
    needs: Vec<One>,
    /// Whoever may need the user; from outside nobody can be sure.
    maybe: Vec<One>,
    /// Everybody else.
    rest: Vec<One>,
    /// How many are finished, but left out of `rest`: whoever finished before those that are in it.
    older: usize,
    /// Those that can be seen now.
    computers: Vec<Computer>,
    /// How many are at work, by place: for readers that do not know `rest`.
    working: BTreeMap<String, usize>,
    /// What should be watched, but cannot be seen now: its agents may be missing here.
    unseen: Vec<String>,
}

#[derive(Debug, PartialEq, Serialize)]
struct One {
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
    /// Unix seconds by the clock here: since when it needs the user, or when it finished; 0 for the others.
    since: i64,
    /// Which finish this is: the same number until it finishes again, whatever its title and however wrong its computer's
    /// clock. 0 for the others.
    finish: i64,
    /// Whether its log tells since when; otherwise that is when it was first seen so.
    dated: bool,
    /// `needs`, `maybe`, `working`, `waiting`, `stuck` or `done`.
    state: &'static str,
    /// One of `DOINGS`, how many of its subagents work, or how much is left on its own list.
    doing: String,
    /// How much it has left undone of its own list, since the user wrote to it. One with nothing left is finished.
    left: usize,
    /// It finished since the user looked at whodo last, in whatever window; where whodo itself was never opened, since this
    /// began to watch.
    fresh: bool,
    /// When it asked the question that it ended with, if nobody is known to have read that; 0 after a day.
    #[serde(skip)]
    asked: i64,
    /// The user knows what it has left undone.
    #[serde(skip)]
    known: bool,
    /// How many steps its own plan has, and how many of them it calls done: 0 without a plan.
    steps: i64,
    steps_done: i64,
    /// Percent of its whole computer, with the jobs it started.
    cpu: i64,
    /// What Paseo calls it and the computer it is on, to open it there; empty without Paseo.
    agent: String,
    server: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Computer {
    /// Empty for this one.
    name: String,
    cpu: i64,
    /// What no agent started, the heaviest first, in percent of the whole computer.
    others: Vec<(String, i64)>,
}

/// How many finished agents are told, the last ones first of all.
const FINISHED: usize = 40;
/// Agents in one list, of all computers together. Each of them has the same share.
const MANY: usize = 200;

/// All that is ever said about what an agent does. The names of tools and jobs come from others, and may tell too much.
const DOINGS: [&str; 42] = [
    "Asking you a question",
    "Between two steps",
    "Building",
    "Building the iOS app",
    "Checking code",
    "Checking code for errors",
    "Done, but a job is still running",
    "Editing files",
    "Failed and stopped",
    "Failing repeatedly",
    "Fetching from the web",
    "Finished",
    "Has a question",
    "Its background job is running",
    "Its subagent is working",
    "May be waiting for your answer",
    "Needs your permission",
    "No response from the model",
    "Preparing files",
    "Reading code",
    "Reading code and logs",
    "Running a command",
    "Running a script",
    "Running code",
    "Running tests",
    "Saving its changes",
    "Searching the web",
    "Setting a reminder",
    "State unknown",
    "Stopped, no jobs running",
    "Talking to other agents",
    "Thinking",
    "Updating its to-do list",
    "Using a phone or simulator",
    "Using Docker",
    "Using a terminal",
    "Waiting",
    "Waiting for an update",
    "Waiting for its background job",
    "Waiting for you",
    "Working",
    "Working on GitHub",
];

/// What an agent does, without a time.
fn doing(a: &Agent) -> String {
    let text = match a {
        a if a.failing => tx("Failing repeatedly"),
        a if asks(a) && a.asked_ago() < 3600 => tx("Has a question"),
        a => words::split_time(&a.doing).0,
    };
    let counts = |text: &str, known: &[&str]| {
        text.split_once(' ').is_some_and(|(count, what)| count.parse::<usize>().is_ok() && known.contains(&what))
    };
    if DOINGS.contains(&text)
        || counts(text, &["left to do", "left, a job is still running"])
        || text.strip_prefix("Waiting for ").is_some_and(|rest| counts(rest, &["agent or job", "agents or jobs"]))
        || text.strip_prefix("Its ").is_some_and(|rest| counts(rest, &["subagents are working"]))
    {
        return text.into();
    }
    let unknown = match a.group {
        Group::Needs => "Waiting for you",
        Group::Working => "Working",
        Group::Waiting => "Waiting",
        Group::Idle => "Finished",
    };
    unknown.into()
}

/// Whether it ended with a question that the user has not seen, as far as Paseo or OpenCode tells that.
fn asks(a: &Agent) -> bool {
    a.group == Group::Idle && !a.asks.is_empty() && a.is_unseen()
}

/// Where an agent is answered.
fn place(a: &Agent, variable: &impl Fn(i32, &str) -> Option<String>) -> String {
    if !a.alone {
        return "Paseo".into();
    }
    if !a.app.is_empty() {
        return program(&a.app).unwrap_or("an app").into();
    }
    if a.tool == "opencode" && a.pid.is_none() && a.near.is_empty() && machine(a).is_empty() {
        return "OpenCode".into(); // it has no window now, and any can open it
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
        name => program(name.unwrap_or_default()).unwrap_or("a terminal").into(),
    }
}

/// The name of a program, if it is one: what comes from elsewhere may be a message to whoever reads the notification.
fn program(name: &str) -> Option<&str> {
    let is_name = (1..=30).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || " .-_".contains(c));
    (is_name && words::discreet(name) == name).then_some(name)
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

/// The same with other machines or without. Two agents may have the same short one.
fn id(a: &Agent) -> String {
    format!("{}/{}", machine(a), a.full)
}

fn one(a: &Agent, state: &'static str, since: i64, variable: &impl Fn(i32, &str) -> Option<String>) -> One {
    let of_paseo = |id: &str| if a.alone { String::new() } else { id.to_owned() };
    let (steps_done, steps) = a.plan.as_ref().map_or((0, 0), |(done, all, _)| (*done, *all));
    One {
        id: id(a),
        name: words::plainly(a.title()),
        project: words::plainly(&a.project),
        tool: program(&a.tool).unwrap_or("agent").into(),
        place: place(a, variable),
        machine: machine(a).into(),
        kind: "",
        since,
        finish: 0,
        dated: true,
        state,
        doing: doing(a),
        left: a.left(),
        fresh: false,
        asked: 0,
        known: false,
        steps,
        steps_done,
        cpu: a.cpu.round() as i64,
        agent: of_paseo(&a.full),
        server: of_paseo(&a.server),
    }
}

/// `named`: loads that the user gave a name to.
fn computers(view: &View, named: &[config::Rule]) -> Vec<Computer> {
    let of = |name: &str, look: &Snapshot| {
        let mut others: Vec<(String, i64)> = vec![];
        for other in look.others.iter().filter(|other| other.cpu >= 2.0) {
            let name = if named.iter().any(|rule| words::discreet(&rule.name) == other.name) { "Other programs" } else { &other.name };
            match others.iter_mut().find(|(known, _)| known == name) {
                Some((_, cpu)) => *cpu += other.cpu.round() as i64,
                None => others.push((name.into(), other.cpu.round() as i64)),
            }
        }
        others.sort_by_key(|(_, cpu)| std::cmp::Reverse(*cpu));
        others.truncate(3);
        Computer { name: if name == tx("here") { "" } else { name }.into(), cpu: look.cpu.round() as i64, others }
    };
    if view.machines.is_empty() {
        return vec![of("", &view.now)];
    }
    let there = view.machines.iter().filter(|m| m.problem.is_none());
    there.filter_map(|m| Some(of(&m.name, m.look.as_ref()?))).collect()
}

/// `waits`: what each agent asked for in the last line. `read`: what the user knows of how they ended.
fn line(
    view: &View,
    now: i64,
    waits: &mut HashMap<String, Wait>,
    read: &HashSet<u64>,
    variable: impl Fn(i32, &str) -> Option<String>,
) -> Line {
    let mut line = Line { v: 1, ..Line::default() };
    let agents = || view.now.agents.iter().filter(|a| !a.lost);
    let asks = |a: &Agent| a.group == Group::Needs || Screen::may_need(a);
    let asking: HashSet<String> = agents().filter(|a| asks(a)).map(id).collect();
    waits.retain(|known, _| asking.contains(known));
    for a in agents() {
        if asks(a) {
            let sure = a.group == Group::Needs;
            let question = words::first_asked(&a.question);
            let wait = waits.entry(id(a)).or_default();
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
            let (state, list) = if sure { ("needs", &mut line.needs) } else { ("maybe", &mut line.maybe) };
            let dated = a.ended.is_some() && !child;
            list.push(One { kind: words::call(a), dated, ..one(a, state, wait.since, &variable) });
            continue;
        }
        let ended = a.ended.as_deref().map_or(0, clock::moment);
        let (state, since) = match a.group {
            _ if a.stuck || a.failing => ("stuck", 0),
            Group::Working => ("working", 0),
            Group::Idle if ended == 0 => continue, // it has done nothing yet
            Group::Idle => ("done", ended),
            _ => ("waiting", 0),
        };
        let ahead = || view.machines.iter().find(|m| Some(&m.name) == a.machine.as_ref())?.look.as_ref().map(|look| look.ahead);
        let finish = if state == "done" { ended + ahead().unwrap_or(0) } else { 0 };
        let knows = |what: u64| !a.is_unseen() || read.contains(&what);
        // Also while a job of its own goes on: what it asks waits for an answer all the same.
        let is_open = ended > 0 && (a.new || a.asked_ago() < 86400);
        let asked = a.question_id().filter(|question| is_open && !knows(*question)).map_or(0, |_| ended - a.went_on);
        let one = One { finish, asked, known: a.rest_id().is_some_and(knows), ..one(a, state, since, &variable) };
        if a.group == Group::Working {
            *line.working.entry(one.place.clone()).or_default() += 1;
        }
        line.rest.push(one);
    }
    // Of each computer by itself: none of them may hide what the others tell, or make this too long for whoever reads it.
    let finished = |line: &Line| line.rest.iter().filter(|one| one.state == "done").count();
    let all = finished(&line);
    let mut ends: HashMap<String, Vec<i64>> = HashMap::new();
    for one in line.rest.iter().filter(|one| one.state == "done") {
        ends.entry(one.machine.clone()).or_default().push(one.since);
    }
    ends.values_mut().for_each(|ends| ends.sort_unstable_by(|a, b| b.cmp(a)));
    let is_news = |one: &One| one.asked > 0 || one.left > 0;
    let is_late = |one: &One| ends[&one.machine].get(FINISHED - 1).is_none_or(|last| one.since >= *last);
    line.rest.retain(|one| one.state != "done" || is_news(one) || is_late(one));
    [&mut line.needs, &mut line.maybe, &mut line.rest].into_iter().for_each(shorten);
    line.older = all - finished(&line);
    line.computers = computers(view, &config::rules().load);
    for (computer, name) in view.computers() {
        let paseo = (computer.off == Off::Broken).then(|| "Paseo".to_owned());
        line.unseen.extend(paseo.into_iter().chain(computer.mute.iter().cloned()).map(|what| what + &name));
    }
    let misses = |m: &crate::model::MachineLook| m.look.as_ref().is_some_and(|s| s.missing);
    for m in view.machines.iter().filter(|m| m.is_missed() || misses(m)) {
        match m.name.as_str() {
            name if name != tx("here") => line.unseen.push(name.into()),
            _ if m.problem.is_some() => line.unseen.push("Paseo".into()),
            _ => {}
        }
    }
    line
}

/// Keep about MANY of them, and of each computer as many as of any other, as long as it has some.
fn shorten(list: &mut Vec<One>) {
    if list.len() <= MANY {
        return;
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut turn = |one: &One| {
        let count = counts.entry(one.machine.clone()).or_default();
        *count += 1;
        *count
    };
    let turns: Vec<usize> = list.iter().map(&mut turn).collect();
    let mut sorted = turns.clone();
    sorted.sort_unstable();
    let mut turns = turns.into_iter();
    list.retain(|_| turns.next() <= Some(sorted[MANY - 1]));
}

/// Whether two loads are the same to a person: less than 3 points or a fifth apart.
fn near(told: i64, now: i64) -> bool {
    (told - now).abs() < 3.max(told / 5)
}

impl Line {
    fn all(&self) -> impl Iterator<Item = &One> {
        self.needs.iter().chain(&self.maybe).chain(&self.rest)
    }

    /// With who finished since the user looked at whodo last. Whoever ended with a question since then may need the user.
    fn since(mut self, looked: i64) -> Line {
        for one in &mut self.rest {
            one.fresh = one.state == "done" && one.since > looked && !one.known;
        }
        let doing = || tx("Has a question").to_owned();
        let asking = self.rest.extract_if(.., |one| one.asked > looked);
        let asking = asking.map(|one| One { state: "maybe", kind: "question", fresh: false, doing: doing(), since: one.asked, ..one });
        self.maybe.extend(asking);
        self
    }

    /// Whether a load is clearly another one now.
    fn is_moved(&self, now: &Line) -> bool {
        let known: HashMap<&str, i64> = self.all().map(|one| (one.id.as_str(), one.cpu)).collect();
        let same = |told: &Computer, now: &Computer| {
            // One that is missing in a list is as good as nothing.
            let of = |list: &Computer, name: &str| list.others.iter().find(|(other, _)| other == name).map_or(0, |(_, cpu)| *cpu);
            let mut names = told.others.iter().chain(&now.others).map(|(name, _)| name);
            near(told.cpu, now.cpu) && names.all(|name| near(of(told, name), of(now, name)))
        };
        now.all().any(|one| known.get(one.id.as_str()).is_some_and(|told| !near(*told, one.cpu)))
            || now.computers.iter().any(|now| self.computers.iter().any(|told| told.name == now.name && !same(told, now)))
    }
}

/// What was told last, and when.
#[derive(Default)]
struct Last {
    line: Option<Line>,
    at: f64,
    /// When the loads in it were taken.
    loads_at: f64,
}

impl Last {
    /// The line, if it is to be told now. Loads move all the time: one that is clearly another is a reason to tell, but not
    /// more often than every half minute, and what is told of them is never older than a minute.
    fn tell(&mut self, mut line: Line, now: f64) -> Option<&Line> {
        let age = now - self.loads_at;
        if let Some(told) = self.line.as_ref().filter(|told| age < 30.0 || age < 60.0 && !told.is_moved(&line)) {
            let known: HashMap<&str, i64> = told.all().map(|one| (one.id.as_str(), one.cpu)).collect();
            for one in line.needs.iter_mut().chain(&mut line.maybe).chain(&mut line.rest) {
                one.cpu = known.get(one.id.as_str()).copied().unwrap_or(one.cpu);
            }
            for computer in &mut line.computers {
                if let Some(known) = told.computers.iter().find(|known| known.name == computer.name) {
                    computer.clone_from(known);
                }
            }
        } else {
            self.loads_at = now;
        }
        if self.line.as_ref() == Some(&line) && line.needs.is_empty() && now - self.at < 60.0 {
            return None;
        }
        self.at = now;
        Some(self.line.insert(line))
    }
}

/// Run until nobody listens.
pub fn serve() -> ! {
    find_programs(); // before the first thread
    // Who started this may be gone without a word; the end of its pipe tells. Another input means nothing.
    if sys::is_pipe(0) {
        std::thread::spawn(|| {
            let mut unread = [0; 4096];
            while std::io::stdin().lock().read(&mut unread).is_ok_and(|n| n > 0) {}
            std::process::exit(0);
        });
    }
    let mut last = Last::default();
    follow("--watch", |_, line| {
        if let Some(line) = last.tell(line, clock::mono()) {
            send(&serde_json::to_value(line).unwrap_or_default());
        }
        CALMLY
    })
}

/// Begin anew as the same process, so that nobody notices. `option`: what it was started with.
fn begin_anew(option: &str) -> ! {
    crate::machine::end_all();
    let failed = run::again().arg(option).env(run::AGAIN, "1").exec();
    eprintln!("whodo: {failed}");
    std::process::exit(1)
}

/// Look again and again until nobody reads this any more. `option`: what this was started with. `tell` gets how things are, and
/// returns the seconds until the next look.
fn follow(option: &str, mut tell: impl FnMut(&View, Line) -> f64) -> ! {
    crate::machine::end_by_signal();
    let mut machines = machines();
    let mut collector = Collector::default();
    collector.frugal = true;
    let (mut waits, mut read, mut viewed, mut looks) = (HashMap::new(), HashSet::new(), vec![], 0);
    let began = clock::now();
    loop {
        if !sys::is_read(1) {
            std::process::exit(0);
        }
        if config::is_changed() {
            begin_anew(option); // other machines, perhaps
        }
        let used = sys::time_used();
        // No agents anywhere is an answer too.
        let view = look(&mut collector, &mut machines).unwrap_or_else(|why| {
            let mut view = View::default();
            view.now.off = if why == crate::model::Trouble::Broken { Off::Broken } else { Off::No };
            view
        });
        let kept = state::load();
        if lang::is_changed(&kept.lang) {
            begin_anew(option);
        }
        let looked = Some(kept.last).filter(|last| *last > 0.0).unwrap_or(began);
        // In whodo, or there where the agent runs: also once it has gone on by itself and ends with the same. Not at the first
        // look: Paseo may tell a moment later that it is new.
        let now: Vec<u64> = view.now.agents.iter().filter(|a| !a.is_unseen()).flat_map(Agent::endings).collect();
        read.extend(kept.read.into_iter().chain(now.iter().copied().filter(|one| viewed.contains(one))));
        viewed = now;
        let line = line(&view, clock::now() as i64, &mut waits, &read, sys::variable).since(looked as i64);
        // The first look may come before the programs have answered.
        looks += 1;
        let least = if looks > 1 { tell(&view, line) } else { 1.0 };
        std::thread::sleep(Duration::from_secs_f64(if looks < 3 { 1.0 } else { pause(sys::time_used() - used, least) }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use crate::model::Problem;
    use crate::model::{MachineLook, Request};

    fn nowhere(_: i32, _: &str) -> Option<String> {
        None
    }

    /// For a user who has read nothing yet.
    fn line(view: &View, now: i64, waits: &mut HashMap<String, Wait>, variable: impl Fn(i32, &str) -> Option<String>) -> Line {
        super::line(view, now, waits, &HashSet::new(), variable)
    }

    fn said(view: &View) -> Line {
        line(view, clock::now() as i64, &mut HashMap::new(), nowhere)
    }

    #[test]
    fn what_finished_is_news_until_the_user_looks() {
        let view = demo::view(false, &Default::default());
        let fresh = |minutes: i64| {
            let all = said(&view).since(clock::now() as i64 - 60 * minutes);
            all.rest.into_iter().filter(|one| one.fresh).map(|one| one.name).collect::<Vec<_>>()
        };
        assert_eq!(fresh(1), [""; 0]);
        assert_eq!(fresh(20), ["Dark mode contrast"]);
        // One that ended with a question may need the user until then.
        let asks = |minutes: i64| {
            let all = said(&view).since(clock::now() as i64 - 60 * minutes);
            all.maybe.into_iter().map(|one| (one.name, one.state, one.kind)).collect::<Vec<_>>()
        };
        assert_eq!((asks(1).len(), asks(20)), (0, vec![("Tax rules for 2027".to_owned(), "maybe", "question")]));
        // Also after a long lunch, but not for days, unless it is known that nobody has read it.
        let mut view = view.clone();
        let mut after = |hours: i64, alone: bool| {
            let a = view.now.agents.iter_mut().find(|a| !a.asks.is_empty()).unwrap();
            (a.alone, a.new) = (alone, !alone);
            (a.quiet, a.ended) = (3600 * hours, Some(clock::stamp_of(clock::now() as i64 - 3600 * hours)));
            let all = said(&view).since(clock::now() as i64 - 200 * 3600);
            all.maybe.into_iter().map(|one| one.doing).collect::<Vec<_>>()
        };
        let question = vec!["Has a question".to_owned()];
        assert_eq!([after(3, true), after(30, true), after(30, false)], [question.clone(), vec![], question]);
        // It has gone on by itself since it asked: then a look at whodo in between was after the question, and so was reading it.
        let mut later = view.clone();
        let a = later.now.agents.iter_mut().find(|a| !a.asks.is_empty()).unwrap();
        (a.quiet, a.ended, a.went_on) = (60, Some(clock::stamp_of(clock::now() as i64 - 60)), 600);
        let (ended, read) = (clock::moment(a.ended.as_ref().unwrap()), a.question_id().unwrap());
        let told = |read: &[u64], looked: i64| {
            let line = super::line(&later, clock::now() as i64, &mut HashMap::new(), &read.iter().copied().collect(), nowhere);
            line.since(looked).maybe.into_iter().map(|one| one.since - ended).collect::<Vec<_>>()
        };
        assert_eq!([told(&[], 1), told(&[7], ended - 700)], [[-600], [-600]]);
        assert_eq!([told(&[read], 1), told(&[], ended - 300)], [[0; 0], [0; 0]]);
        // Also while a job goes on that it has started, as on the screen.
        let mut busy = later.clone();
        let a = busy.now.agents.iter_mut().find(|a| !a.asks.is_empty()).unwrap();
        (a.group, a.doing) = (Group::Waiting, "Waiting for its background job".into());
        let told = |looked: i64| said(&busy).since(looked).maybe.into_iter().map(|one| (one.name, one.kind)).collect::<Vec<_>>();
        assert_eq!((told(1), told(ended - 300)), (vec![("Tax rules for 2027".to_owned(), "question")], vec![]));
        // However many others have finished since.
        let done = view.now.agents.iter().find(|a| a.name == "Dark mode contrast").unwrap().clone();
        view.now.agents.extend((0..2 * FINISHED).map(|i| Agent { full: i.to_string(), ..done.clone() }));
        let a = view.now.agents.iter_mut().find(|a| !a.asks.is_empty()).unwrap();
        (a.quiet, a.ended) = (10_800, Some(clock::stamp_of(clock::now() as i64 - 10_800)));
        assert_eq!(said(&view).since(1).maybe.len(), 1);
    }

    #[test]
    fn the_first_line_of_the_screen_says_the_same() {
        // To a user who sits there and has read nothing yet.
        let on_screen = |view: &View| {
            let mut screen = Screen::new(state::State { last: clock::now(), ..Default::default() }, true);
            screen.looked(Ok(view.clone()));
            let mut c = crate::canvas::Canvas::new(40, 120);
            screen.draw(&mut c);
            let text = c.grid.text(0);
            let says = text.trim_start().split("   ").next().unwrap();
            let words = [
                ("have a look at", "stuck"),
                ("All dark", "nobody"),
                ("has a question", "maybe"),
                ("may need", "maybe"),
                ("needs", "needs"),
            ];
            words.iter().find(|(words, _)| says.contains(words)).unwrap_or_else(|| panic!("{says}")).1
        };
        let in_line = |view: &View| {
            let line = said(view).since(1);
            match () {
                () if !line.needs.is_empty() => "needs",
                () if !line.maybe.is_empty() => "maybe",
                () if line.rest.iter().any(|one| one.state == "stuck") => "stuck",
                () => "nobody",
            }
        };
        // Whether its turn is over, so that it may have asked something.
        let doings = [
            (Group::Needs, "Needs your permission", false),
            (Group::Working, "Thinking", false),
            (Group::Working, "Its subagent is working", true),
            (Group::Working, "Its background job is running", true),
            (Group::Waiting, "Waiting for its background job", true),
            (Group::Waiting, "Between two steps", true),
            (Group::Waiting, "May be waiting for your answer", false),
            (Group::Idle, "Done, your turn", true),
        ];
        let mut view = demo::view(false, &Default::default());
        view.now.agents.retain(|a| a.name == "Tax rules for 2027");
        let mut heard = HashSet::new();
        for (group, doing, ends) in doings {
            for (alone, tool) in [(true, "claude"), (true, "opencode"), (false, "claude")] {
                for bits in 0..32 {
                    let is = |bit: i32| bits >> bit & 1 == 1;
                    let a = &mut view.now.agents[0];
                    (a.group, a.doing, a.alone, a.tool) = (group, doing.into(), alone, tool.into());
                    a.asks = if ends && is(0) { "Shall I push it?" } else { "" }.into();
                    (a.new, a.blind) = (ends && is(1), is(2));
                    (a.stuck, a.failing) = (group == Group::Waiting && is(3), [Group::Working, Group::Waiting].contains(&group) && is(4));
                    let says = on_screen(&view);
                    assert_eq!(says, in_line(&view), "{:?}", view.now.agents[0]);
                    heard.insert(says);
                }
            }
        }
        assert_eq!(heard.len(), 4);
    }

    #[test]
    fn everybody_is_told_with_what_they_do() {
        let mut view = demo::view(false, &Default::default());
        let all = said(&view);
        let of = |name: &str| all.rest.iter().find(|one| one.name == name).unwrap_or_else(|| panic!("{name} in {all:?}"));
        let works = of("Offline checkout");
        assert_eq!((works.state, works.doing.as_str(), works.cpu), ("working", "Running tests", 10));
        assert_eq!((works.steps_done, works.steps, works.agent.as_str()), (3, 5, "demo-2"));
        let (stuck, done) = (of("Invoice PDF export"), of("Tax rules for 2027"));
        assert_eq!((stuck.state, stuck.doing.as_str(), stuck.since), ("stuck", "Stopped, no jobs running", 0));
        assert_eq!(of("Onboarding in Spanish").doing, "Its 2 subagents are working");
        assert!(
            (done.state, done.doing.as_str()) == ("done", "Has a question") && (clock::now() as i64 - 240 - done.since).abs() < 60,
            "{done:?}"
        );
        let early = of("Faster start of the app");
        assert_eq!((early.state, early.doing.as_str(), early.left), ("done", "1 left to do", 1));
        assert!(all.rest.iter().filter(|one| one.left > 0).count() == 1, "{all:?}");
        // Once it was looked at in Paseo it is no news, like in the window of whodo.
        for (is_new, is_read) in [(true, false), (true, true), (false, false)] {
            let a = view.now.agents.iter_mut().find(|a| a.left() > 0).unwrap();
            a.new = is_new;
            let read = a.rest_id().into_iter().filter(|_| is_read).collect();
            let line = super::line(&view, clock::now() as i64, &mut HashMap::new(), &read, nowhere).since(0);
            assert_eq!(line.rest.iter().any(|one| one.left > 0 && one.fresh), is_new && !is_read);
        }
        assert!(of("Map tile cache").agent.is_empty()); // it runs without Paseo
        assert_eq!(all.needs.len() + all.maybe.len() + all.rest.len(), view.now.agents.len());
        // The last ones that finished, however long ago; how many more there are is told.
        let first = view.now.agents.iter().find(|a| a.name == "Tax rules for 2027").unwrap().clone();
        let ended = |n: i32| Some(format!("2026-01-01T00:{n:02}:00Z"));
        view.now.agents = (0..50).map(|n| Agent { full: n.to_string(), asks: String::new(), ended: ended(n), ..first.clone() }).collect();
        let many = said(&view);
        assert_eq!((many.rest.len(), many.older), (FINISHED, 10));
        // Another computer hides none of them, however many it tells of, and the line stays short enough to be read.
        let mut flood = view.clone();
        let loud = |n: usize| Agent {
            full: format!("{n}{}", "x".repeat(190)),
            machine: Some("loud".into()),
            ended: Some(clock::stamp_of(clock::now() as i64)),
            group: if n < 2000 { Group::Needs } else { Group::Idle },
            ..first.clone()
        };
        flood.now.agents.extend((0..4000).map(loud));
        let told = said(&flood);
        assert_eq!(told.rest.iter().filter(|one| one.machine.is_empty()).count(), FINISHED);
        assert!(serde_json::to_string(&told).unwrap().len() < 300_000);
        assert!(many.rest.iter().all(|one| one.name == first.name && one.id != "/9"), "{many:?}");
        // One that has left something undone is not among those that are only counted.
        let of = |ago: i64| Some(clock::stamp_of(clock::now() as i64 - ago));
        view.now.agents.iter_mut().for_each(|a| a.ended = of(60));
        let a = &mut view.now.agents[7];
        (a.ended, a.plan, a.unfinished) = (of(90_000), Some((1, 2, String::new())), vec!["Push it".into()]);
        assert!(said(&view).rest.iter().any(|one| one.left == 1));
    }

    #[test]
    fn each_computer_has_its_share_of_a_line() {
        let a = demo::view(false, &Default::default()).now.agents.swap_remove(0);
        let left = |all: &[(&str, usize)]| {
            let of = |(machine, count): &(&str, usize)| vec![Agent { machine: Some((*machine).into()), ..a.clone() }; *count];
            let mut list: Vec<One> = all.iter().flat_map(of).map(|a| one(&a, "needs", 0, &nowhere)).collect();
            shorten(&mut list);
            ["a", "b", "c"].map(|name| list.iter().filter(|one| one.machine == name).count())
        };
        assert_eq!(left(&[("a", 190), ("b", 10)]), [190, 10, 0]); // all of them have room
        assert_eq!(left(&[("a", 900), ("b", 30), ("c", 1)]), [169, 30, 1]);
        assert_eq!(left(&[("a", 900), ("b", 900)]), [100, 100, 0]);
    }

    #[test]
    fn nothing_private_is_told() {
        let mut view = demo::view(false, &Default::default());
        view.now.agents.retain(|a| a.name == "Offline checkout");
        let mut a = view.now.agents.remove(0);
        a.task = "SECRET task".into();
        a.asked = "SECRET words".into();
        a.note = "SECRET reply".into();
        a.plan = Some((3, 5, "SECRET step".into()));
        a.unfinished = vec!["SECRET step".into()];
        a.steps = vec![(None, "SECRET tool".into(), "SECRET command".into())];
        a.jobs = vec![("SECRET job".into(), 40.0, 1.0, 60.0)];
        let with = |group, doing: &str| Agent { group, doing: doing.into(), ..a.clone() };
        let asks = |tool: &str| Request {
            tool: tool.into(),
            text: "SECRET text".into(),
            id: "1".into(),
            complete: true,
            checking: false,
            input: String::new(),
        };
        view.now.agents = vec![
            with(Group::Working, "Using a tool: SECRET tool (3 min)"),
            with(Group::Waiting, "SECRET queue (52 min)"),
            with(Group::Waiting, "Its SECRET subagents are working"),
            with(Group::Waiting, "Status: SECRET"),
            with(Group::Idle, "SECRET end"),
            with(Group::Idle, "2 left to do (3 min ago)"),
            with(Group::Idle, "2 left to SECRET do"),
            Agent { question: "SECRET question".into(), requests: vec![asks("SECRET tool")], ..with(Group::Needs, "SECRET need") },
            Agent { question: "SECRET question".into(), ..with(Group::Waiting, "May be waiting for your answer") },
        ];
        view.now.others[0].name = "SECRET load".into();
        let mut all = said(&view);
        let doings: Vec<&str> = all.needs.iter().chain(&all.maybe).chain(&all.rest).map(|one| one.doing.as_str()).collect();
        let (needs, rest) = (["Waiting for you", "May be waiting for your answer"], ["Working", "Waiting", "Waiting", "Waiting"]);
        assert_eq!(doings, [&needs[..], &rest, &["Finished", "2 left to do", "Finished"]].concat());
        let rule = |name: &str| config::Rule { signs: vec![], name: name.into(), about: "SECRET why".into() };
        // The collector masks what looks like a password, in the names of loads too.
        view.now.others[1].name = "SECRET token=•••".into();
        all.computers = computers(&view, &[rule("SECRET load"), rule("SECRET token=private123")]);
        assert_eq!(all.computers[0].others[0].0, "Other programs");
        let text = serde_json::to_string(&all).unwrap();
        assert!(!text.contains("SECRET"), "{text}");
        // What comes from elsewhere is a name, or not told: it may be a message to whoever reads the notification.
        let odd = "Call 555 now: your computer is broken!";
        let odd = Agent { tool: odd.into(), app: odd.into(), alone: true, ..with(Group::Working, "Thinking") };
        view.now.agents = vec![Agent { name: "Pay\u{1b}[2J\nnow".into(), project: "Shop\u{7}\n2".into(), untitled: false, ..odd }];
        let all = said(&view);
        assert_eq!((all.rest[0].tool.as_str(), all.rest[0].place.as_str()), ("agent", "an app"));
        assert!(!all.rest[0].name.contains(['\u{1b}', '\n']) && !all.rest[0].project.contains(['\u{7}', '\n']), "{:?}", all.rest[0]);
    }

    #[test]
    fn a_wait_belongs_to_one_agent() {
        let mut view = demo::view(false, &Default::default());
        view.now.agents.retain(|a| a.group == Group::Needs);
        view.now.agents.truncate(1);
        let mut twin = view.now.agents[0].clone();
        view.now.agents[0].quiet = 500;
        (twin.full, twin.question, twin.quiet) = ("another".into(), "Which one?".into(), 20);
        view.now.agents.push(twin);
        let mut waits = HashMap::new();
        for now in [1000, 1010] {
            let all = line(&view, now, &mut waits, nowhere);
            assert_eq!([all.needs[0].since, all.needs[1].since], [500, 980]);
            view.now.agents.iter_mut().for_each(|a| a.quiet += 10);
        }
    }

    #[test]
    fn a_line_comes_for_news_and_not_for_every_percent() {
        let mut view = demo::view(false, &Default::default());
        view.now.agents.retain(|a| a.name == "Offline checkout");
        let mut last = Last::default();
        let mut at = |view: &View, now: f64| last.tell(said(view), now).map(|line| (line.rest[0].cpu, line.computers[0].cpu));
        let total = view.now.cpu.round() as i64;
        assert_eq!(at(&view, 100.0), Some((10, total)));
        view.now.agents[0].cpu = 12.0;
        assert_eq!(at(&view, 140.0), None); // about the same
        view.now.agents[0].cpu = 40.0;
        assert_eq!(at(&view, 145.0), Some((40, total)));
        view.now.agents[0].cpu = 5.0;
        assert_eq!(at(&view, 150.0), None); // told a moment ago
        view.now.agents[0].doing = "Thinking".into();
        assert_eq!(at(&view, 155.0), Some((40, total))); // news, and the load has time
        view.now.others.clear();
        assert_eq!(at(&view, 176.0), Some((5, total)));
        view.now.agents[0].cpu = 7.0;
        assert_eq!(at(&view, 230.0), None);
        assert_eq!(at(&view, 236.0), Some((7, total))); // still there, and no load is told for longer than it is true
        view.now.agents[0].group = Group::Needs;
        assert!(last.tell(said(&view), 240.0).is_some() && last.tell(said(&view), 245.0).is_some()); // somebody waits
    }

    #[test]
    fn the_heaviest_load_is_told() {
        let mut view = demo::view(false, &Default::default());
        for (other, cpu) in view.now.others.iter_mut().zip([8.0, 7.0, 1.0, 40.0]) {
            other.cpu = cpu;
        }
        let extra = crate::model::Other { name: "ffmpeg".into(), cpu: 7.5, ..view.now.others[0].clone() };
        view.now.others.insert(1, extra);
        assert_eq!(said(&view).computers[0].others[0], ("Kernel and small jobs".to_owned(), 40));
    }

    #[test]
    fn a_finish_is_the_same_whatever_the_clock_over_there() {
        let mut a = demo::view(false, &Default::default()).now.agents.into_iter().find(|a| a.group == Group::Idle).unwrap();
        let now = clock::now() as i64;
        let mut told = |ended: i64, ahead: i64| {
            a.ended = Some(clock::stamp_of(ended));
            let look = Snapshot { agents: vec![a.clone()], ahead, ..Snapshot::default() };
            let machine = MachineLook::of("dev", "", Some(look.into()));
            let all = said(&crate::machine::merged(vec![machine]));
            (all.rest[0].since, all.rest[0].finish)
        };
        let ended = now + 7200 - 60;
        assert_eq!(told(ended, 7200), (now - 60, ended));
        assert_eq!(told(ended, 7203), (now - 63, ended)); // measured again after a restart
        assert_eq!(told(now - 30, 0), (now - 30, now - 30));
    }

    #[test]
    fn a_line_tells_who_where_and_since_when() {
        let mut view = demo::view(false, &Default::default());
        let first = view.now.agents.iter().position(|a| a.group == Group::Needs).unwrap();
        view.now.agents.truncate(first + 1);
        view.now.agents.drain(..first);
        let mut a = view.now.agents[0].clone();
        (a.full, a.alone, a.pid, a.quiet) = ("b".into(), true, Some(7), 30);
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
        (parent.full, parent.question, parent.quiet, parent.subagents) = ("p".into(), String::new(), 1200, vec!["agent-1".into()]);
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
        // A session of OpenCode goes on without any.
        (b.tool, b.near) = ("opencode".into(), vec![]);
        assert_eq!(place(&b, &tern), "OpenCode");
        b.machine = Some("studio".into()); // nobody told about the windows there
        assert_eq!(place(&b, &tern), "a terminal");
        let kitty = |name: &str| (name == "TERM_PROGRAM").then(|| "kitty".to_owned());
        assert_eq!(terminal(&kitty), "kitty");
        for odd in ["token=private123", "/Users/me/term", "Bearer private123", "--password example1", "sk-abcdefghijkl"] {
            assert_eq!(terminal(&|name| (name == "TERM_PROGRAM").then(|| odd.into())), "a terminal", "{odd}");
        }
        assert_eq!(terminal(&|name| (name == "TERM_PROGRAM").then(|| "WezTerm".into())), "WezTerm");
        let paseo = |name: &str| kitty(name).or(["PASEO_TERMINAL_ID", "REX_BLOCK"].contains(&name).then(String::new));
        assert_eq!(terminal(&paseo), "a Paseo terminal");
        assert_eq!(place(&b, &|pid, name| tern(pid, name).filter(|_| pid == 7)), "a terminal");
        // One that cannot be reached is told, and not whatever it said last.
        (view.now.agents[0].lost, view.now.off) = (true, Off::Broken);
        let said = line(&view, 1070, &mut since, tern);
        assert_eq!((said.needs.len(), said.unseen), (0, vec!["Paseo".to_owned()]));
        // A server without anything open lacks nothing.
        // Nor does one that may be switched off, unless it is there and lets nobody in.
        let may_be_off = |problem| MachineLook { problem: Some(problem), may_be_off: true, ..MachineLook::of("laptop", "", None) };
        view.machines = vec![MachineLook::of("closed", "Paseo is not running", None), MachineLook::of("away", "not reachable", None)];
        view.machines.push(may_be_off(Problem::Gone("not reachable".into(), String::new())));
        assert_eq!(line(&view, 1070, &mut since, tern).unseen, ["away"]);
        view.machines.push(may_be_off(Problem::Barred("refused the login".into(), String::new())));
        assert_eq!(line(&view, 1070, &mut since, tern).unseen, ["away", "laptop"]);
        // Nor does one tell all that still looks for somebody.
        let look = Snapshot { missing: true, ..Snapshot::default() };
        view.machines = vec![MachineLook::of("back", "", Some(look.into()))];
        assert_eq!(line(&view, 1070, &mut since, tern).unseen, ["back"]);
    }
}
