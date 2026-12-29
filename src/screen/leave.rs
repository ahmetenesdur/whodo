//! Before the user goes: what becomes of the agents with nobody at the computer, with its lid closed, and without the SSH
//! connection that they run in. Each way to leave has a window, and as everywhere a light is on where somebody would stop.

use super::street::{ASLEEP, Light, PROMPT, TALLEST, WIDTH, awake, drawing, window};
use super::{Group, PHONE, Screen, Section, wrapped, wrapped_in};
use crate::canvas::{Canvas, Color, Part, Parts, bold, part, wide};
use crate::lang::{lasted, percent, span, tx};
use crate::limits::together;
use crate::model::{Agent, Awake, Lid, MachineLook, Nap, Off, Rest, View};
use crate::text::{clip, shorten, titled};
use crate::{clock, tf, words};

/// From how much of a limit on it may be used up before the user is back, in percent: one of hours, and one of days.
const NEAR: (f64, f64) = (80.0, 95.0);
/// Minutes that a battery should last.
const LONG: i64 = 60;

/// Who may stop, and why.
#[derive(Clone)]
struct Note {
    mark: &'static str,
    color: Color,
    who: String,
    what: String,
    /// It is what the agent says: that can be long, and its details have all of it.
    cut: bool,
}

/// A way to leave, and what comes of it.
struct Way {
    window: [Parts; TALLEST as usize],
    title: &'static str,
    outcome: (String, Color),
    notes: Vec<Note>,
}

/// A computer that goes to sleep while agents work on it, or over an SSH connection that may come from it.
struct Sleep<'a> {
    /// Its name in a sentence.
    name: String,
    nap: Nap,
    /// Who stops then, and who keeps it awake until then.
    stop: Vec<&'a Agent>,
    keep: Vec<&'a Agent>,
    /// Some of those that stop keep it awake with gaps.
    barely: bool,
    /// What else keeps it awake, also agents that are not at work, for as long as they like.
    held: Vec<String>,
    /// Those that stop are on another computer.
    connected: bool,
}

impl Sleep<'_> {
    /// Whether nothing is in the way.
    fn is_sure(&self) -> bool {
        matches!(self.nap, Nap::After(_)) && self.keep.is_empty() && self.held.is_empty() && !self.barely && !self.connected
    }

    fn why(&self) -> String {
        match (self.nap, &self.keep[..]) {
            (Nap::Unknown, _) => tf!("whodo cannot tell whether %s goes to sleep", &self.name),
            _ if !self.held.is_empty() => {
                let all = of(&self.keep).chain(self.held.iter().map(String::as_str));
                tf!("only this keeps %s awake: %s", &self.name, names(all, 60))
            }
            (_, [a]) => tf!("%s goes to sleep once %s is done", &self.name, &*shorten(&a.name, 40)),
            (_, [_, ..]) => tf!("%s goes to sleep once the other %d are done", &self.name, self.keep.len()),
            _ if self.barely => {
                tf!("Claude Code keeps %s awake with a gap every 4 min, in which it can fall asleep once its display is off", &self.name)
            }
            (Nap::Dark, _) => tf!("%s stays awake only while its display is on, and locking it may turn that off", &self.name),
            _ => tf!("nothing keeps %s awake", &self.name),
        }
    }
}

/// What may stop an agent whatever it does.
struct Risk<'a> {
    /// The answer to whether the user can go, if nothing is worse.
    answer: (String, Color),
    note: Note,
    /// Who stops soon because of it.
    stop: Vec<&'a Agent>,
    /// Whether it is a usage limit.
    limit: bool,
}

/// Everybody who has something to do, and what may hold them up.
struct Crew<'a> {
    all: Vec<&'a Agent>,
    needs: Vec<&'a Agent>,
    /// Those that may wait for the user already, also if they have finished, with a question.
    maybe: Vec<&'a Agent>,
    stuck: Vec<&'a Agent>,
    /// Those that may stop to ask for a permission, and those of which nobody knows.
    asks: Vec<&'a Agent>,
    unknown: Vec<&'a Agent>,
    sleeps: Vec<Sleep<'a>>,
    risks: Vec<Risk<'a>>,
    /// How many are at work, and whether the limits of all of them are known.
    at_work: usize,
    limits: bool,
    /// The computers that cannot be reached, and whether everything is known about the others.
    away: Vec<&'a MachineLook>,
    sure: bool,
}

