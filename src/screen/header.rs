//! The first line of the screen, and what is told about the computers and the subscriptions.

use std::sync::Arc;

use super::street::About;
use super::{EVERY, Hit, Key, PHONE, Row, Screen, Section, TALL, wrapped};
use crate::canvas::{Canvas, Color, Part, Parts, Style, alarm, bold, curve, heading, part, trail, wide};
use crate::lang::{lasted, money, percent, span, tx};
use crate::limits::together;
use crate::model::{MachineLook, Off, Problem, Provider, Snapshot, Trouble, View, sum};
use crate::text::{clip, shorten, titled};
use crate::words::{last_seen, out_of_sight, was_there};
use crate::{clock, tf};

/// From here on a computer is busy.
const BUSY: f64 = 60.0;

/// How busy a computer is, in a word.
fn busy(cpu: f64) -> (&'static str, Color) {
    match cpu {
        c if c >= 85.0 => (tx("very busy"), Color::Bad),
        c if c >= BUSY => (tx("busy"), Color::Wait),
        _ => (tx("calm"), Color::Ok),
    }
}

fn memory_color(used: i64, fine: Color) -> Color {
    alarm(used as f64, 70.5, 85.5, fine)
}

/// What omp has cost today; nothing without omp, for the others do not tell that.
fn today(s: &Snapshot, label: &str) -> Parts {
    let cost = if s.today.is_none() { "…".into() } else { money(s.today) }; // still counting
    if s.omp { piece(label, cost, Color::Plain) } else { vec![] }
}

/// The same for several computers.
fn sum_of(view: &View) -> Option<Parts> {
    Some(today(&view.now, tx("omp today, total"))).filter(|sum| !view.machines.is_empty() && !sum.is_empty())
}

impl Screen {
    /// Whether the computer of a row is busy.
    pub(super) fn is_slow(&self, row: Row) -> bool {
        let Some(view) = &self.view else { return false };
        let machine = view.machines.iter().find(|m| m.name == row.machine());
        machine.map_or(Some(view.now.cpu), |m| m.look.as_ref().map(|s| s.cpu)).is_some_and(|cpu| cpu >= BUSY)
    }

    /// Who needs the user, and how many do what.
    pub(super) fn first_line(&self, c: &mut Canvas, view: &View, w: i32) {
        let s = &view.now;
        if self.stale() {
            // The agents are still listed, but nobody knows how they are now.
            let (text, color) = match self.error {
                Some(Trouble::Closed) => (tf!("Paseo is not running. Data from %s", &s.time), Color::Wait),
                Some(_) => (tf!("! Paseo is not responding. Data from %s", &s.time), Color::Bad),
                None => (tf!("! No response. Data: %s", &s.time), Color::Bad), // whodo was asleep, or something else takes its time
            };
            return c.put_bold(0, 2, &text, color);
        }
        let broken = format!("! {}", tx("Paseo is not responding"));
        let time = if w < 100 { crate::text::first(&s.time, 5) } else { &s.time }; // the seconds leave room for what counts
        let (text, color) = if s.off == Off::Broken { (broken.as_str(), Color::Bad) } else { (time, Color::Dim) };
        // Who it is matters more than how many others there are.
        let end = w - 6 - wide(text);
        let mut says = self.verdict(view, end);
        if says.about == About::Nobody {
            // How many do what matters more than the name of the cat.
            let counts: i32 = self.states(view, says.about).iter().map(|(text, ..)| wide(text) + 3).sum();
            says.text = self.all_dark(view, end - 2 - counts);
        }
        if 4 + wide(&says.text) + wide(text) <= w - 2 {
            c.put_right(0, w - 2, text, color);
        }
        c.put_bold(0, 2, &says.text, says.color);
        self.counts(c, view, says.about, 0, 5 + wide(&says.text), end);
    }

