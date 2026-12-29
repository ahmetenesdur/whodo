//! Before the user goes: what becomes of the agents with nobody at the computer, with its lid closed, and without the SSH
//! connection that they run in. Each way to leave has a window, and as everywhere a light is on where somebody would stop.

use super::street::{ASLEEP, Light, SHUT, TALLEST, WIDTH, awake, drawing, window};
use super::{Group, PHONE, Screen, Section, wrapped, wrapped_in};
use crate::canvas::{Canvas, Color, Parts, bold, part, wide};
use crate::lang::{lasted, percent, span, tx};
use crate::limits::together;
use crate::model::{Agent, Lid, Nap, Off, Rest, View};
use crate::text::{clip, shorten};
use crate::{clock, tf, words};

/// From how much of a limit on it may be used up before the user is back, in percent.
const NEAR: f64 = 80.0;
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

/// A computer that goes to sleep while agents work on it.
struct Sleep<'a> {
    /// Its name in a sentence.
    name: String,
    nap: Nap,
    /// Who stops then, who keeps it awake until then, at work or waiting for the user, and what else does.
    stop: Vec<&'a Agent>,
    keep: Vec<&'a Agent>,
    held: &'a [String],
}

impl Sleep<'_> {
    /// Whether nothing is in the way.
    fn is_sure(&self) -> bool {
        matches!(self.nap, Nap::After(_)) && self.keep.is_empty() && self.held.is_empty()
    }

    fn why(&self) -> String {
        match self.nap {
            _ if !self.keep.is_empty() => tf!("%s goes to sleep once these are done: %s", &self.name, names(&self.keep, 40)),
            _ if !self.held.is_empty() => tf!("only this keeps %s awake: %s", &self.name, self.held.join(", ")),
            Nap::After(minutes) => tf!("%s goes to sleep %d min after you leave", &self.name, minutes),
            Nap::Dark => tf!("%s goes to sleep once its display is off", &self.name),
            Nap::Unknown | Nap::Never => tf!("whodo cannot tell whether %s goes to sleep", &self.name),
        }
    }
}

/// What may stop everybody, whatever they do.
struct Risk {
    /// The answer to whether the user can go, if nothing is worse.
    answer: String,
    note: Note,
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
    risks: Vec<Risk>,
    /// Whether the limits of all of them are known.
    limits: bool,
}