/// Names side by side, as many as fit, and how many are left out.
fn names<'a>(all: impl IntoIterator<Item = &'a str>, room: i32) -> String {
    let all: Vec<_> = all.into_iter().map(|name| shorten(name, 40)).collect();
    let mut out = String::new();
    for (i, name) in all.iter().enumerate() {
        let rest = all.len() - i;
        let next = if out.is_empty() { name.to_string() } else { format!("{out}, {name}") };
        if !out.is_empty() && wide(&next) + if rest > 1 { 4 } else { 0 } > room {
            return format!("{out} +{rest}");
        }
        out = next;
    }
    out
}

fn of<'a>(agents: &'a [&'a Agent]) -> impl Iterator<Item = &'a str> {
    agents.iter().map(|a| a.name.as_str())
}

fn is_in(a: &Agent, some: &[&Agent]) -> bool {
    some.iter().any(|b| std::ptr::eq(a, *b))
}

fn is_here(a: &Agent) -> bool {
    a.machine.as_deref().is_none_or(|name| name == tx("here"))
}

/// This computer in a sentence.
fn this() -> &'static str {
    if crate::sys::MAC { tx("this Mac") } else { tx("this computer") }
}

/// The computers that can be seen: the name that the agents have for it, the one in a sentence, and what may stop it.
fn computers(view: &View) -> Vec<(Option<&str>, &str, &Rest)> {
    if view.machines.is_empty() {
        return vec![(None, this(), &view.now.rest)];
    }
    let seen = view.machines.iter().filter_map(|m| Some((m.name.as_str(), &m.look.as_ref()?.rest)));
    seen.map(|(name, rest)| (Some(name), if name == tx("here") { this() } else { name }, rest)).collect()
}

fn with_problem(view: &View) -> impl Iterator<Item = &MachineLook> {
    view.machines.iter().filter(|m| !m.is_empty() && !m.problem.is_empty())
}

/// The computer that whodo runs on.
fn rest_here(view: &View) -> Option<&Rest> {
    computers(view).into_iter().find(|(name, ..)| name.is_none_or(|name| name == tx("here"))).map(|(.., rest)| rest)
}

/// Whether an agent uses up a limit of this provider, or the one for some of its models.
fn uses(a: &Agent, provider: &str, tier: &str) -> bool {
    a.limited_by == provider && (tier.is_empty() || a.model.to_lowercase().contains(&tier.to_lowercase()))
}

