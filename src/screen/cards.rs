//! The list on a phone: who needs the user comes with all they ask for, everybody else with one line.

use super::{GROUPS, Group, Key, Row, Screen, TALL, below, header, size, text_lines, wrapped};
use crate::canvas::{Canvas, Color, Part, Parts, bold, heading, load, part, wide};
use crate::lang::{money, percent, tx};
use crate::model::{Agent, View};
use crate::text::{clip, shorten};
use crate::tf;
use crate::words::{alarms, split_time};

/// What a line of the list belongs to.
enum Of<'a> {
    Nothing,
    Row(Row<'a>),
    /// A button of a row.
    Button(Row<'a>, Key),
    Key(Key),
}

impl<'a> Of<'a> {
    fn row(&self) -> Option<Row<'a>> {
        match self {
            Of::Row(row) | Of::Button(row, _) => Some(*row),
            _ => None,
        }
    }
}

impl Screen {
    pub(super) fn card_view(&mut self, c: &mut Canvas, view: &View) {
        let (h, w) = size(c);
        let low = c.grid.h < TALL;
        let mut y = self.header(c, view, w, false);
        y = self.limits_line(c, view, y, w, 0) + i32::from(!low);
        let start = y;
        for note in alarms(view).iter().filter(|note| !low || note.urgent).take(2) {
            let color = if note.urgent { Color::Bad } else { Color::Wait };
            c.put_bold(y, 2, if note.urgent { "▲" } else { "!" }, color);
            c.put_bold(y, 4, &note.what, Color::Plain);
            c.put(y, 6 + wide(&note.what), &note.text, color);
            y += 1;
        }
        if self.welcome && !view.now.agents.is_empty() {
            for line in wrapped(2, tx("Welcome. Select an agent with ↑ ↓ and press Enter for details. Press ? for help."), 2, w) {
                c.put(y, 2, &line, Color::Head);
                y += 1;
            }
        }
        let ended = self.absent().filter(|_| !low).map_or(0, |since| Self::ended(view, since).len());
        if ended > 0 {
            c.put_bold(y, 2, "o", Color::Head);
            c.put(y, 4, &tf!("%d finished since you last looked", ended), Color::Plain);
            y += 1;
        }
        y += i32::from(y > start && !low);

        let shown = self.agents(view);
        let rows = self.cards(view, &shown, w, low);
        let (room, count) = ((h - y - 2).max(2), rows.len() as i32);
        let selected = self.selected.clone();
        let is_mine = |of: &Of| of.row().is_some_and(|row| Some(row.id()) == selected.as_deref());
        let mine: Vec<i32> = rows.iter().enumerate().filter(|(_, (of, _))| is_mine(of)).map(|(i, _)| i as i32).collect();
        let (from, to) = (mine.first().copied().unwrap_or(0), mine.last().copied().unwrap_or(0));
        let first_row = rows.iter().position(|(of, _)| of.row().is_some()).unwrap_or(0) as i32;
        self.top = if from <= first_row { 0 } else { self.top.max(to - room + 1).min(from).min((count - room).max(0)) };
        let top = self.top;
        for (of, parts) in rows.iter().skip(top as usize).take(room as usize) {
            c.lit = is_mine(of);
            if c.lit {
                c.put(y, 1, &" ".repeat(w as usize - 2), Color::Plain);
                c.put(y, 1, "▌", Color::Head);
            }
            c.parts(y, parts);
            c.lit = false;
            match of {
                Of::Row(row) => self.open_on_tap(y, w, row.id()),
                Of::Button(_, key) | Of::Key(key) => self.key_on_tap(y, w, key.clone()),
                Of::Nothing => {}
            }
            y += 1;
        }
        let chosen = self.rows(view).into_iter().find(|row| Some(row.id()) == self.selected.as_deref());
        if let Some(row) = chosen.filter(|_| self.ask.is_none()) {
            self.peek(c, row, w, room - count, 12, h);
        }
        let below = if count > room { below(count - room - top) } else { String::new() };
        c.put_right(h - 2, w - 2, &below, Color::Dim);
        self.last_note(c, view, h - 2, w - 2 - wide(&below), w);
        if self.typing {
            c.put_bold(h - 1, 2, &tf!("Search: %s▏", &self.query), Color::Head);
            return c.put(h, 2, &tf!("found: %d / %d   Enter done   Esc cancel", shown.len(), view.now.agents.len()), Color::Dim);
        }
        let mut keys = vec![];
        if !self.query.is_empty() {
            keys.push(("Esc", tf!("clear search (%s)", clip(&self.query, 10).as_ref())));
        }
        if chosen.is_some() {
            keys.push(("Enter", tx("details").into()));
        }
        keys.extend(self.agent_keys(chosen.and_then(Row::agent)));
        let more = [("o", tx("overview")), ("/", tx("search")), ("q", tx("quit")), ("?", tx("all keys"))];
        keys.extend(more.map(|(key, text)| (key, text.to_owned())));
        self.footer(c, keys);
    }