/// Names side by side, as many as fit, and how many are left out.
fn names(agents: &[&Agent], room: i32) -> String {
    let mut out = String::new();
    for (i, a) in agents.iter().enumerate() {
        let (rest, name) = (agents.len() - i, shorten(&a.name, 40).into_owned());
        let next = if out.is_empty() { name } else { format!("{out}, {name}") };
        if !out.is_empty() && wide(&next) + if rest > 1 { 4 } else { 0 } > room {
            return format!("{out} +{rest}");
        }
        out = next;
    }
    out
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

/// The computer that whodo runs on.
fn rest_here(view: &View) -> Option<&Rest> {
    computers(view).into_iter().find(|(name, ..)| name.is_none_or(|name| name == tx("here"))).map(|(.., rest)| rest)
}

/// Whether an agent uses up the limits of this provider, as far as its model tells.
fn uses(a: &Agent, provider: &str) -> bool {
    match provider {
        "Claude" => a.tool == "claude" || a.model.contains("claude"),
        "Codex" => a.tool == "codex" || a.model.starts_with("gpt"),
        _ => !uses(a, "Claude") && !uses(a, "Codex"),
    }
}

/// The disk, the memory, the limits and the batteries of those at work.
fn risks(view: &View, at_work: &[&Agent]) -> Vec<Risk> {
    let mut risks: Vec<Risk> = vec![];
    let mut add = |answer, bad: bool, who, what| {
        let (mark, color) = if bad { ("▲", Color::Bad) } else { ("!", Color::Wait) };
        risks.push(Risk { answer, note: Note { mark, color, who, what, cut: false } });
    };
    for (notice, disk) in words::short_of(view) {
        let answer = if disk { tx("You can go, but the disk is nearly full.") } else { tx("You can go, but the memory is nearly full.") };
        add(answer.into(), false, notice.what, notice.text);
    }
    for p in view.now.limits.iter().filter(|p| at_work.iter().any(|a| uses(a, &p.name))) {
        for t in together(p).iter().filter(|t| t.used >= NEAR) {
            let name = format!("{} {}", p.name, span(t.key));
            let what = match t.resets {
                0.0 => tf!("%s used", percent(t.used)),
                at => tf!("%s used, next reset in %s", percent(t.used), lasted(((at - clock::now()) as i64).max(60))),
            };
            add(tf!("You can go, but the %s limit is near.", &name), false, tf!("%s limit", &name), what);
        }
    }
    for (name, in_words, rest) in computers(view) {
        let Some((full, left)) = rest.battery.filter(|_| at_work.iter().any(|a| a.machine.as_deref() == name)) else { continue };
        let bad = left.map_or(full < 20, |left| left < LONG);
        let answer = if bad {
            tf!("Not yet: the battery of %s will not last.", in_words)
        } else {
            tf!("You can go, but %s runs on battery.", in_words)
        };
        let what = left.map_or(percent(full as f64), |left| tf!("%s, for about %s", percent(full as f64), lasted(60 * left)));
        add(answer, bad, tf!("%s runs on battery", in_words), what);
    }
    risks
}

impl Screen {
    pub(super) fn leave_view(&mut self, c: &mut Canvas, view: &View) {
        let w = c.grid.w.min(150);
        let crew = self.crew(view);
        let (text, color) = self.may_go(view, &crew);
        let title = tx("BEFORE YOU GO");
        let mut lines: Vec<Parts> = if w < PHONE { vec![vec![bold(2, title, Color::Head)], vec![]] } else { vec![] };
        lines.extend(wrapped(2, &text, 3, w).into_iter().map(|line| vec![bold(2, line, color)]));
        if w >= PHONE && 4 + wide(&text) + wide(title) < w {
            lines[0].push(part(w - 2 - wide(title), title, Color::Dim));
        }
        // What was known some time ago is no answer.
        for way in if self.stale() { vec![] } else { self.ways(view, &crew) } {
            lines.push(vec![]);
            lines.extend(way.lines(w));
        }
        lines.push(vec![]);
        let seen = tx("whodo tells what it can see now. A crash, an update or the network can still stop anyone.");
        lines.extend(wrapped(2, seen, 3, w).into_iter().map(|line| vec![part(2, line, Color::Dim)]));
        self.page(c, lines, &[], vec![("Esc", tx("back").into())]);
    }

    fn crew<'a>(&self, view: &'a View) -> Crew<'a> {
        let agents = || view.now.agents.iter().filter(|a| !a.lost);
        let of = |section| -> Vec<&Agent> { agents().filter(|a| self.section(a) == section).collect() };
        let all: Vec<&Agent> = agents().filter(|a| a.group != Group::Idle).collect();
        let at_work: Vec<&Agent> = all.iter().copied().filter(|a| self.section(a) > Section::Maybe && !a.stuck).collect();
        let sleeps = computers(view).into_iter().filter_map(|(name, in_words, rest)| {
            let on_it = |a: &&Agent| a.machine.as_deref() == name;
            let stop: Vec<&Agent> = at_work.iter().copied().filter(|a| on_it(a) && !a.awake).collect();
            let keep = agents().filter(|a| on_it(a) && a.awake).collect();
            let sleeps = rest.nap != Nap::Never && !stop.is_empty();
            sleeps.then(|| Sleep { name: in_words.into(), nap: rest.nap, stop, keep, held: &rest.held })
        });
        Crew {
            needs: of(Section::Needs),
            maybe: of(Section::Maybe),
            stuck: self.stuck(view).into_iter().filter(|a| !a.lost).collect(),
            asks: at_work.iter().copied().filter(|a| a.may_ask == Some(true)).collect(),
            unknown: at_work.iter().copied().filter(|a| a.may_ask.is_none()).collect(),
            sleeps: sleeps.collect(),
            risks: risks(view, &at_work),
            limits: at_work.iter().all(|a| view.now.limits.iter().any(|p| uses(a, &p.name))),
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
        later.extend(crew.sleeps.iter().flat_map(|sleep| &sleep.stop).filter(|a| a.may_ask == Some(false)));
        match (&crew.needs[..], &now[..], &later[..]) {
            _ if self.stale() => (tx("Not everything is known right now.").into(), Color::Wait),
            ([a], ..) => (named(a, |name| tf!("%s needs you before you go.", name)), Color::Lamp),
            ([_, ..], ..) => (tf!("%d agents need you before you go.", crew.needs.len()), Color::Lamp),
            _ if let Some(Sleep { name, nap: Nap::After(minutes), .. }) = sleeps => {
                (tf!("Not yet: %s goes to sleep %d min after you leave.", name, *minutes), Color::Bad)
            }
            _ if let Some(risk) = crew.risks.iter().find(|risk| risk.note.color == Color::Bad) => (risk.answer.clone(), Color::Bad),
            (_, [a], _) => (named(a, |name| tf!("%s may need you before you go.", name)), Color::Wait),
            (_, [_, ..], _) => (tf!("%d agents may need you before you go.", now.len()), Color::Wait),
            _ if !Self::is_sure(view, &view.now.agents.iter().collect::<Vec<_>>()) => {
                (tx("Not everything is known right now.").into(), Color::Wait)
            }
            _ if crew.all.is_empty() => (tx("You can go. Nobody is working.").into(), Color::Plain),
            (.., [a]) => (named(a, |name| tf!("You can go, but %s may stop.", name)), Color::Wait),
            (.., [_, ..]) => (tf!("You can go, but %d agents may stop.", later.len()), Color::Wait),
            _ if let Some(risk) = crew.risks.first() => (risk.answer.clone(), Color::Wait),
            _ => match rest_here(view).map(|rest| rest.lid).filter(|_| crew.all.iter().any(|a| is_here(a))) {
                Some(Lid::Sleeps) => (tx("You can go. Leave the lid open.").into(), Color::Plain),
                Some(Lid::Stays) => (tx("You can go, and close the lid.").into(), Color::Plain),
                _ => (tx("You can go.").into(), Color::Plain),
            },
        }
    }

    fn ways(&self, view: &View, crew: &Crew) -> Vec<Way> {
        let mut ways = vec![self.walk_away(view, crew)];
        let note = |what: &str| vec![Note { mark: "", color: Color::Dim, who: String::new(), what: what.into(), cut: false }];
        let here = crew.all.iter().filter(|a| is_here(a)).count();
        let title = tx("IF YOU CLOSE THE LID");
        let connected: Vec<&Agent> = crew.all.iter().copied().filter(|a| a.over_ssh).collect();
        ways.extend(match rest_here(view).map_or(Lid::None, |rest| rest.lid) {
            _ if here == 0 => None,
            Lid::None => None,
            Lid::Sleeps => {
                let mut notes = note(tx("The computer goes to sleep. With a display and power connected it stays awake."));
                let ends: Vec<&Agent> = connected.iter().copied().filter(|a| !is_here(a)).collect();
                if !ends.is_empty() {
                    let what = tx("may lose the SSH connection").to_owned();
                    notes.push(Note { mark: "?", color: Color::Wait, who: names(&ends, 60), what, cut: false });
                }
                Some(Way { window: drawing(2, &ASLEEP), title, outcome: stops(here, crew.all.len() - here), notes })
            }
            Lid::Stays => {
                let outcome = (tx("The same as with the lid open.").into(), Color::Ok);
                let notes = note(tx("As it is now, the computer stays awake with its lid closed."));
                Some(Way { window: awake(2), title, outcome, notes })
            }
            Lid::Unknown => {
                let outcome = (tx("whodo cannot tell what happens then.").into(), Color::Wait);
                Some(Way { window: window(2, Light::Maybe), title, outcome, notes: vec![] })
            }
        });
        if !connected.is_empty() {
            let what = tx("tmux keeps agents going").to_owned();
            ways.push(Way {
                window: drawing(2, &SHUT),
                title: tx("IF THE SSH CONNECTION ENDS"),
                outcome: stops(connected.len(), crew.all.len() - connected.len()),
                notes: vec![Note { mark: "▲", color: Color::Bad, who: names(&connected, 60), what, cut: false }],
            });
        }
        ways
    }

    /// Nobody is at the computer, and everything stays as it is.
    fn walk_away(&self, view: &View, crew: &Crew) -> Way {
        let mut notes: Vec<Note> = vec![];
        let says = |a: &Agent| match () {
            () if !a.question.is_empty() => a.question.clone(),
            () if self.asks(a) => a.asks.clone(),
            () => a.doing.clone(),
        };
        for (mark, color, some) in [("▲", Color::Bad, &crew.needs), ("?", Color::Wait, &crew.maybe)] {
            // Of many the first ones; the list has the others.
            let (first, others) = some.split_at(if some.len() > 4 { 3 } else { some.len() });
            notes.extend(first.iter().map(|a| Note { mark, color, who: shorten(&a.name, 40).into(), what: says(a), cut: true }));
            if !others.is_empty() {
                notes.push(Note { mark, color, who: names(others, 60), what: String::new(), cut: false });
            }
        }
        let mut add = |mark, color, who: String, what: String| notes.push(Note { mark, color, who, what, cut: false });
        if !crew.stuck.is_empty() {
            add("!", Color::Wait, names(&crew.stuck, 60), tx("may be stuck").into());
        }
        for m in view.machines.iter().filter(|m| !m.is_empty() && !m.problem.is_empty()) {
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
            add(mark, color, names(&sleep.stop, 60), sleep.why());
        }
        if crate::sys::MAC && crew.sleeps.iter().any(|sleep| sleep.name == this()) {
            add(" ", Color::Dim, String::new(), tf!("%s in a terminal keeps it awake", "caffeinate -i"));
        }
        for (some, what) in
            [(&crew.asks, tx("may stop to ask for a permission")), (&crew.unknown, tx("may ask for a permission, whodo cannot tell"))]
        {
            if !some.is_empty() {
                add("?", Color::Wait, names(some, 60), what.into());
            }
        }
        notes.extend(crew.risks.iter().map(|risk| risk.note.clone()));

        let may_stop = |a: &Agent| {
            let some = [&crew.needs, &crew.maybe, &crew.stuck, &crew.asks, &crew.unknown];
            some.into_iter().chain(crew.sleeps.iter().map(|sleep| &sleep.stop)).any(|some| is_in(a, some))
        };
        let stop = |a: &Agent| crew.sleeps.iter().any(|sleep| sleep.is_sure() && is_in(a, &sleep.stop));
        let outcome = match (crew.all.len(), crew.all.iter().filter(|a| !may_stop(a)).count()) {
            (0, _) => (tx("Nobody is working.").into(), Color::Dim),
            (all, on) if all == on => match (all, crew.risks.is_empty()) {
                (1, true) => (tx("It goes on.").into(), Color::Ok),
                (_, true) => (tf!("All %d go on.", all), Color::Ok),
                (1, false) => (tx("It goes on, for now.").into(), Color::Wait),
                (_, false) => (tf!("All %d go on, for now.", all), Color::Wait),
            },
            (all, 0) if crew.all.iter().all(|a| stop(a)) => stops(all, 0),
            (1, _) => (tx("It may not go on without you.").into(), Color::Wait),
            (all, 0) => (tf!("Of %d agents, none is sure to go on.", all), Color::Wait),
            (all, on) => (tf!("Of %d agents, %d go on without you.", all, on), Color::Wait),
        };
        let light = match () {
            () if notes.iter().any(|note| note.color == Color::Bad) => Light::On,
            () if notes.is_empty() => Light::Eyes,
            () => Light::Maybe,
        };
        // What is well, as far as there is room beside the window.
        let near = crew.risks.iter().any(|risk| risk.note.mark == "!");
        let well = [
            (crew.needs.is_empty() && crew.maybe.is_empty() && crew.stuck.is_empty(), tx("nobody waits for you now").to_owned()),
            (crew.asks.is_empty() && crew.unknown.is_empty(), tx("none of them asks for permissions").to_owned()),
            (crew.sleeps.is_empty(), stays_awake(view)),
            (crew.limits && !near, tx("no usage limit is near").to_owned()),
        ];
        let sure = !crew.all.is_empty() && Self::is_sure(view, &view.now.agents.iter().collect::<Vec<_>>());
        let room = (TALLEST as usize - 2).saturating_sub(notes.len());
        let well = well.into_iter().filter(|(is_well, _)| *is_well && sure).take(room);
        notes.extend(well.map(|(_, what)| Note { mark: "✓", color: Color::Ok, who: String::new(), what, cut: false }));
        Way { window: window(2, light), title: tx("IF YOU WALK AWAY"), outcome, notes }
    }
}