/// The disk, the memory, the limits and the batteries of those at work.
fn risks<'a>(view: &View, all: &[&'a Agent], at_work: &[&'a Agent]) -> Vec<Risk<'a>> {
    let note = |mark, color, who, what| Note { mark, color, who, what, cut: false };
    let mut risks: Vec<Risk> = vec![];
    for (notice, place, disk) in words::short_of(view) {
        if !at_work.iter().any(|a| place.is_empty() || a.at_machine() == place) {
            continue;
        }
        let answer = if disk { tx("You can go, but the disk is nearly full.") } else { tx("You can go, but the memory is nearly full.") };
        let note = note("!", Color::Wait, notice.what, notice.text);
        risks.push(Risk { answer: (answer.into(), Color::Wait), note, stop: vec![], limit: false });
    }
    for p in &view.now.limits {
        for t in together(p) {
            let who: Vec<&Agent> = all.iter().copied().filter(|a| uses(a, &p.name, &t.tier)).collect();
            // omp goes on with another account; of the others nobody knows which one they use.
            let used = if who.iter().all(|a| a.tool == "omp") { t.used } else { t.most };
            if who.is_empty() || used < if t.key < 86400 { NEAR.0 } else { NEAR.1 } {
                continue;
            }
            let tier = if t.tier.is_empty() { String::new() } else { format!(" {}", titled(&t.tier)) };
            let name = format!("{}{tier} {}", p.name, span(t.key));
            let reset = lasted(((t.resets - clock::now()) as i64).max(60));
            let limit = tf!("%s limit", &name);
            risks.push(if used > 99.0 {
                let what = if t.resets == 0.0 { tx("used up").into() } else { tf!("used up, next reset in %s", reset) };
                let answer = (tf!("You can go, but the %s limit is used up.", &name), Color::Wait);
                Risk { answer, note: note("▲", Color::Bad, limit, what), stop: who, limit: true }
            } else {
                let used = percent(used);
                let what = if t.resets == 0.0 { tf!("%s used", used) } else { tf!("%s used, next reset in %s", used, reset) };
                let answer = (tf!("You can go, but the %s limit is near.", &name), Color::Wait);
                Risk { answer, note: note("!", Color::Wait, limit, what), stop: vec![], limit: true }
            });
        }
    }
    for (name, in_words, rest) in computers(view) {
        // Those that run on it, or over a connection that may come from it.
        let is_here = name.is_none_or(|name| name == tx("here"));
        let who: Vec<&Agent> = at_work.iter().copied().filter(|a| a.machine.as_deref() == name || is_here && a.over_ssh).collect();
        let Some((full, left)) = rest.battery.filter(|_| !who.is_empty()) else { continue };
        let runs = tf!("%s runs on battery", in_words);
        let what = left.map_or(percent(full as f64), |left| tf!("%s, for about %s", percent(full as f64), lasted(60 * left)));
        risks.push(if left.map_or(full < 20, |left| left < LONG) {
            let answer = (tf!("Not yet: the battery of %s will not last.", in_words), Color::Bad);
            Risk { answer, note: note("▲", Color::Bad, runs, what), stop: who, limit: false }
        } else {
            let answer = (tf!("You can go, but %s runs on battery.", in_words), Color::Wait);
            Risk { answer, note: note("!", Color::Wait, runs, what), stop: vec![], limit: false }
        });
    }
    risks
}

/// Done, though something of it goes on.
fn is_over(a: &Agent) -> bool {
    a.group == Group::Idle && a.subagents.is_empty()
}

impl Crew<'_> {
    /// Whether all of them sleep for sure once the user is gone.
    fn all_asleep(&self) -> bool {
        self.all.iter().all(|a| self.sleeps.iter().any(|sleep| sleep.is_sure() && is_in(a, &sleep.stop)))
    }

    /// Whether something may stop this one, or has done so already.
    fn may_stop(&self, a: &Agent) -> bool {
        let some = [&self.needs, &self.maybe, &self.stuck, &self.asks, &self.unknown];
        let later = self.sleeps.iter().map(|sleep| &sleep.stop).chain(self.risks.iter().map(|risk| &risk.stop));
        some.into_iter().chain(later).any(|some| is_in(a, some))
    }
}

impl Screen {
    pub(super) fn leave_view(&mut self, c: &mut Canvas, view: &View) {
        let w = c.grid.w.min(150);
        let crew = self.crew(view);
        let (text, color) = self.may_go(view, &crew);
        let title = tx("BEFORE YOU GO");
        let mut lines: Vec<Parts> = if w < PHONE { vec![vec![bold(2, title, Color::Head)], vec![]] } else { vec![] };
        lines.extend(wrapped(2, &text, usize::MAX, w).into_iter().map(|line| vec![bold(2, line, color)]));
        if w >= PHONE && 4 + wide(&text) + wide(title) < w {
            lines[0].push(part(w - 2 - wide(title), title, Color::Dim));
        }
        // What was known some time ago is no answer. With room for it, two ways stand side by side.
        let mut ways = if self.stale() { vec![] } else { self.ways(view, &crew) }.into_iter();
        let half = if w >= 130 { w / 2 } else { w };
        while let Some(way) = ways.next() {
            let mut left = way.lines(half, w < PHONE);
            let right = if half < w { ways.next().map_or(vec![], |way| way.lines(half, w < PHONE)) } else { vec![] };
            left.resize(left.len().max(right.len()), vec![]);
            for (line, more) in left.iter_mut().zip(right) {
                line.extend(more.into_iter().map(|p| Part { x: p.x + half, ..p }));
            }
            lines.push(vec![]);
            lines.extend(left);
        }
        lines.push(vec![]);
        let seen = tx(
            "This is what whodo sees now. An agent can still end with a question, and a crash, an update or a lost network can stop it.",
        );
        lines.extend(wrapped(2, seen, usize::MAX, w).into_iter().map(|line| vec![part(2, line, Color::Dim)]));
        self.page(c, lines, &[], vec![("Esc", tx("back").into())]);
    }

