//! All about one row: what it says before what it uses.

use std::borrow::Cow;

use super::{EVERY, PHONE, Row, Screen, beside, colored, lately, text_lines, told, wrapped, wrapped_in};
use crate::canvas::{Canvas, Color, Part, Parts, bold, curve, heading, load, load_color, part, wide};
use crate::lang::{ago, gigabytes, lasted, money, percent, tx};
use crate::model::{Agent, Container, Health, View};
use crate::text::{clip, clip_path, fold, shorten};
use crate::words::{about, action, discreet, tidy};
use crate::{clock, tf};

impl Screen {
    pub(super) fn detail_view(&mut self, c: &mut Canvas, view: &View, row: Row) {
        let (h, w) = (c.grid.h, c.grid.w.min(240));
        // Only an agent has something to say.
        let (lines, asked, w) = match beside(w).filter(|_| row.agent().is_some()) {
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
                let uses = self.use_lines(view, row, right, false, h);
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
        keys.extend(self.visit_key(row.agent()));
        let seen = self.page(c, lines, &[], keys, w);
        self.saw(seen, row.agent().filter(|_| !asked.is_empty()).into_iter().flat_map(Agent::endings).map(|read| (asked.clone(), read)));
    }

    /// `w` columns wide, on a screen of `h` lines, and which of the lines are what it left the user with. In the pane, beside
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
        let uses = self.use_lines(view, row, w, pane, h);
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
            lines.extend(colored(&text, &request.tool, w).into_iter().map(|(line, color)| vec![part(2, line, color)]));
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
        // Both above what may not fit beside the list.
        if a.left() > 0 {
            let all = a.plan.as_ref().map_or(0, |(_, all, _)| *all);
            let steps: Vec<String> = a.unfinished.iter().take(if pane { 5 } else { usize::MAX }).map(|name| format!("· {name}")).collect();
            lines.extend(head(tx("LEFT ON ITS LIST"), &tf!("%d of %d done", all - a.left() as i64, all)));
            asked = if asked.is_empty() { lines.len() } else { asked.start }..lines.len() + 1;
            lines.extend(text_lines(2, told(2, &steps.join("\n"), usize::MAX, w), Color::Plain));
            if a.left() > steps.len() {
                lines.push(vec![part(2, format!("+{}", a.left() - steps.len()), Color::Dim)]);
            }
        }
        if !a.subagents.is_empty() {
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

    /// `3 / 12`: which row of the list it is, if there are others.
    fn place_of(&self, view: &View, row: Row) -> String {
        let rows = self.rows_here(view);
        let at = rows.iter().position(|other| other.id() == row.id()).filter(|_| rows.len() > 1);
        at.map_or(String::new(), |at| format!("{} / {}", at + 1, rows.len()))
    }

    fn title_lines(&self, row: Row, w: i32, pane: bool, place: Part) -> Vec<Parts> {
        let whole_line = w < PHONE || pane; // the name gets it
        let room = w - 6 - wide(&place.text);
        let Row::Agent(a) = row else {
            let explained = text_lines(2, wrapped_in(2, &about_load(row), 5, w), Color::Dim);
            let from = Some(row.machine().to_owned()).filter(|machine| !machine.is_empty());
            let title = if whole_line {
                let name = from.map_or(row.name().to_owned(), |machine| format!("{} · {machine}", row.name()));
                vec![bold(2, shorten(&name, room as usize), Color::Plain), place]
            } else {
                self.name_line(row.name(), from, room, place)
            };
            return [title].into_iter().chain(explained).collect();
        };
        let program = crate::words::program_of(a);
        let only = if a.watch_only { format!(" ({})", tx("watch only")) } else { String::new() };
        let from = a.project.clone() + &a.at_machine() + &only + &if program.is_empty() { program } else { format!(" · {program}") };
        let mut lines = if whole_line {
            vec![vec![bold(2, shorten(&a.name, room as usize), Color::Plain), place], vec![part(2, from, Color::Dim)]]
        } else {
            vec![self.name_line(&a.name, Some(from), room, place)]
        };
        let (text, since) = self.doing(a);
        let active = ago(a.quiet);
        let since = if since.is_empty() { tx("last active ").to_owned() + &active } else { since.into() };
        // Whole or not at all.
        let since = [since, active].into_iter().find(|since| 6 + wide(text) + wide(since) < w - 1).unwrap_or_default();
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
        let (mut lines, slow) = (vec![heading(row.name(), Color::Head, row.machine(), w)], self.is_slow(row));
        let Row::Agent(a) = row else {
            lines.extend(text_lines(2, wrapped(2, &about_load(row), 2, w), Color::Plain));
            let more = if row.containers().is_empty() {
                job_lines(row, w, slow)
            } else {
                container_lines(row.containers().iter(), true, fit_beside(row.containers(), 2, w), 2, w, slow)
            };
            lines.extend(more.into_iter().take(4));
            return lines;
        };
        let (left, count) = (a.unfinished.join(" · "), lines.len());
        let said = [(tx("Asks for"), &a.question), (tx("Asks you"), &a.asks), (tx("Reply"), &a.note), (tx("Task"), &a.task)];
        let said = said.into_iter().find(|(_, text)| !text.is_empty());
        for (label, text, most) in [(tx("To do"), &left, 2)].into_iter().chain(said.map(|(label, text)| (label, text, 3))) {
            for (i, text) in wrapped(12, text, most, w).into_iter().enumerate().filter(|(_, text)| !text.is_empty()) {
                lines.push(vec![part(2, if i == 0 { label } else { "" }, Color::Dim), part(12, text, Color::Plain)]);
            }
        }
        if lines.len() > count {
            lines.push(vec![]);
        }
        lines.extend(step_lines(a, w).into_iter().take(4));
        lines
    }

    /// What it uses, its jobs and its containers.
    fn use_lines(&self, view: &View, row: Row, w: i32, pane: bool, h: i32) -> Vec<Parts> {
        let (mut lines, slow): (Vec<Parts>, bool) = (vec![], self.is_slow(row));
        if row.agent().is_some() || row.is_known() {
            lines.extend([vec![], heading(tx("RESOURCES"), Color::Head, "", w)]);
            lines.extend(load_lines(row, w, pane, h, slow));
        }
        let containers = row.containers();
        let facts = match row {
            Row::Agent(a) => facts(a),
            Row::Other(o) if row.is_known() => vec![(tx("Memory"), gigabytes(o.mem), Color::Dim)],
            Row::Other(_) => vec![],
        };
        for (label, text, color) in facts {
            let x = 17.max(3 + wide(label));
            for (i, text) in wrapped_in(x, &text, 3, w).into_iter().enumerate() {
                lines.push(vec![part(2, if i == 0 { label } else { "" }, color), part(x, text, Color::Plain)]);
            }
        }
        if let (Row::Other(o), Some(line)) = (row, lines.last_mut()) {
            // The rest is Docker's own, which stopping them does not give back.
            let theirs = containers.iter().map(|c| c.mem).sum::<Option<f64>>().unwrap_or(0.0);
            if (0.05..o.mem).contains(&theirs) && w >= PHONE {
                line.push(part(26, tf!("containers: %s", gigabytes(theirs)), Color::Dim));
            }
        }
        // The processes that run containers tell nothing that these do not.
        if !row.jobs().is_empty() && (row.agent().is_some() || containers.is_empty()) {
            lines.extend(head_of_columns(if row.agent().is_some() { tx("RUNNING JOBS") } else { tx("PROCESSES") }, w));
            lines.extend(job_lines(row, w, slow));
        }
        if !containers.is_empty() {
            lines.extend(head_of_columns(tx("CONTAINERS"), w));
        }
        if row.agent().is_some() {
            lines.extend(container_lines(containers.iter(), false, fit_beside(containers, 2, w), 2, w, slow));
            return lines;
        }
        let beside = fit_beside(containers, 4, w);
        for (i, (users, some)) in by_users(containers).into_iter().enumerate() {
            if i > 0 {
                lines.push(vec![]);
            }
            let (name, (more, since)) = match users {
                [] => (tx("No known agent").to_owned(), ("", tx("yours, or left behind").into())),
                // Whether it is done tells whether it still needs them.
                [name] => (name.clone(), self.does(view, row, name)),
                _ => (users.join(tx(" and ")), ("", "".into())),
            };
            let name = clip(&name, (w - 4).max(1) as usize).into_owned();
            let (x, room) = (4 + wide(&name), w - 6 - wide(&name));
            let all = [more, &since].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(", ");
            let more = if wide(&all) <= room { all } else { clip(if room < 6 { "" } else { more }, room as usize).into_owned() };
            lines.push(vec![bold(2, name, Color::Plain), part(x, more, Color::Dim)]);
            lines.extend(container_lines(some.into_iter(), users.is_empty(), beside, 4, w, slow));
        }
        lines
    }

    /// What the agent of this name does, on the computer of this row, and since when.
    fn does<'a>(&self, view: &'a View, row: Row, name: &str) -> (&'a str, Cow<'a, str>) {
        let is_it = |a: &&Agent| Row::Agent(a).machine() == row.machine() && a.called(&view.now.agents) == name;
        view.now.agents.iter().find(is_it).map_or(("", "".into()), |a| self.doing(a))
    }
}

/// A section title with the names of the columns below it, each ending where its numbers do.
fn head_of_columns(text: &str, w: i32) -> [Parts; 2] {
    let mut columns = vec![(w - 11, tx("Load")), (w - 2, tx("Memory"))];
    if w >= 50 {
        columns.insert(0, (w - 18, tx("Time")));
    }
    let (from, until) = (3 + wide(text), columns[0].0 - wide(columns[0].1) - 1);
    let mut parts = vec![bold(2, text, Color::Head), part(from, "─".repeat((until - from).max(0) as usize), Color::Line)];
    parts.extend(columns.into_iter().map(|(end, name)| part(end - wide(name), name, Color::Dim)));
    [vec![], parts]
}

fn about_load(row: Row) -> String {
    if row.containers().is_empty() {
        return about(row.name()).into();
    }
    let what = tx("Containers can keep running after the agent that started them is done. ").to_owned();
    what + &match row.machine() {
        "" => tx("To stop one: docker stop NAME").into(),
        machine => tf!("To stop one on %s: docker stop NAME", machine),
    }
}

/// Containers under those who use them, and last what nobody here is known to use.
fn by_users(all: &[Container]) -> Vec<(&[String], Vec<&Container>)> {
    let mut groups: Vec<(&[String], Vec<&Container>)> = vec![];
    for c in all {
        match groups.iter_mut().find(|(users, _)| *users == c.used_by) {
            Some((_, some)) => some.push(c),
            None => groups.push((&c.used_by, vec![c])),
        }
    }
    groups.sort_by_key(|(users, _)| users.is_empty());
    groups
}

/// `2 containers for Offline checkout, 1 other`: what runs in Docker and for whom, in so many columns. Empty for other rows.
pub(super) fn in_docker(row: Row, room: i32) -> String {
    let containers = |n: usize| if n == 1 { tx("1 container").to_owned() } else { tf!("%d containers", n) };
    let mut groups = by_users(row.containers());
    let others = match groups.pop_if(|(users, _)| users.is_empty()).map_or(0, |(_, some)| some.len()) {
        n if groups.is_empty() => return if n == 0 { String::new() } else { tf!("%s, no known agent", containers(n)) },
        0 => String::new(),
        1 => tx(", 1 other").to_owned(),
        n => tf!(", %d others", n),
    };
    let told = |(i, (users, some)): (usize, &(&[String], Vec<&Container>))| {
        let users = users.join(tx(" and "));
        if i == 0 { tf!("%s for %s", containers(some.len()), users) } else { tf!("%d for %s", some.len(), users) }
    };
    let told = groups.iter().enumerate().map(told).collect::<Vec<_>>().join(", ");
    let left = room - wide(&others);
    let mut users: Vec<&String> = groups.iter().flat_map(|(users, _)| *users).collect();
    users.sort();
    users.dedup();
    if wide(&told) > left && users.len() > 1 {
        let count = groups.iter().map(|(_, some)| some.len()).sum();
        return tf!("%s for %d agents", containers(count), users.len()) + &others;
    }
    clip(&told, left.max(1) as usize).into_owned() + &others
}

/// How a container is, or whose it is if nothing around it tells that: `alone`.
fn state_of(c: &Container, alone: bool) -> (String, Color) {
    match c.health {
        Health::Fine if alone && !c.used_by.is_empty() => (c.used_by.join(", "), Color::Dim),
        Health::Fine if alone && !fold(&c.name).contains(&fold(&c.project)) => (c.project.clone(), Color::Dim),
        Health::Fine => (String::new(), Color::Dim),
        Health::Starting => (tx("starting").into(), Color::Dim),
        Health::Unhealthy => (tx("unhealthy").into(), Color::Wait),
        Health::Restarting => (tx("keeps restarting").into(), Color::Wait),
        Health::Paused => (tx("paused").into(), Color::Dim),
    }
}

/// Each container from column `x` on: `shop-db-1 · postgres:17  unhealthy` and its numbers.
fn container_lines<'a>(all: impl Iterator<Item = &'a Container>, alone: bool, beside: bool, x: i32, w: i32, slow: bool) -> Vec<Parts> {
    let mut lines = vec![];
    for c in all {
        let ((state, color), numbers, is_well) = (state_of(c, alone), (c.cpu, c.mem, c.age), c.health == Health::Fine);
        // The first letters of an image tell nothing.
        let is_told = |room: i32| room >= wide(&c.image).min(6);
        if beside {
            let room = room_for_names(x, w);
            let left = room - wide(&c.name) - 3 - if is_well { 0 } else { 2 + wide(&state) };
            let what = if is_told(left) { format!("{} · {}", c.name, clip(&c.image, left as usize)) } else { c.name.clone() };
            let after = 2 + wide(&what);
            let mut line = job_line(&what, numbers, Color::Plain, x, w, slow);
            if after + wide(&state) <= room {
                line.push(part(x + after, state, color));
            }
            lines.push(line);
        } else {
            let (name, after) = (part(x, clip(&c.name, (w - x - 2) as usize), Color::Plain), x + 2 + wide(&c.name));
            if after + wide(&state) <= w - 2 {
                lines.push(vec![name, part(after, state, color)]);
            } else {
                lines.push(vec![name]);
                lines.extend((!is_well).then(|| vec![part(x + 2, state, color)]));
            }
            let image = if is_told(room_for_names(x + 2, w)) { &c.image } else { "" };
            lines.push(job_line(image, numbers, Color::Dim, x + 2, w, slow));
        }
    }
    lines
}

