//! The list on a phone: two lines per agent instead of a table.

use super::{GROUPS, Group, Key, Row, Screen, below, size, text_lines, wrapped};
use crate::canvas::{Canvas, Color, Parts, bold, heading, load, part, wide};
use crate::lang::tx;
use crate::model::View;
use crate::text::{clip, shorten};
use crate::tf;
use crate::words::alarms;

/// What a line of the list belongs to.
enum Of<'a> {
    Nothing,
    Row(Row<'a>),
    Key(Key),
}

impl Screen {
    pub(super) fn card_view(&mut self, c: &mut Canvas, view: &View) {
        let (h, w) = size(c);
        let y = self.header(c, view, w, false);
        let mut y = self.limits_line(c, view, y, w, 0) + 1;
        let start = y;
        for note in alarms(view).iter().take(if h >= 20 { 2 } else { usize::from(h >= 14) }) {
            let color = if note.urgent { Color::Bad } else { Color::Wait };
            c.put_bold(y, 2, if note.urgent { "▲" } else { "!" }, color);
            c.put_bold(y, 4, &note.what, Color::Plain);
            c.put(y, 6 + wide(&note.what), &note.text, color);
            y += 1;
        }
        if self.welcome {
            for line in wrapped(2, tx("Welcome. Select an agent with ↑ ↓ and press Enter for details. Press ? for help."), 2, w) {
                c.put(y, 2, &line, Color::Head);
                y += 1;
            }
        }
        let ended = self.absent().filter(|_| h >= 14).map_or(0, |since| Self::ended(view, since).len());
        if ended > 0 {
            c.put_bold(y, 2, "o", Color::Head);
            c.put(y, 4, &tf!("%d finished since you last looked", ended), Color::Plain);
            y += 1;
        }
        y += i32::from(y > start);

        let shown = self.agents(view);
        let rows = self.cards(view, &shown, w);
        let (room, count) = ((h - y - 2).max(2), rows.len() as i32);
        let selected = self.selected.clone();
        let is_mine = |of: &Of| matches!(of, Of::Row(row) if Some(row.id()) == selected.as_deref());
        let mine: Vec<i32> = rows.iter().enumerate().filter(|(_, (of, _))| is_mine(of)).map(|(i, _)| i as i32).collect();
        let (from, to) = (mine.first().copied().unwrap_or(0), mine.last().copied().unwrap_or(0));
        let first_row = rows.iter().position(|(of, _)| matches!(of, Of::Row(_))).unwrap_or(0) as i32;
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
                Of::Key(key) => self.key_on_tap(y, w, key.clone()),
                Of::Nothing => {}
            }
            y += 1;
        }
        let chosen = self.rows(view).into_iter().find(|row| Some(row.id()) == self.selected.as_deref());
        if let Some(row) = chosen.filter(|_| self.ask.is_none()) {
            self.peek(c, row, w, room - count, 12, h);
        }
        if count > room {
            c.put_right(h - 2, w - 2, &below(count - room - top), Color::Dim);
        }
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

    fn cards<'a>(&self, view: &'a View, shown: &[&'a crate::model::Agent], w: i32) -> Vec<(Of<'a>, Parts)> {
        let mut rows: Vec<(Of, Parts)> = vec![];
        for group in GROUPS {
            let Some(title) = self.group_heading(view, group, shown, w) else { continue };
            // A tap on it shows or hides the idle ones.
            rows.push((if group == Group::Idle { Of::Key(Key::Char(tx("i").chars().next().unwrap_or('i'))) } else { Of::Nothing }, title));
            for a in shown.iter().filter(|a| a.group == group) {
                let place = clip(a.machine.as_deref().unwrap_or(&a.project), (w / 3) as usize);
                let doing = if a.question.is_empty() { a.doing.clone() } else { format!("{}: {}", a.doing, a.question) };
                let color = match group {
                    _ if a.lost => Color::Dim,
                    Group::Idle => Color::Dim,
                    Group::Needs => Color::Bad,
                    _ if a.stuck => Color::Wait,
                    _ => Color::Plain,
                };
                let name = shorten(&a.name, (w - 8 - wide(&place)).max(1) as usize);
                let mut top = vec![bold(4, name, Color::Plain), part(w - 2 - wide(&place), place, Color::Dim)];
                top.extend(self.sign(a).map(|(sign, color)| bold(2, sign, color)));
                let mut bottom = vec![part(4, clip(&doing, w as usize - 11), color)];
                bottom.extend(load(w - 17, a.cpu, &[], 25.0));
                rows.extend([(Of::Row(Row::Agent(a)), top), (Of::Row(Row::Agent(a)), bottom)]);
            }
            rows.push((Of::Nothing, vec![]));
        }
        if let Some(text) = self.nobody(view, shown) {
            rows.extend(text_lines(2, wrapped(2, &text, 3, w), Color::Plain).map(|line| (Of::Nothing, line)));
        }
        if !view.now.others.is_empty() && self.query.is_empty() {
            rows.push((Of::Nothing, heading(tx("OTHER LOAD"), Color::Dim, "", w)));
            for o in &view.now.others {
                let mut parts = vec![part(4, clip(&(o.name.clone() + &o.at_machine()), w as usize - 11), Color::Plain)];
                parts.extend(load(w - 17, o.cpu, &[], 25.0));
                rows.push((Of::Row(Row::Other(o)), parts));
            }
        }
        rows
    }
}