    fn crew<'a>(&self, view: &'a View) -> Crew<'a> {
        let agents = || view.now.agents.iter().filter(|a| !a.lost);
        let of = |section| -> Vec<&Agent> { agents().filter(|a| self.section(a) == section).collect() };
        // One that is done may have left something at work, which asks for nothing.
        let goes_on = |a: &&Agent| a.group != Group::Idle || !a.subagents.is_empty() || a.doing == tx("Done, but a job is still running");
        let all: Vec<&Agent> = agents().filter(goes_on).collect();
        let at_work: Vec<&Agent> = all.iter().copied().filter(|a| self.section(a) > Section::Maybe && !a.stuck).collect();
        // Whoever needs the user stops anyway; one that may do so has to go on once the user has looked at it.
        let goes = |a: &Agent| self.section(a) != Section::Needs;
        let mut sleeps = vec![];
        for (name, in_words, rest) in computers(view).into_iter().filter(|(.., rest)| !matches!(rest.nap, Nap::Never | Nap::Kept)) {
            let on_it = |a: &&Agent| a.machine.as_deref() == name;
            let (keep, stop): (Vec<&Agent>, Vec<&Agent>) =
                all.iter().copied().filter(|a| on_it(a) && goes(a)).partition(|a| a.awake == Awake::Yes);
            let barely = stop.iter().any(|a| a.awake == Awake::Barely);
            let others = agents().filter(|a| on_it(a) && a.awake == Awake::Yes && !is_in(a, &keep)).map(|a| a.name.clone());
            let held: Vec<String> = others.chain(rest.held.iter().cloned()).collect();
            let is_here = name.is_none_or(|name| name == tx("here"));
            let far = all.iter().copied().filter(|a| is_here && a.over_ssh && !on_it(a) && goes(a)).collect();
            for (stop, connected) in [(stop, false), (far, true)] {
                if !stop.is_empty() {
                    let (name, keep, held) = (in_words.to_owned(), keep.clone(), held.clone());
                    sleeps.push(Sleep { name, nap: rest.nap, stop, keep, barely, held, connected });
                }
            }
        }
        // What runs here in a connection from elsewhere ends with the computer there, and nothing may be known about this one.
        let stop: Vec<&Agent> =
            all.iter().copied().filter(|a| a.over_ssh && goes(a) && (is_here(a) || rest_here(view).is_none())).collect();
        if !stop.is_empty() {
            let name = tx("the computer you connect from").to_owned();
            sleeps.push(Sleep { name, nap: Nap::Unknown, stop, keep: vec![], barely: false, held: vec![], connected: true });
        }
        // This computer is not away, and one that is being asked right now may answer any moment.
        let odd: Vec<&MachineLook> = with_problem(view).collect();
        let is_near = |m: &MachineLook| m.name == tx("here") || m.problem == tx("connecting…");
        Crew {
            needs: of(Section::Needs),
            maybe: of(Section::Maybe),
            stuck: self.stuck(view).into_iter().filter(|a| !a.lost && self.section(a) > Section::Maybe).collect(),
            asks: at_work.iter().copied().filter(|a| a.may_ask == Some(true) && !is_over(a)).collect(),
            unknown: at_work.iter().copied().filter(|a| a.may_ask.is_none() && !is_over(a)).collect(),
            sleeps,
            risks: risks(view, &all, &at_work),
            at_work: at_work.len(),
            limits: all.iter().all(|a| view.now.limits.iter().any(|p| uses(a, &p.name, ""))),
            sure: view.computers().iter().all(|(s, _)| s.mute.is_empty() && s.off != Off::Broken) && !odd.iter().any(|m| is_near(m)),
            away: odd.into_iter().filter(|m| !is_near(m)).collect(),
            all,
        }
    }

    /// The answer in one sentence.
    fn may_go(&self, view: &View, crew: &Crew) -> (String, Color) {
        let named = |a: &Agent, text: fn(&str) -> String| text(&shorten(&a.name, 40));
        let sleeps = crew.sleeps.iter().find(|sleep| sleep.is_sure());
        // Those that may wait already, and those that may stop later.
        let now = [&crew.maybe[..], &crew.stuck].concat();
        let mut later = [&crew.asks[..], &crew.unknown].concat();
        for a in crew.sleeps.iter().flat_map(|sleep| &sleep.stop) {
            if !is_in(a, &later) {
                later.push(a);
            }
        }
        // What weighs most comes first.
        if self.stale() {
            return (tx("Not everything is known right now.").into(), Color::Wait);
        }
        match &crew.needs[..] {
            [] => {}
            [a] => return (named(a, |name| tf!("%s needs you before you go.", name)), Color::Lamp),
            some => return (tf!("%d agents need you before you go.", some.len()), Color::Lamp),
        }
        // Somebody may have left another computer long ago, and a locked one may be faster.
        if let Some(Sleep { name, nap: Nap::After(minutes), .. }) = sleeps {
            return (tf!("Not yet: %s goes to sleep within %d min.", name, *minutes), Color::Bad);
        }
        if let Some(risk) = crew.risks.iter().find(|risk| risk.answer.1 == Color::Bad) {
            return risk.answer.clone();
        }
        match &now[..] {
            [] => {}
            [a] => return (named(a, |name| tf!("%s may need you before you go.", name)), Color::Wait),
            some => return (tf!("%d agents may need you before you go.", some.len()), Color::Wait),
        }
        if !crew.sure {
            return (tx("Not everything is known right now.").into(), Color::Wait);
        }
        if let Some(risk) = crew.risks.iter().find(|risk| !risk.stop.is_empty()) {
            return risk.answer.clone();
        }
        match &later[..] {
            [] => {}
            [a] => return (named(a, |name| tf!("You can go, but %s may stop.", name)), Color::Wait),
            some => return (tf!("You can go, but %d agents may stop.", some.len()), Color::Wait),
        }
        match &crew.away[..] {
            [] => {}
            [m] => return (tf!("You can go, but %s cannot be reached.", &m.name), Color::Wait),
            some => return (tf!("You can go, but %d computers cannot be reached.", some.len()), Color::Wait),
        }
        if crew.all.is_empty() {
            return (tx("You can go. Nobody is working.").into(), Color::Ok);
        }
        if let Some(risk) = crew.risks.first() {
            return risk.answer.clone();
        }
        match rest_here(view).map(|rest| rest.lid).filter(|_| crew.all.iter().any(|a| is_here(a) || a.over_ssh)) {
            Some(Lid::Sleeps) => (tx("You can go. Leave the lid open.").into(), Color::Ok),
            Some(Lid::Stays) => (tx("You can go, and close the lid.").into(), Color::Ok),
            _ => (tx("You can go.").into(), Color::Ok),
        }
    }

    fn ways(&self, view: &View, crew: &Crew) -> Vec<Way> {
        let mut ways = vec![self.walk_away(view, crew)];
        let goes_on = |some: &[&Agent]| crew.all.iter().filter(|a| !is_in(a, some) && !crew.may_stop(a)).count();
        let note = |what: &str| vec![Note { mark: "", color: Color::Dim, who: String::new(), what: what.into(), cut: false }];
        let here = crew.all.iter().filter(|a| is_here(a)).count();
        let title = tx("IF YOU CLOSE THE LID");
        let connected: Vec<&Agent> = crew.all.iter().copied().filter(|a| a.over_ssh).collect();
        let ends: Vec<&Agent> = connected.iter().copied().filter(|a| !is_here(a)).collect();
        ways.extend(match rest_here(view).map_or(Lid::None, |rest| rest.lid) {
            _ if here + ends.len() == 0 => None,
            Lid::None => None,
            Lid::Sleeps => {
                let why = if crate::sys::MAC {
                    tx("It sleeps when you close it, unless a display and power are connected.")
                } else {
                    tx("As it is set now, it sleeps when you close it.")
                };
                let mut notes = note(why);
                if !ends.is_empty() {
                    let what = tx("may lose the SSH connection").to_owned();
                    notes.push(Note { mark: "?", color: Color::Wait, who: names(of(&ends), 60), what, cut: false });
                }
                let there: Vec<&Agent> = crew.all.iter().copied().filter(|a| is_here(a) || is_in(a, &ends)).collect();
                let outcome = (pauses(here, ends.len(), goes_on(&there), crew.all.len()), Color::Wait);
                Some(Way { window: drawing(2, &ASLEEP), title, outcome, notes })
            }
            Lid::Stays => {
                let color = ways[0].outcome.1;
                let window = if color == Color::Ok { awake(2) } else { ways[0].window.clone() };
                let notes = note(tx("As it is now, it stays awake with its lid closed."));
                Some(Way { window, title, outcome: (tx("The same as with the lid open.").into(), color), notes })
            }
            Lid::Unknown => {
                let outcome = (tx("whodo cannot tell what happens then.").into(), Color::Wait);
                Some(Way { window: window(2, Light::Maybe), title, outcome, notes: vec![] })
            }
        });
        if !connected.is_empty() {
            let what = tx("would go on in tmux").to_owned();
            ways.push(Way {
                window: drawing(2, &PROMPT),
                title: tx("IF THE SSH CONNECTION ENDS"),
                outcome: (stops(connected.len(), goes_on(&connected), crew.all.len()), Color::Bad),
                notes: vec![Note { mark: "▲", color: Color::Bad, who: names(of(&connected), 60), what, cut: false }],
            });
        }
        ways
    }

    /// Nobody is at the computer, and everything stays as it is.
    fn walk_away(&self, view: &View, crew: &Crew) -> Way {
        let mut notes: Vec<Note> = vec![];
        let says = |a: &Agent| match () {
            () if !a.question.is_empty() => format!("{}: {}", a.doing, a.question),
            () if self.asks(a) => tf!("has finished and asks: %s", &a.asks),
            () => a.doing.clone(),
        };
        for (mark, color, some) in [("▲", Color::Bad, &crew.needs), ("?", Color::Wait, &crew.maybe)] {
            // Of many the first ones; the list has the others.
            let (first, others) = some.split_at(if some.len() > 4 { 3 } else { some.len() });
            notes.extend(first.iter().map(|a| Note { mark, color, who: shorten(&a.name, 40).into(), what: says(a), cut: true }));
            if !others.is_empty() {
                notes.push(Note { mark, color, who: names(of(others), 60), what: String::new(), cut: false });
            }
        }
        let mut add = |mark, color, who: String, what: String| notes.push(Note { mark, color, who, what, cut: false });
        if !crew.stuck.is_empty() {
            add("!", Color::Wait, names(of(&crew.stuck), 60), tx("may be stuck").into());
        }
        for m in with_problem(view) {
            add("?", Color::Wait, m.name.clone(), m.problem.clone());
        }
        for (s, place) in view.computers() {
            s.mute.iter().for_each(|name| add("?", Color::Wait, tf!("%s does not tell its state", name) + &place, String::new()));
            if s.off == Off::Broken {
                add("?", Color::Wait, tx("Paseo is not responding").to_owned() + &place, String::new());
            }
        }
        for sleep in &crew.sleeps {
            let (mark, color) = if sleep.is_sure() { ("▲", Color::Bad) } else { ("?", Color::Wait) };
            let why = if sleep.connected { tf!("may lose the SSH connection: %s", sleep.why()) } else { sleep.why() };
            match sleep.stop.len() < crew.all.len() || sleep.connected {
                true => add(mark, color, names(of(&sleep.stop), 60), why),
                false if sleep.is_sure() => add(mark, color, why, String::new()),
                false => add(mark, color, String::new(), why), // it is about everybody
            }
        }
        if crate::sys::MAC && crew.sleeps.iter().any(|sleep| sleep.name == this()) {
            add(" ", Color::Dim, String::new(), tf!("%s in a terminal keeps it awake", "caffeinate -i"));
        }
        for (some, what) in
            [(&crew.asks, tx("may stop to ask for a permission")), (&crew.unknown, tx("may ask for a permission, whodo cannot tell"))]
        {
            if !some.is_empty() {
                add("?", Color::Wait, names(of(some), 60), what.into());
            }
        }
        notes.extend(crew.risks.iter().map(|risk| risk.note.clone()));

        let sure = crew.sure && crew.away.is_empty();
        let fine = sure && crew.risks.is_empty();
        let outcome = match (crew.all.len(), crew.all.iter().filter(|a| !crew.may_stop(a)).count()) {
            (0, _) if !sure => (tx("whodo cannot tell what happens then.").into(), Color::Wait),
            (0, _) => (tx("Nobody is working.").into(), Color::Dim),
            (1, 1) if fine => (tx("Your agent keeps working.").into(), Color::Ok),
            (1, 1) => (tx("Your agent keeps working, for now.").into(), Color::Wait),
            (all, on) if all == on && fine => (tf!("All %d keep working.", all), Color::Ok),
            (all, on) if all == on => (tf!("All %d keep working, for now.", all), Color::Wait),
            (1, _) if crew.all_asleep() => (tx("Your agent pauses until you are back.").into(), Color::Bad),
            (all, 0) if crew.all_asleep() => (tf!("All %d pause until you are back.", all), Color::Bad),
            (1, _) => (tx("Your agent may stop without you.").into(), Color::Wait),
            (all, 0) => (tf!("Of %d agents, none is sure to keep working.", all), Color::Wait),
            (all, on) if fine => (tf!("Of %d agents, %d will keep working without you.", all, on), Color::Wait),
            (all, on) => (tf!("Of %d agents, %d will keep working, for now.", all, on), Color::Wait),
        };
        let light = match () {
            () if notes.iter().any(|note| note.color == Color::Bad) => Light::On,
            () if notes.is_empty() => Light::Eyes,
            () => Light::Maybe,
        };
        // What was looked at and is well, and what cannot be looked at.
        if !crew.all.is_empty() && sure {
            let mut well = |is_well: bool, what: String| {
                if is_well {
                    notes.push(Note { mark: "✓", color: Color::Ok, who: String::new(), what, cut: false });
                }
            };
            well(crew.needs.is_empty() && crew.maybe.is_empty() && crew.stuck.is_empty(), tx("no agent waits for you").into());
            let any = crew.at_work > 0;
            well(any && crew.all.iter().all(|a| a.may_ask == Some(false)), tx("no agent is set to ask for permissions").into());
            well(any && crew.sleeps.is_empty(), stays_awake(view));
            let near = crew.risks.iter().any(|risk| risk.limit);
            well(any && crew.limits && !near, tx("no usage limit is near").into());
            if !crew.limits {
                notes.push(Note {
                    mark: "–",
                    color: Color::Dim,
                    who: String::new(),
                    what: tx("usage limits are not known").into(),
                    cut: false,
                });
            }
        }
        Way { window: window(2, light), title: tx("IF YOU WALK AWAY"), outcome, notes }
    }
}

