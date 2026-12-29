//! All about one row: what it says before what it uses.

use super::{EVERY, PHONE, Row, Screen, beside, lately, text_lines, told, whole, whose, wrapped, wrapped_in};
use crate::canvas::{Canvas, Color, Part, Parts, bold, curve, heading, load, part, wide};
use crate::lang::{ago, gigabytes, lasted, money, percent, tx};
use crate::model::{Agent, View};
use crate::text::{clip, shorten};
use crate::words::{about, action, discreet, split_time, tidy};
use crate::{clock, tf};

impl Screen {
    pub(super) fn detail_view(&mut self, c: &mut Canvas, view: &View, row: Row) {
        let (h, w) = (c.grid.h, c.grid.w.min(240));
        let (lines, asked, w) = match beside(w) {
            // What it says and does on the left, what it uses on the right.
            Some((left, right)) => {
                let place = self.place_of(view, row);
                let mut lines = self.title_lines(row, w, false, part(w - 2 - wide(&place), place, Color::Dim));
                let start = lines.len();
                // Its latest steps are in sight too.
                let steps = row.agent().map_or(vec![], |a| step_part(a, left));
                let (words, asked) = self.words_that_fit(row, left, false, h - 2 - (start + steps.len().min(7)) as i32);
                lines.extend(words);
                lines.extend(steps);
                let uses = use_lines(row, right, false, h);
                lines.resize(lines.len().max(start + uses.len()), vec![]);
                for (line, more) in lines[start..].iter_mut().zip(uses) {
                    line.extend(more.into_iter().map(|p| Part { x: p.x + w - right, ..p }));
                }
                (lines, start + asked.start..start + asked.end, w)
            }
            None => {
                let (lines, asked) = self.detail_lines(view, row, w.min(150), false, h, h - 2);
                (lines, asked, w.min(150))
            }
        };
        let mut keys = vec![("Esc", tx("back").into())];
        keys.extend(self.agent_keys(row.agent()));
        keys.push(("↑↓", tx("previous / next").into()));
        keys.extend(Self::visit_key(row.agent()));
        let seen = self.page(c, lines, &[], keys, w);
        self.saw(seen, row.agent().filter(|_| !asked.is_empty()).map(|a| (asked, whose(a), a.asks.clone())));
    }

    /// `w` columns wide, on a screen of `h` lines, and which of the lines are what it asked at the end. In the pane, beside
    /// the list, a bit shorter; its words get the lines of `room` that nothing else needs.
    pub(super) fn detail_lines(
        &self,
        view: &View,
        row: Row,
        w: i32,
        pane: bool,
        h: i32,
        room: i32,
    ) -> (Vec<Parts>, std::ops::Range<usize>) {
        let place = if pane || w < PHONE { String::new() } else { self.place_of(view, row) };
        let place = part(w - 2 - wide(&place), place, Color::Dim);
        let mut lines = self.title_lines(row, w, pane, place);
        let start = lines.len();
        let mut steps = row.agent().map_or(vec![], |a| step_part(a, w));
        if pane {
            steps.truncate(10);
        }
        let uses = use_lines(row, w, pane, h);
        let left = room - (start + steps.len() + uses.len()) as i32;
        let (words, asked) = self.words_that_fit(row, w, pane, left);
        lines.extend(words);
        let (first, last) = if pane { (steps, uses) } else { (uses, steps) };
        lines.extend(first);
        lines.extend(last);
        (lines, start + asked.start..start + asked.end)
    }

    /// What it asks and says, whole if there are `room` lines for that, else the beginnings.
    fn words_that_fit(&self, row: Row, w: i32, pane: bool, room: i32) -> (Vec<Parts>, std::ops::Range<usize>) {
        let Row::Agent(a) = row else { return (vec![], 0..0) };
        let mut limits = [6, 3, 4];
        let mut words = self.word_lines(a, w, pane, limits);
        for which in 0..limits.len() {
            let spare = room - words.0.len() as i32;
            if spare > 0 {
                limits[which] += spare as usize;
                words = self.word_lines(a, w, pane, limits);
            }
        }
        words
    }

