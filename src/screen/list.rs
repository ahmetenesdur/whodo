//! The list as a table, with the details of the selected row beside or below it.

use super::details::in_docker;
use super::header::Signs;
use super::street::{self, Street};
use super::{Group, Key, Row, SPLIT, Screen, Section, TALL, header, lately, left_of, wrapped};
use crate::canvas::{Canvas, Color, Parts, Style, heading, load, part, wide};
use crate::lang::{ago, capital, gigabytes, money, tx};
use crate::model::{Agent, View};
use crate::text::{clip, first, fold, shorten, visible};
use crate::words::{alarms, briefly, job_goes_on, split_time};
use crate::{clock, tf};

/// How wide the list is in a window of `w` columns with the details beside it.
pub(super) fn width(w: i32) -> i32 {
    (w.min(240) * 3 / 5).clamp(84, 140)
}

/// A line of the table.
enum Line<'a> {
    Parts(Parts),
    /// Whether what it asks for stands below.
    Row(Row<'a>, bool),
    /// What the row above asks for, where it needs more than its line, and whether that is the selected one.
    More(String, bool),
}

/// Where the columns are; 0 for one that is left out.
struct Table {
    w: i32,
    wide: bool,
    /// Whether there are several.
    projects: bool,
    cost: bool,
    /// The columns that memory and load end before and begin at.
    memory_end: i32,
    memory: bool,
    load: i32,
    /// Where the words on what an agent does have to end.
    until: i32,
    name_w: i32,
    project_w: i32,
    machine_w: i32,
}

impl Table {
    /// name | project | machine | doing | how long | load | memory | cost; narrow windows drop cost, project and the small
    /// graph.
    /// `known`: all who are ever in the list, so that the columns stay where they are while the user searches.
    fn new(view: &View, known: &[&Agent], w: i32, sort: usize) -> Table {
        // In a narrow list the project is left to the details, so that the names have room; one project for all tells nothing.
        // With several machines, which one matters more than the project, and in a narrow window more than the memory. What
        // the list is sorted by is always there.
        let first = view.now.agents.first().map(|a| &a.project);
        let projects = view.now.agents.iter().any(|a| Some(&a.project) != first);
        let names = || view.machines.iter().map(|m| wide(&m.name));
        let several = !view.machines.is_empty();
        let (wide_one, all, by_cost) = (w >= 100, w >= 112, sort == 2);
        let cost = all || by_cost;
        let memory = (!several || w >= 90) && (all || !by_cost);
        let memory_end = w - if cost { 12 } else { 2 };
        let load = memory_end - if memory { 9 } else { 0 } - 15;
        let until = if wide_one { load } else { load + 10 };
        let project_w = if projects && if several { all } else { wide_one } {
            let most = if w >= 120 { 22 } else { 16 };
            known.iter().map(|a| wide(&a.project)).chain([wide(tx("Project ▴"))]).max().unwrap_or(0).min(most) + 2
        } else {
            0
        };
        let longest = known.iter().map(|a| wide(&a.name)).max().unwrap_or(0).max(20);
        let title = wide(if sort == 3 { tx("Machine ▴") } else { tx("Machine") });
        let machine_w = if several && w >= 76 { (names().max().unwrap_or(0).max(title) + 2).min(18) } else { 0 };
        let rest = match (wide_one, machine_w) {
            (true, _) => 36,
            (_, 0) => 35,
            _ => 32,
        };
        let name_w = longest.min(until - 4 - project_w - machine_w - rest).max(8);
        Table { w, wide: wide_one, projects, cost, memory_end, memory, load, until, name_w, project_w, machine_w }
    }

    fn project(&self) -> i32 {
        6 + self.name_w
    }
    fn machine(&self) -> i32 {
        self.project() + self.project_w
    }
    fn doing(&self) -> i32 {
        self.machine() + self.machine_w
    }

    /// What an agent asks or has left, if its line has no room for all of it.
    fn cut(&self, a: &Agent) -> Option<String> {
        let (text, since) = split_time(&a.doing);
        let seen = if a.lost { 2 + wide(&tf!("last seen %s", "00:00")) } else { 0 };
        let (line, rest) = match a.group {
            Group::Needs => (wide(text) + 2 + wide(&a.question) + seen, a.question.clone()),
            _ if a.left() > 0 && a.asks.is_empty() => (wide(&left_of(a)) + 2 + wide(since), a.unfinished.join(" · ")),
            _ => (wide(tx("Asks: %s")) - 2 + wide(&a.asks), a.asks.clone()),
        };
        (!rest.is_empty() && (job_goes_on(a) || line > self.until - self.doing() - 1)).then_some(rest)
    }