/// Why no computer goes to sleep while agents work on it.
fn stays_awake(view: &View) -> String {
    match rest_here(view).map(|rest| rest.nap) {
        _ if !view.machines.is_empty() => tx("their computers stay awake as long as they work").into(),
        Some(Nap::Never) => tf!("%s does not go to sleep by itself", this()),
        Some(Nap::Kept) => tf!("%s keeps %s awake", if crate::sys::MAC { "caffeinate" } else { "systemd-inhibit" }, this()),
        _ => tf!("they keep %s awake as long as they work", this()),
    }
}

/// So many agents of `all` are on a computer that sleeps until it is opened, so many others may stop, and so many keep working.
fn pauses(here: usize, may: usize, others: usize, all: usize) -> String {
    match (here, may, others) {
        (1, ..) if all == 1 => tx("Your agent pauses until you open it.").into(),
        (_, 1, _) if all == 1 => tx("Your agent may stop.").into(),
        (here, ..) if here == all => tf!("All %d pause until you open it.", all),
        (_, may, _) if may == all => tf!("All %d may stop.", all),
        (0, may, 0) => tf!("%d of %d may stop.", may, all),
        (0, may, others) => tf!("%d may stop, %d will keep working.", may, others),
        (here, 0, 0) => tf!("%d of %d will pause.", here, all),
        (here, 0, others) => tf!("%d will pause, %d will keep working.", here, others),
        (here, may, 0) => tf!("%d will pause, %d may stop.", here, may),
        (here, may, others) => tf!("%d will pause, %d may stop, %d will keep working.", here, may, others),
    }
}

