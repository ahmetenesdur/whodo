//! The top of the screen: the windows of the agents, and beside them the computers and the subscriptions.

use super::street::{self, About};
use super::{EVERY, Group, Hit, Key, PHONE, Screen, TALL};
use crate::canvas::{Canvas, Color, Part, Parts, Style, alarm, bold, curve, heading, part, trail, wide};
use crate::lang::{lasted, money, percent, span, tx};
use crate::limits::together;
use crate::model::{MachineLook, Off, Provider, Snapshot, Trouble, View, sum};
use crate::text::{clip, shorten, titled};
use crate::{clock, tf};

/// How busy a computer is, in a word.
fn busy(cpu: f64) -> (&'static str, Color) {
    match cpu {
        c if c >= 85.0 => (tx("very busy"), Color::Bad),
        c if c >= 60.0 => (tx("busy"), Color::Wait),
        _ => (tx("calm"), Color::Ok),
    }
}

fn memory_color(used: i64, fine: Color) -> Color {
    alarm(used as f64, 70.5, 85.5, fine)
}

/// Today's cost, as far as it can be known.
fn today(s: &Snapshot, counting: &str) -> String {
    match s.today {
        _ if !s.omp => "–".into(),
        None => counting.into(),
        today => money(today),
    }
}

/// Where the windows of the agents are in a window of `h` lines, and the computer beside them: (their first line, how many
/// they have). A very low one has none for them.
fn lines_for(h: i32) -> (i32, i32) {
    match h {
        TALL.. => (2, street::TALLEST),
        28.. => (2, street::LOW),
        14.. => (1, street::LOW),
        _ => (1, 0),
    }
}

impl Screen {
    /// Draw the top of the screen: the windows of the agents, beside them the computers and the subscriptions. `list`: how
    /// wide the list is, if something stands beside it. Returns the line after it.
    pub(super) fn header(&mut self, c: &mut Canvas, view: &View, w: i32, list: Option<i32>) -> i32 {
        self.first_line(c, view, w);
        let (y, high) = lines_for(c.grid.h);
        if high == 0 {
            return self.strip(c, view, w);
        }
        let x = match list {
            Some(list) => list + 3, // in line with what stands below
            None if w >= 112 => w - w * 9 / 20,
            None if w >= 96 => w - 46,
            None => w - if view.machines.is_empty() { 26 } else { 32 },
        };
        let below = self.street(c, Some(view), y, x - 2, high);
        self.computers(c, view, y, x, w - 2, high).max(below)
    }

    /// The windows before anybody looked; returns the line after them.
    pub(super) fn no_street(&mut self, c: &mut Canvas) -> i32 {
        let (y, high) = lines_for(c.grid.h);
        if high == 0 { y } else { self.street(c, None, y, c.grid.w, high) }
    }

    /// Who needs the user, and how many do what.
    fn first_line(&self, c: &mut Canvas, view: &View, w: i32) {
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
        let says = self.verdict(view, (w / 2 - 4).min(72));
        c.put_bold(0, 2, &says.text, says.color);
        let broken = format!("! {}", tx("Paseo is not responding"));
        let (text, color) = if s.off == Off::Broken { (broken.as_str(), Color::Bad) } else { (s.time.as_str(), Color::Dim) };
        c.put_right(0, w - 2, text, color);
        self.counts(c, view, says.about, 5 + wide(&says.text), w - 6 - wide(text));
    }

    /// All about the computers in one line; returns the one after it.
    fn strip(&mut self, c: &mut Canvas, view: &View, w: i32) -> i32 {
        let lines = if view.machines.is_empty() { flow(figures(&view.now), 2, w - 1, 3) } else { machines(view, 2, w - 1, 1) };
        let line = lines.into_iter().next().unwrap_or_default();
        let x = line.last().map_or(2, |last| last.x + wide(&last.text) + 3);
        c.parts(1, &line);
        let limits = flow(limits(view, w - 1 - x), x, w - 1, 3).into_iter().take(1).collect();
        self.with_limits(c, vec![], limits, 1, 1)
    }