    /// The computers and the subscriptions beside the list, in columns x to `end` from line y; returns the line after them.
    pub(super) fn computers(&mut self, c: &mut Canvas, view: &View, mut y: i32, x: i32, end: i32) -> i32 {
        let (s, room, tall) = (&view.now, end - x, c.grid.h >= TALL);
        let mut left = if tall { c.grid.h / 4 } else { 3 };
        let mut all = flow(sum_of(view).into_iter().chain(limits(view, room)).collect(), x, end, 3);
        let mut lines: Vec<Parts>;
        if !view.machines.is_empty() {
            lines = if tall { machine_lines(view, x, end, left) } else { machines(view, x, end, left) };
        } else if tall {
            load(c, s, y, x, end);
            (y, left) = (y + 4, left - 4);
            lines = flow(figures(s).split_off(1).into_iter().chain([disk(s)]).collect(), x, end, 3);
            let named = flow([vec![part(0, tx("Limits"), Color::Dim)]].into_iter().chain(limits(view, room)).collect(), x, end, 3);
            if named.len() == all.len() {
                all = named;
            }
        } else if room >= 80 {
            load(c, s, y, x, end - 28);
            lines = flow(figures(s).split_off(1), end - 25, end, 3);
            return self.with_limits(c, lines, flow(limits(view, 25), end - 25, end, 3), y, left).max(y + 3); // as high as the load
        } else {
            lines = flow(figures(s), x, end, 2);
            // How much room the disk has matters least.
            let more = flow(figures(s).into_iter().chain([disk(s)]).collect(), x, end, 2);
            if more.len() == lines.len() {
                lines = more;
            }
        }
        self.with_limits(c, lines, all, y, left)
    }

    /// Draw these lines from y, `most` at most, and return the line after them. A tap on a limit opens the overview.
    fn with_limits(&mut self, c: &mut Canvas, lines: Vec<Parts>, limits: Vec<Parts>, y: i32, most: i32) -> i32 {
        let count = lines.len();
        let mut at = y;
        for (i, line) in lines.iter().chain(&limits).take(most.max(0) as usize).enumerate() {
            c.parts(at, line);
            if let (true, Some(first), Some(last)) = (i >= count, line.first(), line.last()) {
                self.zones.push((at, first.x, last.x + wide(&last.text), Hit::Key(Key::Char('o'))));
            }
            at += 1;
        }
        at
    }

    /// How many agents are in which state, and the same in short for those that matter; what is said already is left out.
    fn states(&self, view: &View, said: About) -> Vec<(String, String, Color)> {
        let count = |section| view.now.agents.iter().filter(|a| self.section(a) == section).count();
        let (needs, maybe, stuck) = (count(Section::Needs), count(Section::Maybe), self.stuck(view).len());
        let (working, waiting, idle) = (count(Section::Working), count(Section::Waiting), count(Section::Idle));
        let (unfinished, yarn) = (count(Section::Unfinished), Section::Unfinished);
        let all = [
            (
                if said == About::Needs { 0 } else { needs },
                if needs == 1 { tf!("%d needs you", needs) } else { tf!("%d need you", needs) },
                Section::Needs.mark(),
                Color::Bad,
            ),
            (if said == About::Maybe { 0 } else { maybe }, tf!("%d may need you", maybe), Section::Maybe.mark(), Color::Wait),
            (if said == About::Stuck && stuck == 1 { 0 } else { stuck }, tf!("%d may be stuck", stuck), "!", Color::Wait),
            (unfinished, tf!("%d left unfinished", unfinished), yarn.mark(), yarn.color()),
            (working, tf!("%d working", working), "", Color::Ok),
            (waiting, tf!("%d waiting", waiting), "", Color::Plain),
            (idle, tf!("%d idle", idle), "", Color::Dim),
        ];
        let short = |mark: &str, n| if mark.is_empty() { String::new() } else { format!("{mark} {n}") };
        all.into_iter().filter(|(n, ..)| *n > 0).map(|(n, text, mark, color)| (text, short(mark, n), color)).collect()
    }