    /// What an agent asks and says; `limits`: how many lines its latest reply, the latest prompt and its task may have.
    fn word_lines(&self, a: &Agent, w: i32, pane: bool, limits: [usize; 3]) -> (Vec<Parts>, std::ops::Range<usize>) {
        let head = |text: &str, more: &str| [vec![], heading(text, Color::Head, more, w)];
        let (mut lines, mut asked) = (vec![], 0..0);
        for request in self.requests(a) {
            lines.extend(head(tx("ASKS FOR"), &request.tool));
            // Beside the list nobody opened it, so passwords stay hidden.
            let text = if pane { discreet(&request.text) } else { request.text.as_str().into() };
            lines.extend(text_lines(2, whole(&text, w), Color::Plain));
        }
        if Self::asks_more(a) && !a.question.is_empty() {
            lines.extend(head(tx("ASKS FOR"), ""));
            lines.extend(text_lines(2, wrapped_in(2, &a.question, 9, w), Color::Plain));
        }
        if !a.asks.is_empty() {
            lines.extend(head(tx("ASKS YOU"), ""));
            let first = lines.len();
            lines.extend(text_lines(2, wrapped_in(2, &a.asks, usize::MAX, w), Color::Plain));
            asked = first..lines.len();
        }
        if !a.subagents.is_empty() {
            // Above what may not fit beside the list.
            const SHOWN: usize = 5;
            lines.extend(head(tx("SUBAGENTS"), &tf!("%d working, %d in total", a.subagents.len(), a.subs_total)));
            let shown = if a.subagents.len() == SHOWN + 1 { SHOWN + 1 } else { SHOWN };
            lines.extend(a.subagents.iter().take(shown).map(|name| vec![part(2, clip(name, (w - 4).max(1) as usize), Color::Plain)]));
            if a.subagents.len() > shown {
                lines.push(vec![part(2, format!("+{}", a.subagents.len() - shown), Color::Dim)]);
            }
        }
        let prompt = if a.asked == a.task { "" } else { &a.asked };
        for ((label, text), limit) in
            [(tx("LATEST REPLY"), a.note.as_str()), (tx("LATEST PROMPT"), prompt), (tx("TASK"), &a.task)].into_iter().zip(limits)
        {
            if !text.is_empty() {
                lines.extend(head(label, ""));
                lines.extend(text_lines(2, told(2, text, limit, w), Color::Plain));
            }
        }
        (lines, asked)
    }

    /// `3 / 12`: which row of the list it is.
    fn place_of(&self, view: &View, row: Row) -> String {
        let rows = self.rows_here(view);
        rows.iter().position(|other| other.id() == row.id()).map_or(String::new(), |at| format!("{} / {}", at + 1, rows.len()))
    }

    fn title_lines(&self, row: Row, w: i32, pane: bool, place: Part) -> Vec<Parts> {
        let whole_line = w < PHONE || pane; // the name gets it
        let room = w - 6 - wide(&place.text);
        let Row::Agent(a) = row else {
            let explained = text_lines(2, wrapped_in(2, about(row.name()), 3, w), Color::Dim);
            let title = if whole_line {
                vec![bold(2, shorten(row.name(), room as usize), Color::Plain), place]
            } else {
                self.name_line(row.name(), None, room, place)
            };
            return [title].into_iter().chain(explained).collect();
        };
        let program = crate::words::program_of(a);
        let from = a.project.clone() + &a.at_machine() + &if program.is_empty() { program } else { format!(" · {program}") };
        let mut lines = if whole_line {
            vec![vec![bold(2, shorten(&a.name, room as usize), Color::Plain), place], vec![part(2, from, Color::Dim)]]
        } else {
            vec![self.name_line(&a.name, Some(from), room, place)]
        };
        let (text, since) = split_time(&a.doing);
        let active = ago(a.quiet);
        let since = if since.is_empty() { tx("last active ").to_owned() + &active } else { since.into() };
        let since = if 6 + wide(text) + wide(&since) < w { since } else { active };
        let section = self.section(a);
        lines.push(vec![bold(2, format!("{} {text}", section.mark()), section.color()), part(6 + wide(text), since, Color::Dim)]);
        lines
    }