/// Whether the names of all stand whole beside their numbers, with what is wrong: by its name one can stop a container.
fn fit_beside(all: &[Container], x: i32, w: i32) -> bool {
    all.iter().all(|c| {
        let wrong = if c.health == Health::Fine { 0 } else { 2 + wide(&state_of(c, false).0) };
        wide(&c.name) + wrong <= room_for_names(x, w)
    })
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
fn load_lines(row: Row, w: i32, pane: bool, h: i32, slow: bool) -> Vec<Parts> {
    let load = row.load(); // the same number as in the list
    let color = load_color(load, slow);
    let width = (w - 19).clamp(1, 60) as usize;
    let seen = lately(row.history(), 2 * width);
    let most = seen.iter().copied().fold(0.0, f64::max);
    if !row.is_known() {
        return vec![vec![part(2, tx("Load"), Color::Dim), part(17, "–", Color::Dim)]];
    }
    let mut now = vec![part(2, tx("Load"), Color::Dim), bold(17, percent(load), color)];
    if w >= PHONE {
        let time = lasted((seen.len() as f64 * EVERY) as i64);
        now.push(part(26, tf!("peak: %.0f%% in the last %s", most, time), Color::Dim));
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
    // What is left of it stands above, with how much that is.
    let plan = a.plan.as_ref().filter(|_| a.left() == 0).map_or(String::new(), |(done, all, now)| {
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

fn job_lines(row: Row, w: i32, slow: bool) -> Vec<Parts> {
    row.jobs().iter().map(|(name, cpu, mem, age)| job_line(name, (Some(*cpu), Some(*mem), *age), Color::Plain, 2, w, slow)).collect()
}

fn job_line(name: &str, (cpu, mem, age): (Option<f64>, Option<f64>, f64), color: Color, x: i32, w: i32, slow: bool) -> Parts {
    let (long, size) = (lasted(age as i64), mem.map_or("–".into(), gigabytes));
    let mut parts = vec![part(x, clip(name, room_for_names(x, w) as usize), color)];
    if w >= 50 {
        parts.push(part(w - 18 - wide(&long), long, Color::Dim));
    }
    parts.extend(cpu.map_or_else(|| vec![part(w - 12, "–", Color::Dim)], |cpu| load(w - 26, cpu, &[], 25.0, slow)));
    parts.push(part(w - 2 - wide(&size), size, Color::Dim));
    parts
}

/// From column `x` to the numbers; in a narrow window there is none that tells how long.
fn room_for_names(x: i32, w: i32) -> i32 {
    (w - x - if w >= 50 { 32 } else { 22 }).max(1)
}

/// The latest steps first; the same step in a row once.
fn step_lines(a: &Agent, w: i32) -> Vec<Parts> {
    let (mut lines, mut last, mut before) = (vec![], None, None);
    // What it asks for is not done yet.
    let asks = |text: &str| a.doing == tx("Needs your permission") && !text.is_empty() && a.question.contains(text);
    for (i, (at, tool, text)) in a.steps.iter().rev().enumerate() {
        let waits = i == 0 && asks(text);
        let what = (if waits { a.doing.clone() } else { action(tool, text) }, tidy(text));
        if before.as_ref() == Some(&what) {
            continue;
        }
        let color = if waits { Color::Bad } else { Color::Plain };
        let at = at.as_deref().map(|at| clock::hour_minute(clock::moment(at))).unwrap_or_default();
        let time = part(2, if last.as_ref() == Some(&at) { "" } else { &at }, Color::Dim);
        if w < PHONE {
            lines.push(vec![time, part(9, what.0.as_str(), color)]);
            if !what.1.is_empty() {
                lines.push(vec![part(9, clip_path(&what.1, (w - 11) as usize), Color::Dim)]);
            }
        } else {
            let detail = clip_path(&what.1, (w - 43).max(8) as usize);
            lines.push(vec![time, part(12, clip(&what.0, 28), color), part(41, detail, Color::Dim)]);
        }
        (last, before) = (Some(at), Some(what));
    }
    lines
}