    /// The same in line y, as far as there is room between two columns.
    pub(super) fn counts(&self, c: &mut Canvas, view: &View, said: About, y: i32, mut x: i32, end: i32) {
        for (text, short, color) in self.states(view, said) {
            let is_short = x + wide(&text) > end && !short.is_empty();
            let (text, end) = if is_short { (short, (end + 2).min(c.grid.w - 2)) } else { (text, end) };
            if x + wide(&text) > end {
                break;
            }
            let strong = color == Color::Bad; // who may need the user is told more quietly than who does
            c.draw(y, x, &text, Style { color, bold: strong, ..Style::default() }, None);
            x += wide(&text) + 3;
        }
        if self.kept.alerts && x + wide(tx("notifications on")) <= end {
            c.put_right(y, end, tx("notifications on"), Color::Dim);
        }
    }
}

/// How busy the computer is now, and how it was lately, three lines high.
fn load(c: &mut Canvas, s: &Snapshot, y: i32, x: i32, end: i32) {
    let (word, color) = busy(s.cpu);
    let number = percent(s.cpu);
    c.put(y, x, tx("CPU"), Color::Dim);
    let at = x + wide(tx("CPU")) + 2;
    c.put_bold(y, at, &number, color);
    c.put(y, at + 1 + wide(&number), word, color);
    c.put(y + 1, at, &agents_share(s), Color::Dim);
    let from = at + 15;
    let width = (end - from).clamp(1, 120);
    for (i, parts) in curve(&s.history, 100.0, from, width as usize, 3, color).iter().enumerate() {
        c.parts(y + i as i32, parts);
    }
    let seconds = s.history.len().min(2 * width as usize) as f64 * EVERY;
    c.put(y + 2, at, &tf!("last %s", lasted(seconds as i64)), Color::Dim);
}

/// A label and its value.
fn piece(label: &str, value: String, color: Color) -> Parts {
    vec![part(0, label, Color::Dim), bold(wide(label) + 1, value, color)]
}

/// The state of a computer in few words.
fn figures(s: &Snapshot) -> Vec<Parts> {
    let used = s.mem_free.map(|free| 100 - free);
    let mut all = vec![
        piece(tx("CPU"), percent(s.cpu), busy(s.cpu).1),
        piece(
            tx("Memory"),
            used.map_or("?".into(), |used| percent(used as f64)),
            used.map_or(Color::Plain, |used| memory_color(used, Color::Plain)),
        ),
        today(s, tx("omp today")),
    ];
    all.retain(|piece| !piece.is_empty());
    all
}

fn disk(s: &Snapshot) -> Parts {
    piece("Disk", tf!("%.0f GB free", s.disk_free), Color::Plain)
}

/// The same in one line from column x, as much as fits in a window of `w` columns.
pub(super) fn figures_line(s: &Snapshot, x: i32, w: i32) -> Parts {
    let mut lines = [2, 1].map(|gap| flow(figures(s), x, w - 2, gap)).into_iter();
    let whole = lines.clone().find(|lines| lines.len() == 1).or_else(|| lines.next());
    whole.and_then(|lines| lines.into_iter().next()).unwrap_or_default()
}

/// How many columns the limits have.
fn kinds_of_limits(view: &View) -> i32 {
    view.now.limits.iter().map(|p| together(p).len()).max().unwrap_or(0) as i32
}

/// How wide a part with the limits has to be.
pub(super) fn width_of_limits(view: &View) -> i32 {
    28 + 14 * kinds_of_limits(view)
}

/// The computers and the subscriptions in `most` lines at most, for a window of `w` columns with no place beside the list.
pub(super) fn status_lines(view: &View, w: i32, most: i32) -> Vec<Parts> {
    let (s, x, end) = (&view.now, 2, w - 1);
    if !view.machines.is_empty() {
        let sum = || sum_of(view).into_iter();
        let mut lines = if most > 1 { machine_lines(view, x, end, most - 1) } else { machines(view, x, end, 1) };
        let at = lines.last().filter(|_| most == 1).map_or(x, |line| width_of(line) + 3);
        let before = if most > 1 { sum().collect() } else { vec![] };
        let more = with_name(before, limits(view, end - at), vec![], (at, end), 1).pop().unwrap_or_default();
        match lines.last_mut().filter(|_| most == 1) {
            Some(line) => line.extend(more),
            None => lines.push(more),
        }
        return lines;
    }
    with_name(figures(s), limits(view, end - x), vec![disk(s)], (x, end), most)
}