/// So many of `all` end with their connection, and so many keep working.
fn stops(ended: usize, others: usize, all: usize) -> String {
    match (ended, others) {
        (1, _) if all == 1 => tx("Your agent stops.").into(),
        (ended, _) if ended == all => tf!("All %d stop.", all),
        (ended, 0) => tf!("%d of %d will stop.", ended, all),
        (ended, others) => tf!("%d will stop, %d will keep working.", ended, others),
    }
}

impl Note {
    /// Who and what in one line, where that says enough, from column x.
    fn lines(self, x: i32, w: i32) -> Vec<Parts> {
        let at = if self.mark.is_empty() { x } else { x + 2 };
        let after = if self.who.is_empty() { at } else { at + wide(&self.who) + 2 };
        let room = w - 2 - after;
        let mut lines: Vec<Parts> = if !self.who.is_empty() && (wide(&self.what) <= room || self.cut && room >= 30) {
            vec![vec![bold(at, self.who, Color::Plain), part(after, clip(&self.what, room.max(1) as usize), Color::Dim)]]
        } else {
            let who = wrapped_in(at, &self.who, usize::MAX, w).into_iter().map(|line| vec![bold(at, line, Color::Plain)]);
            let what = wrapped_in(at, &self.what, if self.cut { 3 } else { usize::MAX }, w);
            who.chain(what.into_iter().map(|line| vec![part(at, line, Color::Dim)])).collect()
        };
        if let Some(first) = lines.first_mut() {
            first.insert(0, bold(x, self.mark, self.color));
        }
        lines
    }
}

impl Way {
    /// The window, and beside it what it is about; on a phone the notes stand below.
    fn lines(self, w: i32, phone: bool) -> Vec<Parts> {
        let x = 4 + WIDTH;
        let says = [(self.title, Color::Plain), (self.outcome.0.as_str(), self.outcome.1)];
        let lines = |(text, color)| wrapped_in(x, text, usize::MAX, w).into_iter().map(move |line| vec![bold(x, line, color)]);
        let mut side: Vec<Parts> = says.into_iter().flat_map(lines).collect();
        let notes: Vec<Parts> = self.notes.into_iter().flat_map(|note| note.lines(if phone { 2 } else { x }, w)).collect();
        let below = if phone {
            notes
        } else {
            side.extend(notes);
            vec![]
        };
        let high = side.len().max(self.window.len());
        let pad = |lines: Vec<Parts>| lines.into_iter().chain(std::iter::repeat(vec![]));
        let both = pad(self.window.into()).zip(pad(side)).take(high).map(|(window, beside)| [window, beside].concat());
        both.chain(below).collect()
    }
}