    /// `Fix the cart  Shop            3 / 12`
    fn name_line(&self, name: &str, from: Option<String>, room: i32, place: Part) -> Parts {
        let name = shorten(name, (room - from.as_ref().map_or(0, |from| 2 + wide(from))).max(1) as usize).into_owned();
        let after = 4 + wide(&name);
        let mut parts = vec![bold(2, name, Color::Plain)];
        parts.extend(from.map(|from| part(after, from, Color::Dim)));
        parts.push(place);
        parts
    }

    /// The same in a few lines, for the space under a short list.
    pub(super) fn peek_lines(&self, row: Row, w: i32) -> Vec<Parts> {
        let mut lines = vec![heading(row.name(), Color::Head, row.machine(), w)];
        let Row::Agent(a) = row else {
            lines.extend(text_lines(2, wrapped(2, about(row.name()), 2, w), Color::Plain));
            lines.extend(job_lines(row, w).into_iter().take(4));
            return lines;
        };
        let said = [(tx("Asks for"), &a.question), (tx("Asks you"), &a.asks), (tx("Reply"), &a.note), (tx("Task"), &a.task)];
        if let Some((label, text)) = said.into_iter().find(|(_, text)| !text.is_empty()) {
            for (i, text) in wrapped(12, text, 3, w).into_iter().enumerate() {
                lines.push(vec![part(2, if i == 0 { label } else { "" }, Color::Dim), part(12, text, Color::Plain)]);
            }
            lines.push(vec![]);
        }
        lines.extend(step_lines(a, w).into_iter().take(4));
        lines
    }
}

/// What it uses, and its jobs.
fn use_lines(row: Row, w: i32, pane: bool, h: i32) -> Vec<Parts> {
    let head = |text: &str, more: &str| [vec![], heading(text, Color::Head, more, w)];
    let mut lines: Vec<Parts> = head(tx("RESOURCES"), "").into();
    lines.extend(load_lines(row, w, pane, h));
    let facts = match row {
        Row::Agent(a) => facts(a),
        Row::Other(o) => vec![(tx("Memory"), gigabytes(o.mem), Color::Dim)],
    };
    for (label, text, color) in facts {
        let x = 17.max(3 + wide(label));
        for (i, text) in wrapped_in(x, &text, 3, w).into_iter().enumerate() {
            lines.push(vec![part(2, if i == 0 { label } else { "" }, color), part(x, text, Color::Plain)]);
        }
    }
    if !row.jobs().is_empty() {
        let title = if row.agent().is_some() { tx("RUNNING JOBS") } else { tx("PROCESSES") };
        lines.extend(head(title, if w < 50 { tx("load, memory") } else { tx("time, load, memory") }));
        lines.extend(job_lines(row, w));
    }
    lines
}

fn step_part(a: &Agent, w: i32) -> Vec<Parts> {
    let mut lines = vec![];
    if !a.steps.is_empty() {
        lines.extend([vec![], heading(tx("LATEST STEPS"), Color::Head, tx("newest first"), w)]);
        lines.extend(step_lines(a, w));
    }
    lines
}

/// The load now and its curve.
fn load_lines(row: Row, w: i32, pane: bool, h: i32) -> Vec<Parts> {
    let load = row.load(); // the same number as in the list
    let color = crate::canvas::alarm(load, 8.0, 20.0, Color::Ok);
    let width = (w - 19).clamp(1, 60) as usize;
    let seen = lately(row.history(), 2 * width);
    let most = seen.iter().copied().fold(0.0, f64::max);
    if row.agent().is_some_and(|a| !a.found) {
        return vec![vec![part(2, tx("Load"), Color::Dim), part(17, "–", Color::Dim)]];
    }
    let mut now = vec![part(2, tx("Load"), Color::Dim), bold(17, percent(load), color)];
    if w >= PHONE {
        let time = lasted((seen.len() as f64 * EVERY) as i64);
        now.push(part(23, tf!("peak: %.0f%% in the last %s", most, time), Color::Dim));
    }
    let mut lines = vec![now];
    if most >= 5.0 {
        // A graph of nearly nothing says less than the numbers above.
        lines.extend(curve(seen, most.max(20.0), 17, width, if h >= 30 && !pane { 3 } else { 2 }, color));
        lines.push(vec![]);
    }
    lines
}