/// These pieces in `most` lines at most, in columns x to `end`: the limits with a word on what their numbers are, and `more` behind
/// them. Both only where nothing else has to go for that, and no line more is needed.
fn with_name(before: Vec<Parts>, limits: Vec<Parts>, more: Vec<Parts>, (x, end): (i32, i32), most: i32) -> Vec<Parts> {
    let name = tx("Limits");
    let named = || {
        let first = limits.first().map(|first| [vec![part(0, name, Color::Dim)], moved(first.clone(), wide(name) + 2)].concat());
        first.into_iter().chain(limits.iter().skip(1).cloned()).collect::<Vec<_>>()
    };
    let lines = |limits: Vec<Parts>, more: Vec<Parts>| {
        let all = before.iter().cloned().chain(limits).chain(more).collect();
        flow(all, x, end, 3).into_iter().take(most.max(0) as usize).collect::<Vec<_>>()
    };
    let count = |lines: &[Parts]| lines.iter().map(Vec::len).sum::<usize>();
    let least = lines(limits.clone(), vec![]);
    let (word, behind) = (usize::from(!limits.is_empty()), count(&more));
    let ways = [(named(), more.clone(), word + behind), (named(), vec![], word), (limits.clone(), more, behind)];
    let mut ways = ways.into_iter().map(|(limits, more, added)| (lines(limits, more), added));
    // A piece that is too wide for any line has one all the same.
    let is_whole = |lines: &[Parts]| lines.iter().all(|line| width_of(line) <= end);
    let fits =
        |(lines, added): &(Vec<Parts>, usize)| lines.len() == least.len() && count(lines) == count(&least) + added && is_whole(lines);
    ways.find(fits).map_or(least, |(lines, _)| lines)
}

/// The lines at the bottom of a window of `w` columns and `h` lines where the computers have theirs already, below their houses: the
/// subscriptions follow, and what omp has cost on all of them.
pub(super) fn below_signs(view: &View, mut signs: Vec<Parts>, w: i32, h: i32) -> Vec<Parts> {
    let (x, end) = (2, w - 1);
    if h >= TALL {
        if signs.len() == 1 {
            // Below the houses there was only room for the names.
            signs.extend((h >= 40).then(Vec::new));
            signs.extend(machine_lines(view, x, end, h / 4 - 1));
        }
        signs.extend(with_name(sum_of(view).into_iter().collect(), limits(view, end - x), vec![], (x, end), 1));
        return signs;
    }
    // In a low window they stand beside the names, or cost a line if there is one to spare.
    let at = signs.last().map_or(x, |line| width_of(line) + 4);
    let beside = flow(limits(view, end - at), at, end, 3);
    match signs.last_mut().filter(|_| beside.len() == 1) {
        Some(line) => line.extend(beside.into_iter().flatten()),
        None if h >= 30 => signs.extend(with_name(vec![], limits(view, end - x), vec![], (x, end), 1)),
        None => {}
    }
    signs
}

/// The pieces of what there is to say about a computer that can be seen, besides how busy it is.
fn more_of(s: &Snapshot) -> Vec<Parts> {
    let used = s.mem_free.map(|free| 100 - free);
    let memory = used.map_or("?".into(), |used| percent(used as f64));
    let color = used.map_or(Color::Plain, |used| memory_color(used, Color::Plain));
    let mut all = vec![piece(tx("Memory"), memory, color), disk(s), today(s, tx("omp today"))];
    all.retain(|piece| !piece.is_empty());
    all
}

/// How much stands below the houses of the computers.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Signs {
    Names,
    /// With how busy each of them is.
    Loads,
    /// And in lines below it all else there is to say, so many lines at most.
    All(usize),
}