/// Why no computer goes to sleep while agents work on it.
fn stays_awake(view: &View) -> String {
    match rest_here(view).map(|rest| rest.nap) {
        _ if !view.machines.is_empty() => tx("their computers stay awake as long as they work").into(),
        Some(Nap::Never) => tf!("%s does not go to sleep by itself", this()),
        _ => tf!("they keep %s awake as long as they work", this()),
    }
}

/// So many stop, and so many others do not.
fn stops(ended: usize, others: usize) -> (String, Color) {
    let text = match (ended, others) {
        (1, 0) => tx("It stops.").into(),
        (all, 0) => tf!("All %d stop.", all),
        (some, others) => tf!("%d stop, %d go on.", some, others),
    };
    (text, Color::Bad)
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
            let who = wrapped_in(at, &self.who, 2, w).into_iter().map(|line| vec![bold(at, line, Color::Plain)]);
            who.chain(wrapped_in(at, &self.what, 3, w).into_iter().map(|line| vec![part(at, line, Color::Dim)])).collect()
        };
        if let Some(first) = lines.first_mut() {
            first.insert(0, bold(x, self.mark, self.color));
        }
        lines
    }
}

impl Way {
    /// The window, and beside it what it is about; on a phone the notes stand below.
    fn lines(self, w: i32) -> Vec<Parts> {
        let x = 4 + WIDTH;
        let says = [(self.title, Color::Plain), (self.outcome.0.as_str(), self.outcome.1)];
        let lines = |(text, color)| wrapped_in(x, text, 3, w).into_iter().map(move |line| vec![bold(x, line, color)]);
        let mut side: Vec<Parts> = says.into_iter().flat_map(lines).collect();
        let phone = w < PHONE;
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