fn facts(a: &Agent) -> Vec<(&'static str, String, Color)> {
    let when = |yes: bool, text: String| if yes { text } else { String::new() };
    let and = tx(" and ");
    let shared: Vec<String> = a.shared.iter().map(|(path, names)| tf!("%s, also changed by %s", path, names.join(and))).collect();
    let plan = a.plan.as_ref().map_or(String::new(), |(done, all, now)| {
        tf!("%d of %d done", *done, *all) + &if now.is_empty() { String::new() } else { tf!(", now: %s", now) }
    });
    let cost = match a.today {
        _ if !a.priced => tx("unknown").into(),
        None => money(a.usd),
        Some(today) => {
            let subs = a.subs_usd.filter(|usd| *usd != 0.0).map_or(String::new(), |usd| tf!(", subagents' share %s", money(Some(usd))));
            tf!("%s, today %s%s", money(a.usd), money(Some(today)), subs)
        }
    };
    let subagents = match a.subagents.len() {
        _ if a.subs_total == 0 => String::new(),
        0 => tf!("none working, %d in total", a.subs_total),
        _ => String::new(), // they have a part of their own
    };
    let memory = gigabytes(a.mem) + if a.found { "" } else { tx(", incomplete: not all of its processes are known") };
    let (id, id_label) = if a.alone { (a.full.as_str(), tx("Session")) } else { (crate::paths::base_name(&a.id), tx("Paseo ID")) };
    let model = match &a.thinking {
        Some(level) => tf!("%s, thinking: %s", &a.model, level),
        None => a.model.clone(),
    };
    vec![
        (tx("Warning"), when(a.failing, tx("Most of its latest attempts failed").into()), Color::Bad),
        (tx("Memory"), memory, Color::Dim),
        (tx("Same file"), shared.join("; "), Color::Wait),
        (tx("To-do list"), plan, Color::Dim),
        (tx("Cost"), cost, Color::Dim),
        ("Model", model, Color::Dim),
        (tx("Context"), when(a.context != 0, tf!("%dk tokens", a.context / 1000)), Color::Dim),
        (tx("Subagents"), subagents, Color::Dim),
        (tx("Tools"), a.tools.join(", "), Color::Dim),
        (tx("Running services"), a.services.join(", "), Color::Dim),
        (id_label, id.into(), Color::Dim),
    ]
}

fn job_lines(row: Row, w: i32) -> Vec<Parts> {
    let line = |(name, cpu, mem, age): &(String, f64, f64, f64)| {
        let (long, size) = (lasted(*age as i64), gigabytes(*mem));
        let mut parts = if w >= 50 {
            vec![part(2, clip(name, w as usize - 34), Color::Plain), part(w - 18 - wide(&long), long, Color::Dim)]
        } else {
            vec![part(2, clip(name, (w - 24).max(1) as usize), Color::Plain)] // no room for how long
        };
        parts.extend(load(w - 26, *cpu, &[], 25.0));
        parts.push(part(w - 2 - wide(&size), size, Color::Dim));
        parts
    };
    row.jobs().iter().map(line).collect()
}

/// The latest steps first; the same step in a row once.
fn step_lines(a: &Agent, w: i32) -> Vec<Parts> {
    let (mut lines, mut last, mut before) = (vec![], None, None);
    for (at, tool, text) in a.steps.iter().rev() {
        let what = (action(tool, text), tidy(text));
        if before.as_ref() == Some(&what) {
            continue;
        }
        let at = at.as_deref().map(|at| clock::hour_minute(clock::moment(at))).unwrap_or_default();
        let time = part(2, if last.as_ref() == Some(&at) { "" } else { &at }, Color::Dim);
        if w < PHONE {
            lines.push(vec![time, part(9, what.0.as_str(), Color::Plain)]);
            if !what.1.is_empty() {
                lines.push(vec![part(9, what.1.as_str(), Color::Dim)]);
            }
        } else {
            let detail = clip(&what.1, (w - 43).max(8) as usize);
            lines.push(vec![time, part(12, clip(&what.0, 28), Color::Plain), part(41, detail, Color::Dim)]);
        }
        (last, before) = (Some(at), Some(what));
    }
    lines
}