/// The columns that a computer needs for that.
pub(super) fn sign_width(m: &MachineLook, signs: Signs) -> i32 {
    let name = wide(&shorten(&m.name, 14)) + if ill(m) { 2 } else { 0 };
    match signs {
        Signs::All(_) if m.is_unseen() => {
            let long = unseen_lines(m).iter().map(|(text, _)| wide(text)).max().unwrap_or(0);
            long.min(20).max(name)
        }
        Signs::All(_) => {
            // As wide as the numbers may get, or the houses would move with them.
            let widest = |s: &Arc<Snapshot>| {
                let disk = wide(&tf!("%.0f GB free", s.disk_total)) + 6;
                let cost = today(s, tx("omp today")).first().map_or(0, |label| wide(&label.text) + 1 + 7.max(wide(&money(s.today))));
                disk.max(cost).max(wide(tx("Memory")) + 5)
            };
            m.look.as_ref().map_or(13, widest).max(name + 5 + wide(tx("calm")))
        }
        Signs::Loads if !m.is_unseen() => name + 5,
        _ => name,
    }
}

/// What there is to say about a computer that cannot be seen: why, until when it was, and who was there.
fn unseen_lines(m: &MachineLook) -> Vec<(String, Color)> {
    let color = if m.is_ill() { Color::Wait } else { Color::Dim };
    let brief = m.problem.as_ref().map_or(tx("Paseo is not responding"), Problem::brief);
    let help = matches!(m.problem, Some(Problem::Barred(..))).then(|| (tx("press o for help").to_owned(), Color::Dim));
    let there = was_there(m).map(|(needed, text)| (text, if needed { Color::Wait } else { Color::Dim }));
    let seen = last_seen(m).map(|text| (text, Color::Dim));
    [Some((brief.to_owned(), color)), help, seen, there].into_iter().flatten().collect()
}

/// What stands below the houses of the computers: their names and how busy they are, and then what else there is to say about each,
/// in the same order everywhere. `places`: the first column of each computer, and how many it has; the last one has all up to
/// `end`. `chosen`: the one of the selected row.
pub(super) fn signs(view: &View, signs: Signs, places: &[(i32, i32)], end: i32, chosen: Option<&String>) -> Vec<Parts> {
    let most = if let Signs::All(most) = signs { most } else { 1 };
    let machines = || view.machines.iter().zip(places);
    let seen = |m: &MachineLook| !m.is_unseen() && m.look.as_ref().is_some_and(|s| s.off != Off::Broken);
    // As few lines as all of them have room for.
    let fits = |count: usize| {
        let room = |(m, (_, w)): (&MachineLook, &(i32, i32))| {
            let Some(s) = m.look.as_ref().filter(|_| seen(m)) else { return true };
            more_of(s).chunks(count).all(|line| line.iter().map(|piece| width_of(piece) + 2).sum::<i32>() - 2 <= *w)
        };
        machines().all(room)
    };
    let count = (1..=3).rev().find(|count| fits(*count)).unwrap_or(1);
    let mut lines: Vec<Parts> = vec![vec![]];
    for (i, (m, (x, w))) in machines().enumerate() {
        let free = places.get(i + 1).map_or(end, |(next, _)| next - 2);
        let (x, end) = (*x, x + w);
        let bad = ill(m);
        let (at, name) = (if bad { x + 2 } else { x }, shorten(&m.name, 14));
        lines[0].extend(bad.then(|| bold(x, "!", Color::Wait)));
        lines[0].push(bold(at, name.as_ref(), if chosen == Some(&m.name) { Color::Head } else { Color::Plain }));
        let more: Vec<Parts> = match m.look.as_ref().filter(|_| seen(m)) {
            Some(_) if signs == Signs::Names => vec![],
            Some(s) => {
                let ((word, color), number) = (busy(s.cpu), percent(s.cpu));
                let after = at + wide(&name) + if at + wide(&name) + 2 + wide(&number) > end { 1 } else { 2 };
                lines[0].push(bold(after, number.as_str(), color));
                let behind = after + wide(&number) + 1;
                if behind + wide(word) <= end {
                    lines[0].push(part(behind, word, color));
                }
                let behind = behind + wide(word) + 2;
                if behind + 10 <= end {
                    lines[0].push(part(behind, trail(&s.history, 100.0).trim_start().to_owned(), color));
                }
                // That nothing can be answered there matters more than the last one of these.
                let only = m.watch_only.then(|| vec![part(x, tx("watch only"), Color::Dim)]);
                let room = most.saturating_sub(1 + usize::from(only.is_some()));
                let more = more_of(s);
                let more = more.chunks(count).filter_map(|line| flow(line.to_vec(), x, end, 2).into_iter().next());
                more.take(room).chain(only).collect()
            }
            None if most == 1 => {
                let (text, color) = unseen_lines(m).swap_remove(0);
                let behind = at + wide(&name) + 2;
                lines[0].extend((behind + wide(&text) <= free).then(|| part(behind, text, color)));
                vec![]
            }
            None => {
                let lines = unseen_lines(m)
                    .into_iter()
                    .flat_map(|(text, color)| wrapped(0, &text, 2, w + 2).into_iter().map(move |line| vec![part(x, line, color)]));
                lines.collect()
            }
        };
        for (i, line) in more.into_iter().enumerate() {
            if lines.len() == i + 1 {
                lines.push(vec![]);
            }
            lines[i + 1].extend(line);
        }
    }
    lines.truncate(most);
    lines
}