    fn titles(&self, c: &mut Canvas, y: i32, sort: usize) {
        // By name they stand only within their project, which may have no column here.
        let by_project = tx("Agent, by project ▴");
        let agent = match () {
            () if sort != 0 || self.project_w > 0 => "Agent",
            () if !self.projects => "Agent ▴",
            () if wide(by_project) <= self.name_w + 1 => by_project,
            () => "Agent",
        };
        c.put(y, 4, agent, Color::Dim);
        if self.project_w > 0 {
            c.put(y, self.project(), if sort == 0 { tx("Project ▴") } else { tx("Project") }, Color::Dim);
        }
        if self.machine_w > 0 {
            c.put(y, self.machine(), if sort == 3 { tx("Machine ▴") } else { tx("Machine") }, Color::Dim);
        }
        c.put(y, self.doing(), tx("Doing"), Color::Dim);
        c.put_right(y, self.load + 15, if sort == 1 { tx("▾ Load") } else { tx("Load") }, Color::Dim);
        if self.memory {
            c.put_right(y, self.memory_end, tx("Memory"), Color::Dim);
        }
        if self.cost {
            c.put_right(y, self.w - 2, if sort == 2 { tx("▾ Cost") } else { tx("Cost") }, Color::Dim);
        }
    }
}

impl Screen {
    /// The street with the houses of each computer apart, and the lines that stand below them, if all that has room in columns 2 to
    /// `end`. `tries`: how much is to stand there, the most first.
    fn by_computer<'a>(&self, view: &'a View, end: i32, high: i32, tries: &[Signs]) -> Option<(Street<'a>, Vec<Parts>)> {
        if view.machines.is_empty() || high == 0 {
            return None;
        }
        let (street, signs) = tries.iter().find_map(|signs| {
            // (columns between two computers, and of a house at least)
            let (between, least) = match signs {
                Signs::All(_) => (4, 4),
                Signs::Loads => (4, 3),
                Signs::Names => (3, 2), // in one row they would be as narrow
            };
            let widths: Vec<i32> = view.machines.iter().map(|m| header::sign_width(m, *signs)).collect();
            let street = self.street(Some(view), &widths, between, end, high);
            street.is_roomy(least).then_some((street, *signs))
        })?;
        let chosen = view.now.agents.iter().find(|a| Some(&a.id) == self.selected.as_ref()).and_then(|a| a.machine.as_ref());
        let lines = header::signs(view, signs, &street.quarters, end, chosen);
        Some((street, lines))
    }

    pub(super) fn list_view(&mut self, c: &mut Canvas, view: &View) {
        let h = c.grid.h;
        let full = c.grid.w.min(240);
        let split = full >= SPLIT && h >= 20;
        // The list keeps the room it needs, the rest shows the selected row.
        let w = if split { width(full) } else { full };
        self.first_line(c, view, full);
        // At the bottom are the keys, and above them the computers, unless they have a place beside the list. The windows of
        // the agents stand on that, and also on a question. A very low window has no line to spare for them.
        let mut high = street::high(h);
        // With several computers what there is to say about each stands below its houses, if that has room.
        let tries: &[Signs] = match () {
            () if split => &[Signs::Loads, Signs::Names], // how each of them is stands beside the list
            () if h < TALL => &[Signs::Loads],
            () => &[Signs::All(4), Signs::Loads, Signs::Names], // it stands below them then
        };
        let computers = self.by_computer(view, w - 2, high, tries);
        let status = match &computers {
            _ if split => vec![],
            Some((_, signs)) => header::below_signs(view, signs.clone(), full, h),
            None => header::status_lines(view, full, if h >= TALL { h / 4 } else { 1 }),
        };
        let mut start = if h >= 20 { 2 } else { 1 };
        // Right below the windows the figures would pass for what the windows measure.
        let figures = h - 1 - status.len() as i32;
        let apart = i32::from(!split && h >= 40 && computers.is_none());
        let mut ground = figures.min(h - 2).min(h - self.ask_lines(h, c.grid.w)) - if self.ask.is_none() { apart } else { 0 };
        if high == 0 {
            ground = h - 1;
            c.parts(start, &status.first().cloned().unwrap_or_default());
            self.key_on_tap(start, w, Key::Char('o'));
            start += 1;
        } else if self.ask.is_none() {
            for (y, line) in (figures..).zip(&status) {
                c.parts(y, line);
                self.key_on_tap(y, w, Key::Char('o'));
            }
        }
        if ground - high - start < 8 {
            high = 0; // a long question needs the room
        }
        let floor = ground - high - 1; // tells how much of the list is below
        if split {
            c.edge = Some(w);
        }
        let mut y = self.notes(c, view, start, w, start);

        let shown = self.agents(view);
        let known: Vec<&Agent> = shown.iter().copied().chain(self.everybody(view)).collect();
        let table = Table::new(view, &known, w, self.sort(view));
        table.titles(c, y, self.sort(view));
        y += 1;
        let mut lines: Vec<Line> = vec![];
        for section in Section::ALL {
            if let Some(title) = self.heading_of(view, section, &shown, w) {
                lines.push(Line::Parts(title));
                for a in shown.iter().filter(|a| self.section(a) == section) {
                    let selected = Some(&a.id) == self.selected.as_ref();
                    // A question that is cut says nothing. The selected one stands beside the list where there is room for that.
                    let most = match section {
                        _ if selected => 3 * usize::from(!split),
                        Section::Maybe => 2 * usize::from(h >= 20),
                        Section::Unfinished => usize::from(h >= 20),
                        _ => 0,
                    };
                    let asked = table.cut(a).filter(|_| most > 0);
                    lines.push(Line::Row(Row::Agent(a), asked.is_some()));
                    let asked = asked.map(|asked| wrapped(table.doing(), &asked, most, w)).unwrap_or_default();
                    lines.extend(asked.into_iter().map(|text| Line::More(text, selected)));
                }
                lines.push(Line::Parts(vec![]));
            }
        }
        if let Some(text) = self.nobody(view, &shown) {
            lines.extend(wrapped(2, &text, 5, w).into_iter().map(|line| Line::Parts(vec![part(2, line, Color::Plain)])));
            if self.query.is_empty() {
                lines.push(Line::Parts(vec![]));
            }
        }
        let others = self.others(view);
        if !others.is_empty() {
            lines.push(Line::Parts(heading(tx("OTHER LOAD"), Color::Dim, "", w)));
            lines.extend(others.iter().map(|row| Line::Row(*row, false)));
        }
        lines.pop_if(|line| matches!(line, Line::Parts(parts) if parts.is_empty()));
        // One scale for all rows.
        let loads = shown.iter().map(|a| Row::Agent(a)).chain(others.iter().copied());
        let peak = loads.flat_map(|row| lately(row.history(), 10)).copied().fold(25.0, f64::max);

        let (room, count) = ((floor - y).max(1), lines.len() as i32);
        let is_row = |line: &Line| matches!(line, Line::Row(..));
        let is_title = |line: &Line| matches!(line, Line::Parts(parts) if !parts.is_empty());
        let first_row = lines.iter().position(is_row);
        let chosen = lines.iter().position(|line| matches!(line, Line::Row(row, _) if Some(row.id()) == self.selected.as_deref()));
        let at = chosen.unwrap_or(0) as i32;
        let more = lines.iter().filter(|line| matches!(line, Line::More(_, true))).count() as i32;
        // What comes next is in sight before the user gets there.
        let spare = ((room - 1 - more) / 2).clamp(0, 3);
        self.top = if first_row.is_some_and(|first| at == first as i32) {
            0
        } else {
            self.top.max(at + more + spare - room + 1).min(at - spare).min(count - room).max(0)
        };
        // The title of a group stays in the first line while its rows go. Below it stands neither the rest of a question whose row is
        // gone, nor the end of the group.
        let is_blank = |line: &Line| matches!(line, Line::Parts(parts) if parts.is_empty());
        let is_rest = |line: &Line| is_blank(line) || matches!(line, Line::More(..));
        let begins_badly = |top: usize| is_blank(&lines[top]) || !is_title(&lines[top]) && lines.get(top + 1).is_some_and(is_rest);
        while self.top > 0 && self.top + 1 < at && begins_badly(self.top as usize) {
            self.top += 1;
        }
        // The windows stand below, and what is written over them counts more.
        if high > 0 {
            match &computers {
                Some((street, signs)) => {
                    self.build(c, street, ground);
                    signs.iter().filter(|_| split).take(1).for_each(|line| c.parts(ground, line));
                }
                None => self.build(c, &self.street(Some(view), &[], 0, w - 2, high), ground),
            }
        }
        // How many rows follow, not how many lines. A title without any of its rows tells nothing.
        let mut end = ((self.top + room) as usize).min(lines.len());
        while end < lines.len() && end > 0 && matches!(lines[end - 1], Line::Parts(_)) {
            end -= 1;
        }
        let after = lines[end..].iter().filter(|line| is_row(line)).count() as i32;
        let top = self.top as usize;
        let stays = if at > self.top && !matches!(lines[top], Line::Parts(_)) { lines[..top].iter().rposition(is_title) } else { None };
        let before = lines[..top + usize::from(stays.is_some())].iter().filter(|line| is_row(line)).count() as i32;
        let id_of = |line: &Line| match line {
            Line::Row(row, _) => Some(row.id().to_owned()),
            _ => None,
        };
        let mut in_sight = lines[top + usize::from(stays.is_some())..end].iter().filter_map(id_of);
        self.edges = in_sight.next().map(|first| (first.clone(), in_sight.next_back().unwrap_or(first)));
        for (i, line) in lines.iter().enumerate().take(end).skip(top) {
            match stays.filter(|_| i == top).map_or(line, |title| &lines[title]) {
                Line::Parts(parts) => c.parts(y, parts),
                Line::Row(row, apart) => {
                    self.row(c, y, *row, &table, peak, *apart);
                    self.open_on_tap(y, w, row.id());
                }
                Line::More(text, selected) => {
                    c.lit = *selected;
                    if c.lit {
                        c.put(y, 1, &" ".repeat((w - 2).max(0) as usize), Color::Plain);
                        c.put(y, 1, "▌", Color::Head);
                    }
                    c.draw(y, table.doing(), text, Style { bold: c.lit, ..Style::default() }, None);
                    c.lit = false;
                }
            }
            // Behind a title there is room for it.
            if i == top && before > 0 && (stays.is_some() || is_title(line)) {
                let text = format!(" {}", tf!("↑ %d more", before));
                c.put_right(y, w - 2, &text, Color::Dim);
            }
            y += 1;
        }
        let below = if after > 0 { super::below(after) } else { String::new() };
        // The roof of a high window reaches up there.
        let is_free = |end: i32| {
            let row = c.grid.row(floor);
            (end - wide(&below) - 1..end + 1).all(|x| row.get(x as usize).is_none_or(|cell| cell.sign[0] == ' '))
        };
        let end = (wide(&below) + 2..w - 1).rev().find(|end| is_free(*end)).unwrap_or(w - 2);
        c.put_right(floor, end, &below, Color::Dim);
        // A low window has a line for the notes below the first one, a very low one only there.
        let (y, end) = if h >= 20 { (1, w - 2) } else { (floor, w - 2 - wide(&below)) };
        self.last_note(c, view, y, end, w);
        let chosen = chosen.map(|i| match &lines[i] {
            Line::Row(row, _) => *row,
            _ => unreachable!("only rows are chosen"),
        });
        c.edge = None;
        if split {
            let below = self.computers(c, view, start, w + 3, full - 2) + 1;
            self.pane(c, view, chosen, (start, below), w, full);
        } else if let Some(row) = chosen {
            self.peek(c, row, w, room - count, 8, floor + 2);
        }
        let agent = chosen.and_then(Row::agent);
        let typed = match &self.naming {
            Some(name) => {
                let save = if name.is_empty() { tx("save: no name") } else { tx("save") };
                Some((name, tx("The cat's name:"), vec![], vec![("", super::used(name)), ("Enter", save.to_owned())]))
            }
            None if self.typing => {
                let (found, all) = (shown.len() + others.len(), view.now.agents.len() + view.now.others.len());
                let keys = vec![("", tf!("found: %d / %d", found, all)), ("Enter", tx("done").into())];
                let hints = vec![tx("name, project, machine, activity or tool"), tx("name, project, activity")];
                Some((&self.query, tx("Search:"), hints, keys))
            }
            None => None,
        };
        if let Some((text, label, hints, mut keys)) = typed {
            keys.push(("Esc", tx("cancel").into()));
            let room = super::width_of_keys(&keys);
            let x = text.draw(c, h - 1, 2, label, &hints, w - 2 - room - 3);
            return self.keys_from(c, x + 3, &keys);
        }
        let mut keys = vec![];
        if !self.query.is_empty() {
            keys.push(("Esc", tf!("clear search (%s)", shorten(&visible(&self.query), 20).as_ref())));
        }
        if chosen.is_some() {
            keys.push(("Enter", tx("details").into()));
        }
        // What is wrong with a computer stands there. The last keys go first where there is no room for all.
        let is_ill = view.machines.iter().any(header::ill);
        let overview = || ("o", tx("overview").to_owned());
        keys.extend(is_ill.then(overview));
        keys.extend(self.agent_keys(agent));
        if !keys.iter().any(|(key, _)| *key == "a") && self.who_asks().is_some() {
            keys.insert(usize::from(!self.query.is_empty()), ("a", tx("allow or deny").into()));
        }
        // One in a terminal can only be answered there; for others that is one way of several.
        let (only, other) =
            if agent.is_some_and(|a| a.takes_orders()) { (None, self.visit_key(agent)) } else { (self.visit_key(agent), None) };
        keys.extend(only);
        let before = ("w", tx("before you go").to_owned());
        keys.extend((!is_ill).then(overview));
        keys.extend([before, ("/", tx("search").into())]);
        keys.extend(other);
        keys.extend([("q", tx("quit").into()), ("?", tx("all keys").into())]);
        self.footer(c, keys);
    }

    /// What is worth a line above the list; returns the line after it.
    fn notes(&self, c: &mut Canvas, view: &View, mut y: i32, w: i32, start: i32) -> i32 {
        let h = c.grid.h;
        let notes = alarms(view);
        let limit = if h < 14 { 1 } else { 3 };
        // In a low window only the urgent ones stand above those who need the user.
        let notes: Vec<_> = notes.iter().filter(|note| h >= TALL || note.urgent).collect();
        for (i, note) in notes.iter().take(limit).enumerate() {
            let color = if note.urgent { Color::Bad } else { Color::Wait };
            c.put_bold(y, 2, "!", color);
            c.draw(y, 4, &note.what, Style { bold: true, ..Style::default() }, Some(w - 48));
            let x = 6 + wide(&note.what).min(w - 48);
            let more = if i == limit - 1 && notes.len() > limit { tf!("and %d more", notes.len() - limit) } else { String::new() };
            let text = note.in_columns(w - 2 - x - if more.is_empty() { 0 } else { wide(&more) + 2 });
            c.put(y, x, text, color);
            c.put(y, x + wide(text) + 2, &more, Color::Dim);
            y += 1;
        }
        if self.welcome && !view.now.agents.is_empty() {
            let text = if h >= 20 {
                tx(
                    "Welcome. Each window below is an agent. When one needs you, its light goes on and Nochka, the cat, sits there. ↑ ↓ and Enter show details, ? is help.",
                )
            } else {
                tx("Welcome. Select an agent with ↑ ↓ and press Enter for details. Press ? for help.")
            };
            for line in wrapped(2, text, 2, w) {
                c.put(y, 2, &line, Color::Head);
                y += 1;
            }
        }
        let since = self.absent().filter(|_| h >= TALL);
        let ended = since.map_or(0, |since| self.ended(view, since).len());
        if let Some(since) = since.filter(|_| ended > 0) {
            // Who is stuck stands in the first line, for as long as it lasts.
            let text = tf!("%d finished since you last looked", ended);
            c.put_bold(y, 2, "✓", Color::Ok);
            c.put(y, 4, &text, Color::Plain);
            c.put(y, 6 + wide(&text), &ago((clock::now() - since) as i64), Color::Dim);
            y += 1;
        }
        y + i32::from(y > start && h >= 20)
    }

    /// In a low window the rest of the notes has one line, up to column `end`; the overview tells more.
    pub(super) fn last_note(&mut self, c: &mut Canvas, view: &View, y: i32, end: i32, w: i32) {
        if c.grid.h >= TALL {
            return;
        }
        let notes: Vec<_> = alarms(view).into_iter().filter(|note| !note.urgent).collect();
        let ended = self.absent().map_or(0, |since| self.ended(view, since).len());
        let mut ended = if ended > 0 { tf!("%d finished", ended) } else { String::new() };
        if notes.first().is_some_and(|note| 4 + wide(&note.what) + 5 + wide(&ended) > end) {
            ended.clear(); // no room for both
        }
        let (mut x, room) = (2, end - 2 - if ended.is_empty() { 0 } else { wide(&ended) + 5 });
        if let Some(note) = notes.first() {
            let more = if notes.len() > 1 { format!(" +{}", notes.len() - 1) } else { String::new() };
            let most = room - 4 - wide(&more);
            let text = format!("{}  {}", note.what, note.in_columns(most - wide(&note.what) - 2));
            let text = crate::text::clip(if x + 2 + wide(&note.what) + 8 > room { &note.what } else { &text }, most.max(1) as usize);
            c.put_bold(y, x, "!", Color::Wait);
            let text = text.into_owned() + &more;
            c.put(y, x + 2, &text, Color::Wait);
            x += 5 + wide(&text);
        }
        if !ended.is_empty() {
            c.put_bold(y, x, "✓", Color::Ok);
            c.put(y, x + 2, &ended, Color::Plain);
        }
        if x > 2 || !ended.is_empty() {
            self.key_on_tap(y, w, Key::Char('o'));
        }
    }

    /// Text of a row in so many columns, with what was searched for marked in it.
    fn marked(&self, c: &mut Canvas, y: i32, x: i32, text: &str, style: Style, room: i32) {
        let text = clip(text, room.max(0) as usize);
        c.draw(y, x, &text, style, None);
        for word in fold(&self.query).split_whitespace() {
            // One letter stays one in fold(), so places in both are the same.
            let folded = fold(&text);
            let Some(at) = folded.find(word) else { continue };
            let before = folded[..at].chars().count();
            let rest = &text[first(&text, before).len()..];
            let style = Style { color: Color::Head, bold: true, underline: true, ..Style::default() };
            c.draw(y, x + wide(first(&text, before)), first(rest, word.chars().count()), style, None);
        }
    }

    /// `apart`: what it asks for stands below.
    fn row(&self, c: &mut Canvas, y: i32, row: Row, t: &Table, peak: f64, apart: bool) {
        c.lit = Some(row.id()) == self.selected.as_deref();
        let strong = c.lit;
        let strongly = |color| Style { color, bold: strong, ..Style::default() };
        if c.lit {
            c.put(y, 1, &" ".repeat((t.w - 2).max(0) as usize), Color::Plain);
            c.put(y, 1, "▌", Color::Head);
            c.grid.focus = Some((y, 4));
        }
        let dim = Style { color: Color::Dim, ..Style::default() };
        if t.machine_w > 0 {
            self.marked(c, y, t.machine(), row.machine(), dim, t.machine_w - 2);
        }
        if let Row::Agent(a) = row {
            if let Some((sign, color)) = self.sign(a) {
                c.put_bold(y, 2, sign, color);
            }
            self.marked(c, y, 4, &shorten(&a.name, t.name_w as usize), strongly(Color::Plain), t.name_w);
            if t.project_w > 0 {
                self.marked(c, y, t.project(), &a.project, dim, t.project_w - 2);
            }
            let (text, since) = self.doing(a);
            let room = t.until - t.doing() - 1;
            let text = match a.question.as_str() {
                _ if apart => text.to_owned(),
                "" if !a.asks.is_empty() => tf!("Asks: %s", &a.asks),
                // Only how much would say little.
                "" if a.left() > 0 && !job_goes_on(a) => clip(&left_of(a), (room - 2 - wide(&since)).max(1) as usize).into_owned(),
                "" => text.to_owned(),
                question => format!("{text}: {question}"),
            };
            // The heading says already that it needs the user; what for matters more.
            let text =
                if a.group == Group::Needs && wide(&text) > room && !a.question.is_empty() && !apart { a.question.clone() } else { text };
            // Nor is a sentence cut of which the title says half.
            let is_state = text == self.doing(a).0;
            let text = if is_state && wide(&text) > room { capital(briefly(&text)) } else { text };
            let color = match a.group {
                _ if a.lost => Color::Dim, // without a connection it is only what the agent did last
                Group::Needs => Color::Bad,
                _ if a.stuck || self.maybe(a) => Color::Wait,
                _ => Color::Plain,
            };
            self.marked(c, y, t.doing(), &text, strongly(color), room);
            let mut since = since.into_owned();
            if let Some((done, all, _)) = a.plan.as_ref().filter(|(done, all, _)| a.group != Group::Idle && done < all) {
                // How far it is on its own list.
                since += if since.is_empty() { "" } else { "  " };
                since += &format!("{done}/{all}");
            }
            let mut used = wide(&text) + 2;
            // Why it was found may stand in a column that has no room here, or in none at all.
            let seen = [a.name.as_str(), row.machine(), &text, if t.project_w > 0 { &a.project } else { "" }];
            if let Some(why) = self.why_found(a, &seen).filter(|why| used + wide(why) <= room) {
                self.marked(c, y, t.doing() + used, &why, dim, room - used);
                used += wide(&why) + 2;
            }
            if !since.is_empty() && used + wide(&since) <= room {
                c.put(y, t.doing() + used, &since, Color::Dim);
            }
            if t.cost {
                c.put_right(y, t.w - 2, &if a.priced { money(a.usd) } else { "–".into() }, Color::Dim);
            }
        } else {
            let space = t.until - t.doing() - 1;
            let told = in_docker(row, space);
            let room = match told.as_str() {
                "" if t.machine_w == 0 => t.until - 5,
                "" => t.machine() - 6,
                _ => t.name_w,
            };
            self.marked(c, y, 4, row.name(), strongly(Color::Plain), room.max(1));
            self.marked(c, y, t.doing(), &told, strongly(Color::Dim), space);
        }
        if !row.is_known() {
            c.put_right(y, t.load + 15, "–", Color::Dim); // nobody knows all of its processes
        } else {
            let history = if t.wide { lately(row.history(), 10) } else { &[] };
            c.parts(y, &load(t.load, row.load(), history, peak, self.is_slow(row)));
        }
        if t.memory {
            let is_there = row.is_known() || row.agent().is_some();
            c.put_right(y, t.memory_end, &if is_there { gigabytes(row.mem()) } else { "–".into() }, Color::Dim);
        }
        c.lit = false;
    }

    /// The details of the selected row beside the list, as far as they fit. `lines`: where the list begins, and these.
    fn pane(&self, c: &mut Canvas, view: &View, row: Option<Row>, lines: (i32, i32), left: i32, w: i32) {
        let h = c.grid.h;
        let (start, top) = lines;
        let room = h - 2 - top;
        for y in start..h - 2 {
            c.put(y, left, "│", Color::Line);
        }
        let Some(row) = row else { return };
        c.left = left + 1;
        let (lines, _) = self.detail_lines(view, row, w - left - 1, true, h, room);
        for (y, parts) in lines.iter().take(room.max(0) as usize).enumerate() {
            c.parts(top + y as i32, parts);
        }
        if lines.len() as i32 > room {
            c.put_right(h - 2, w - left - 3, tx("Enter for more"), Color::Dim);
        }
        c.left = 0;
    }

    /// A few lines on the selected row, in rows that would stay empty. `bottom`: the footer's line and one more.
    pub(super) fn peek(&self, c: &mut Canvas, row: Row, w: i32, free: i32, most: i32, bottom: i32) {
        if free < 6 {
            return;
        }
        let mut lines = self.peek_lines(row, w);
        lines.truncate((free - 1).min(most) as usize);
        let start = bottom - 2 - lines.len() as i32;
        for (i, parts) in lines.iter().enumerate() {
            c.parts(start + i as i32, parts);
        }
    }

    pub(super) fn open_on_tap(&mut self, y: i32, w: i32, id: &str) {
        self.zones.push((y, 0, w, super::Hit::Row(id.into())));
    }

    pub(super) fn key_on_tap(&mut self, y: i32, w: i32, key: Key) {
        self.zones.push((y, 0, w, super::Hit::Key(key)));
    }
}