    /// The computers and the subscriptions in columns x to `end` and `high` lines from y, or more if they need them and there
    /// is room; returns the line after them.
    fn computers(&mut self, c: &mut Canvas, view: &View, mut y: i32, x: i32, end: i32, high: i32) -> i32 {
        let (s, room, tall) = (&view.now, end - x, high == street::TALLEST);
        let mut left = if tall { (c.grid.h / 4).max(high) } else { high };
        let sum = (!view.machines.is_empty()).then(|| figures(s).swap_remove(2)); // what all of them cost today
        let mut all = flow(sum.into_iter().chain(limits(view, room)).collect(), x, end, 3);
        let mut lines: Vec<Parts>;
        if !view.machines.is_empty() {
            lines = if tall { machine_lines(view, x, end, left) } else { machines(view, x, end, left) };
        } else if tall && room >= 46 {
            load(c, s, y, x, end);
            (y, left) = (y + 4, left - 4);
            lines = flow(figures(s).split_off(1).into_iter().chain([disk(s)]).collect(), x, end, 3);
            let named = flow([vec![part(0, tx("Limits"), Color::Dim)]].into_iter().chain(limits(view, room)).collect(), x, end, 3);
            if named.len() == all.len() {
                all = named;
            }
        } else if tall {
            // One below the other, in columns.
            lines = facts(s).into_iter().map(|(label, value, color)| vec![part(x, label, Color::Dim), bold(x + 8, value, color)]).collect();
        } else if room >= 80 {
            load(c, s, y, x, end - 28);
            lines = flow(figures(s).split_off(1), end - 25, end, 3);
            return self.with_limits(c, lines, flow(limits(view, 25), end - 25, end, 3), y, left);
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

    /// How many agents are in which state, as far as there is room between two columns; what is said already is left out.
    fn counts(&self, c: &mut Canvas, view: &View, said: About, mut x: i32, end: i32) {
        let agents = &view.now.agents;
        let count = |group| agents.iter().filter(|a| a.group == group && (group != Group::Needs || !a.lost)).count();
        let (needs, maybe, stuck) = (count(Group::Needs), agents.iter().filter(|a| self.maybe(a)).count(), Self::stuck(view).len());
        for (n, text, color) in [
            (
                if said == About::Needs { 0 } else { needs },
                if needs == 1 { tf!("%d needs you", needs) } else { tf!("%d need you", needs) },
                Color::Bad,
            ),
            (if said == About::Maybe { 0 } else { maybe }, tf!("%d may need you", maybe), Color::Wait),
            (if said == About::Stuck && stuck == 1 { 0 } else { stuck }, tf!("%d may be stuck", stuck), Color::Wait),
            (count(Group::Working), tf!("%d working", count(Group::Working)), Color::Ok),
            (count(Group::Waiting), tf!("%d waiting", count(Group::Waiting)), Color::Plain),
            (count(Group::Idle), tf!("%d idle", count(Group::Idle)), Color::Dim),
        ] {
            if n == 0 {
                continue;
            }
            if x + wide(&text) > end {
                break;
            }
            let strong = matches!(color, Color::Bad | Color::Wait);
            c.draw(0, x, &text, Style { color, bold: strong, ..Style::default() }, None);
            x += wide(&text) + 3;
        }
        if self.kept.alerts && x + wide(tx("notifications on")) <= end {
            c.put_right(0, end, tx("notifications on"), Color::Dim);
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

/// What is to know about a computer: (label, value, its color).
fn facts(s: &Snapshot) -> [(&'static str, String, Color); 4] {
    let used = s.mem_free.map(|free| 100 - free);
    [
        (tx("CPU"), format!("{} {}", percent(s.cpu), busy(s.cpu).0), busy(s.cpu).1),
        (
            tx("Memory"),
            used.map_or("?".into(), |used| tf!("%d%% used", used)),
            used.map_or(Color::Plain, |used| memory_color(used, Color::Plain)),
        ),
        (tx("Today ").trim(), today(s, tx("counting")), Color::Plain),
        ("Disk", tf!("%.0f GB free", s.disk_free), Color::Plain),
    ]
}

/// A label and its value.
fn piece(label: &str, value: String, color: Color) -> Parts {
    vec![part(0, label, Color::Dim), bold(wide(label) + 1, value, color)]
}

/// The state of a computer in few words.
fn figures(s: &Snapshot) -> Vec<Parts> {
    let used = s.mem_free.map(|free| 100 - free);
    vec![
        piece(tx("CPU"), percent(s.cpu), busy(s.cpu).1),
        piece(
            tx("Memory"),
            used.map_or("?".into(), |used| percent(used as f64)),
            used.map_or(Color::Plain, |used| memory_color(used, Color::Plain)),
        ),
        piece(tx("Today ").trim(), today(s, "…"), Color::Plain),
    ]
}

fn disk(s: &Snapshot) -> Parts {
    piece("Disk", tf!("%.0f GB free", s.disk_free), Color::Plain)
}

/// The same in one line from column x, as much as fits in a window of `w` columns.
pub(super) fn figures_line(s: &Snapshot, x: i32, w: i32) -> Parts {
    flow(figures(s), x, w - 1, 2).into_iter().next().unwrap_or_default()
}

/// Whether something is wrong with a machine.
pub(super) fn ill(m: &MachineLook) -> bool {
    !m.problem.is_empty() && m.problem != tx("connecting…") || m.look.as_ref().is_some_and(|s| s.off == Off::Broken)
}

/// How busy each machine is, those with a problem first, in columns x to `end` and `most` lines; the last word is then how
/// many are left out.
fn machines(view: &View, x: i32, end: i32, most: i32) -> Vec<Parts> {
    let mut machines: Vec<_> = view.machines.iter().collect();
    machines.sort_by_key(|m| !ill(m));
    let look = |m: &&MachineLook| {
        let (value, color) = match &m.look {
            _ if ill(m) => (tx("problem").to_owned(), Color::Wait), // the overview says which
            Some(s) => (percent(s.cpu), busy(s.cpu).1),
            None => ("…".into(), Color::Dim),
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
    let sick = |m: &MachineLook| !m.problem.is_empty() || silent(m);
    let mut machines: Vec<_> = view.machines.iter().collect();
    let mut hidden = vec![];
    if machines.len() as i32 > most {
        machines.sort_by_key(|m| !sick(m)); // those with a problem first
        hidden = machines.split_off((most - 1).max(0) as usize);
    }
    let name_w = machines.iter().map(|m| wide(&m.name)).max().unwrap_or(0).min(14);
    let line = |m: &&MachineLook| {
        let mut parts = vec![bold(x, shorten(&m.name, name_w as usize), Color::Plain)];
        let at = x + name_w + 2;
        let room = (end - at).max(1) as usize;
        match &m.look {
            _ if !m.problem.is_empty() => {
                parts.push(part(at, clip(&m.problem, room), if m.problem == tx("connecting…") { Color::Dim } else { Color::Wait }));
            }
            Some(_) if silent(m) => parts.push(part(at, clip(tx("Paseo is not responding"), room), Color::Wait)),
            Some(s) => {
                let (word, color) = busy(s.cpu);
                let number = percent(s.cpu);
                parts.push(bold(at + 4 - wide(&number), number, color));
                let used = s.mem_free.map(|free| 100 - free);
                let memory = used.map_or("?".into(), |used| percent(used as f64));
                let mut at = at + 5;
                for (piece, width) in [
                    (vec![part(0, word, color)], 9),
                    (vec![part(0, trail(&s.history, 100.0), color)], 10),
                    (
                        piece(tx("Memory"), memory, used.map_or(Color::Plain, |used| memory_color(used, Color::Plain))),
                        wide(tx("Memory")) + 5,
                    ),
                    (piece(tx("Today ").trim(), today(s, "…"), Color::Plain), wide(tx("Today ")) + 7),
                    (disk(s), width_of(&disk(s))),
                ] {
                    if at + width > end {
                        break;
                    }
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
        lines.push(match hidden.iter().filter(|m| sick(m)).count() {
            0 => vec![part(x, tf!("machines not shown: %d", hidden.len()), Color::Dim)],
            problems => vec![part(x, tf!("not shown: %d, problems: %d", hidden.len(), problems), Color::Wait)],
        });
    }
    lines
}

/// How much of each subscription is used, in pieces of `room` columns at most: `Claude 40%/5h 58%/7d`.
fn limits(view: &View, room: i32) -> Vec<Parts> {
    let window = |key: i64| if key >= 86400 { tf!("%dd", key / 86400) } else { tf!("%dh", key / 3600) };
    let look = |p: &Provider| {
        let mut parts = vec![part(0, p.name.as_str(), Color::Dim)];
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
    let (first, column) = if phone { (9, 13) } else { (26, 18) };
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
            title.push(part(first + i as i32 * column, span(t.key) + &tier, Color::Dim));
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
                    parts.push(part(x + 6, lasted(((v.resets - clock::now()) as i64).max(60)), Color::Dim));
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