/// Whether something is wrong with a machine.
pub(super) fn ill(m: &MachineLook) -> bool {
    m.is_ill() || m.look.as_ref().is_some_and(|s| s.off == Off::Broken)
}

/// How busy each machine is, those with a problem first, in columns x to `end` and `most` lines; the last word is then how
/// many are left out.
fn machines(view: &View, x: i32, end: i32, most: i32) -> Vec<Parts> {
    let mut machines: Vec<_> = view.machines.iter().collect();
    machines.sort_by_key(|m| !ill(m));
    let look = |m: &&MachineLook| {
        let (value, color) = match &m.look {
            _ if ill(m) => (tx("problem").to_owned(), Color::Wait), // the overview says which
            Some(s) if !m.is_unseen() => (percent(s.cpu), busy(s.cpu).1),
            _ => (if m.is_connecting() { "…" } else { "–" }.into(), Color::Dim),
        };
        let name = shorten(&m.name, 14);
        let sign = if ill(m) { vec![bold(0, "!", color)] } else { vec![] };
        let at = if ill(m) { 2 } else { 0 };
        sign.into_iter().chain([part(at, name.as_ref(), Color::Plain), bold(at + wide(&name) + 1, value, color)]).collect()
    };
    let pieces: Vec<Parts> = machines.iter().map(look).collect();
    let mut shown = pieces.len();
    loop {
        let more = machines.get(shown).map(|next| {
            let color = if ill(next) { Color::Wait } else { Color::Dim };
            vec![part(0, tf!("+%d", pieces.len() - shown), color)]
        });
        let lines = flow(pieces[..shown].iter().cloned().chain(more).collect(), x, end, 3);
        if lines.len() as i32 <= most || shown <= 1 {
            return lines;
        }
        shown -= 1;
    }
}