    fn cards<'a>(&self, view: &'a View, shown: &[&'a Agent], w: i32, low: bool) -> Vec<(Of<'a>, Parts)> {
        let mut rows: Vec<(Of, Parts)> = vec![];
        let gap = |rows: &mut Vec<(Of<'a>, Parts)>| rows.extend((!low).then(|| (Of::Nothing, vec![])));
        for group in GROUPS {
            let Some(title) = self.group_heading(view, group, shown, w) else { continue };
            // A tap on it shows or hides the idle ones.
            rows.push((if group == Group::Idle { Of::Key(Key::Char(tx("i").chars().next().unwrap_or('i'))) } else { Of::Nothing }, title));
            for a in shown.iter().filter(|a| a.group == group) {
                if group == Group::Needs {
                    self.needy(&mut rows, a, w);
                } else {
                    rows.push((Of::Row(Row::Agent(a)), self.brief(a, w)));
                }
            }
            gap(&mut rows);
        }
        if let Some(text) = self.nobody(view, shown) {
            rows.extend(text_lines(2, wrapped(2, &text, 5, w), Color::Plain).map(|line| (Of::Nothing, line)));
            gap(&mut rows);
        }
        if !view.now.others.is_empty() && self.query.is_empty() {
            rows.push((Of::Nothing, heading(tx("OTHER LOAD"), Color::Dim, "", w)));
            for o in &view.now.others {
                let mut parts = vec![part(4, clip(&(o.name.clone() + &o.at_machine()), w as usize - 11), Color::Plain)];
                parts.extend(load(w - 17, o.cpu, &[], 25.0));
                rows.push((Of::Row(Row::Other(o)), parts));
            }
        }
        if low && view.machines.is_empty() && self.query.is_empty() {
            rows.push((Of::Key(Key::Char('o')), header::figures(&view.now, 2, w)));
        }
        rows
    }

    /// Someone who waits for the user. The selected one shows what it wants in full, and how to answer.
    fn needy<'a>(&self, rows: &mut Vec<(Of<'a>, Parts)>, a: &'a Agent, w: i32) {
        let row = Row::Agent(a);
        let place = clip(a.machine.as_deref().unwrap_or(&a.project), (w / 3) as usize);
        let name = shorten(&a.name, (w - 8 - wide(&place)).max(1) as usize);
        rows.push((Of::Row(row), vec![bold(4, name, Color::Plain), part(w - 2 - wide(&place), place, Color::Dim)]));
        let selected = Some(&a.id) == self.selected.as_ref();
        let color = if a.lost { Color::Dim } else { Color::Bad };
        let says = if a.question.is_empty() { &a.doing } else { &a.question };
        let limit = if selected { 3 } else { 1 };
        rows.extend(text_lines(4, wrapped(4, says, limit, w), color).map(|line| (Of::Row(row), line)));
        if !selected || self.ask.is_some() {
            return;
        }
        let (key, text) = match self.agent_keys(Some(a)).into_iter().find(|(key, _)| matches!(*key, "a" | "p")) {
            Some(("a", _)) => ("a", tx("Review").to_owned()),
            Some((key, text)) => (key, text),
            None if a.question.is_empty() => return, // it failed: there is nothing to answer
            None if a.alone => return rows.push((Of::Row(row), vec![part(4, tx("Answer in its terminal"), Color::Dim)])),
            None if Self::asks_more(a) => return rows.push((Of::Row(row), vec![part(4, tx("Answer in Paseo"), Color::Dim)])),
            None => return,
        };
        let pressed = Key::Char(key.chars().next().unwrap_or(' '));
        let button: Vec<Part> = vec![
            part(4, "[", Color::Dim),
            bold(6, key, Color::Head),
            bold(8, text.as_str(), Color::Plain),
            part(9 + wide(&text), "]", Color::Dim),
        ];
        rows.push((Of::Button(row, pressed), button));
    }

    /// Someone who can wait: the name, and in a word or two what it does.
    fn brief(&self, a: &Agent, w: i32) -> Parts {
        let (text, since) = split_time(&a.doing);
        let (says, color) = match self.kept.sort {
            _ if a.lost => (text.to_owned(), Color::Dim),
            _ if a.stuck => (if since.is_empty() { tx("may be stuck").to_owned() } else { tf!("may be stuck, %s", since) }, Color::Wait),
            _ if Self::may_need(a) => (tx("may need you").to_owned(), Color::Wait),
            1 if a.found => (percent(a.cpu), Color::Dim),
            2 => (if a.priced { money(a.usd) } else { "–".into() }, Color::Dim),
            _ if a.group == Group::Idle && !since.is_empty() => (since.to_owned(), Color::Dim),
            // The group says already that it waits.
            _ => (text.strip_prefix("Waiting for ").map_or(text, |rest| rest.strip_prefix("its ").unwrap_or(rest)).to_owned(), Color::Dim),
        };
        // The name gets what it needs, but leaves some words for the state.
        let room = w - 8;
        let name_w = wide(&a.name).min((room - wide(&says)).max(room * 11 / 20));
        let name = shorten(&a.name, name_w.max(1) as usize);
        let says = clip(&says, (room - wide(&name)).max(1) as usize).into_owned();
        let mut parts =
            vec![bold(4, name, if a.group == Group::Idle { Color::Dim } else { Color::Plain }), part(w - 2 - wide(&says), says, color)];
        parts.extend(self.sign(a).map(|(sign, color)| bold(2, sign, color)));
        parts
    }
}