/// One line for each machine, `most` at most, in columns x to `end`.
fn machine_lines(view: &View, x: i32, end: i32, most: i32) -> Vec<Parts> {
    let silent = |m: &MachineLook| m.look.as_ref().is_some_and(|s| s.off == Off::Broken);
    let mut machines: Vec<_> = view.machines.iter().collect();
    let mut hidden = vec![];
    if machines.len() as i32 > most {
        machines.sort_by_key(|m| !ill(m)); // those with a problem first
        hidden = machines.split_off((most - 1).max(0) as usize);
    }
    let name_w = machines.iter().map(|m| wide(&m.name)).max().unwrap_or(0).min(14);
    let at = x + name_w + 2;
    let looks = || machines.iter().filter_map(|m| m.look.as_ref());
    let memory_w = wide(tx("Memory")) + 5;
    let disk_w = looks().map(|s| width_of(&disk(s))).max().unwrap_or(0);
    let cost_w = if looks().any(|s| s.omp) { wide(tx("omp today")) + 8 } else { 0 };
    // Behind the number each gets its columns as long as there is room, what matters most first. What omp has cost there comes
    // last, for the sum of that stands below.
    let mut left = end - at - 3;
    let mut columns = |least: i32, most: i32| {
        let w = most.min(left - 2);
        let w = if most > 0 && w >= least { w } else { return 0 };
        left -= w + 2;
        w
    };
    let (memory_w, disk_w) = (columns(memory_w, memory_w), columns(disk_w, disk_w));
    let (word_w, graph_w, cost_w) = (columns(9, 9), columns(4, 10), columns(cost_w, cost_w));
    let line = |m: &&MachineLook| {
        let mut parts = vec![bold(x, shorten(&m.name, name_w as usize), Color::Plain)];
        let room = (end - at).max(1) as usize;
        match &m.look {
            _ if m.problem.is_some() => {
                let color = if m.is_ill() { Color::Wait } else { Color::Dim };
                // The overview has more.
                let there = was_there(m).map(|(_, text)| format!(" · {text}"));
                let whole = out_of_sight(m) + &there.unwrap_or_default();
                let text = if wide(&whole) <= room as i32 { whole } else { out_of_sight(m) };
                parts.push(part(at, clip(&text, room), color));
            }
            Some(_) if silent(m) => parts.push(part(at, clip(tx("Paseo is not responding"), room), Color::Wait)),
            Some(s) => {
                let (word, color) = busy(s.cpu);
                let number = percent(s.cpu);
                parts.push(bold(at + 4 - wide(&number), number, color));
                let used = s.mem_free.map(|free| 100 - free);
                let memory = used.map_or("?".into(), |used| percent(used as f64));
                // It ends below the others, and begins where a short word leaves room.
                let own = if graph_w > 0 { (graph_w + word_w - wide(word)).clamp(graph_w, 10) } else { 0 };
                let graph: String = trail(&s.history, 100.0).chars().skip(10 - own as usize).collect();
                let mut at = at + 5;
                for (piece, width) in [
                    (vec![part(0, word, color)], word_w),
                    (vec![part(graph_w - own, graph, color)], graph_w),
                    (piece(tx("Memory"), memory, used.map_or(Color::Plain, |used| memory_color(used, Color::Plain))), memory_w),
                    (today(s, tx("omp today")), cost_w), // one without omp leaves its place empty beside others
                    (disk(s), disk_w),
                ]
                .into_iter()
                .filter(|(_, width)| *width > 0)
                {
                    parts.extend(moved(piece, at));
                    at += width + 2;
                }
            }
            None => {}
        }
        parts
    };
    let mut lines: Vec<Parts> = machines.iter().map(line).collect();
    if !hidden.is_empty() {
        lines.push(match hidden.iter().filter(|m| ill(m)).count() {
            0 => vec![part(x, tf!("machines not shown: %d", hidden.len()), Color::Dim)],
            problems => vec![part(x, tf!("not shown: %d, problems: %d", hidden.len(), problems), Color::Wait)],
        });
    }
    lines
}

/// How much of each subscription is used, in pieces of `room` columns at most: `Claude 40%/5h 58%/7d`, or with `×2` for the
/// average of two accounts.
fn limits(view: &View, room: i32) -> Vec<Parts> {
    let window = |key: i64| if key >= 86400 { tf!("%dd", key / 86400) } else { tf!("%dh", key / 3600) };
    let look = |p: &Provider| {
        let many = if p.accounts.len() > 1 { format!(" ×{}", p.accounts.len()) } else { String::new() };
        let mut parts = vec![part(0, p.name.clone() + &many, Color::Dim)];
        for t in together(p).iter().filter(|t| t.tier.is_empty()) {
            let (at, number, window) = (width_of(&parts) + 1, percent(t.used), format!("/{}", window(t.key)));
            if at + wide(&number) + wide(&window) > room {
                break;
            }
            parts.push(bold(at, number.as_str(), alarm(t.used, 70.0, 90.0, Color::Plain)));
            parts.push(part(at + wide(&number), window, Color::Dim));
        }
        parts
    };
    view.now.limits.iter().map(look).filter(|parts| parts.len() > 1).collect()
}

fn width_of(piece: &Parts) -> i32 {
    piece.last().map_or(0, |last| last.x + wide(&last.text))
}

fn moved(piece: Parts, x: i32) -> Parts {
    piece.into_iter().map(|p| Part { x: p.x + x, ..p }).collect()
}

/// Pieces side by side in columns x to `end`, and on the next line where one has no room.
fn flow(pieces: Vec<Parts>, x: i32, end: i32, gap: i32) -> Vec<Parts> {
    let (mut lines, mut at): (Vec<Parts>, i32) = (vec![], x);
    for piece in pieces {
        let width = width_of(&piece);
        if lines.is_empty() || at + width > end {
            lines.push(vec![]);
            at = x;
        }
        if let Some(line) = lines.last_mut() {
            line.extend(moved(piece, at));
        }
        at += width + gap;
    }
    lines
}

fn agents_share(s: &Snapshot) -> String {
    tf!("agents %.0f%%", sum(s.agents.iter().map(|a| a.cpu)))
}

/// The overview's table of subscriptions: one line per account.
pub(super) fn limit_lines(view: &View, w: i32) -> Vec<Parts> {
    let phone = w < PHONE;
    // The columns get closer where there are many of them.
    let kinds = kinds_of_limits(view).max(1);
    let (first, column) = match () {
        () if !phone => (26, ((w - 28) / kinds).clamp(14, 18)),
        () if w < 35 => (8, 11),
        () => (9, ((w - 10) / kinds).clamp(11, 13)),
    };
    let apart = if column > 11 { 6 } else { 5 };
    let mut lines = vec![];
    for p in &view.now.limits {
        let kinds = together(p);
        let many = p.accounts.len() > 1;
        let mut title = vec![bold(2, p.name.as_str(), Color::Plain)];
        if many && !phone {
            title.push(part(4 + wide(&p.name), tf!("%d accounts", p.accounts.len()), Color::Dim));
        }
        for (i, t) in kinds.iter().enumerate() {
            let tier = if t.tier.is_empty() { String::new() } else { format!(" {}", titled(&t.tier)) };
            title.push(part(first + 1 + i as i32 * column, span(t.key) + &tier, Color::Dim)); // over the numbers
        }
        lines.push(title);
        for a in &p.accounts {
            let name = if a.name.is_empty() { "–" } else { &a.name };
            let mut parts = vec![part(4, clip(name, first as usize - 5), if many { Color::Plain } else { Color::Dim })];
            if !phone && !a.plan.is_empty() {
                let room = (first - 6 - wide(name)).max(0) as usize;
                parts.push(part(5 + wide(name), clip(&a.plan, room), Color::Dim));
            }
            for (i, t) in kinds.iter().enumerate() {
                let Some(v) = a.windows.iter().rfind(|v| v.key == t.key && v.tier == t.tier) else { continue };
                let x = first + i as i32 * column;
                let number = percent(v.used);
                parts.push(bold(x + 4 - wide(&number), number, alarm(v.used, 70.0, 90.0, Color::Plain)));
                if v.resets != 0.0 && v.used != 0.0 {
                    parts.push(part(x + apart, lasted(((v.resets - clock::now()) as i64).max(60)), Color::Dim));
                }
            }
            lines.push(parts);
        }
    }
    if lines.is_empty() {
        return lines;
    }
    let more = if phone { tx("used, resets in") } else { tx("used, and time until the reset") };
    [vec![], heading(tx("LIMITS"), Color::Head, more, w)].into_iter().chain(lines).collect()
}
