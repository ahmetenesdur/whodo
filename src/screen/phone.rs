//! The screens for a phone, after Apple's Human Interface Guidelines: who needs the user comes first, one clear action on
//! each screen, targets a finger can hit, and everything else one tap away. The keys work as everywhere.

use super::street::{self, About, Light};
use super::{Field, Folder, Group, Hit, Key, Kind, Row, Screen, Section, TALL, header, text_lines, whole, wrapped};
use crate::canvas::{Canvas, Color, Parts, bold, heading, load, part, wide};
use crate::lang::{ago, capital, gigabytes, money, percent, tx};
use crate::model::{Agent, Off, View};
use crate::state::name_in;
use crate::text::{clip, shorten, visible};
use crate::tf;
use crate::words::{alarms, briefly, out_of_sight, program, split_time};

/// A line of a page: what a tap on it does, and whether it belongs to the selected row.
#[derive(Default)]
pub(super) struct Line {
    hit: Option<Hit>,
    parts: Parts,
    lit: bool,
}

impl Line {
    /// Whether no part of it covers another one.
    #[cfg(test)]
    pub(super) fn is_clear(&self) -> bool {
        let mut parts: Vec<_> = self.parts.iter().filter(|p| !p.text.is_empty()).map(|p| (p.x, p.x + wide(&p.text))).collect();
        parts.sort_unstable();
        parts.windows(2).all(|two| two[0].1 <= two[1].0)
    }
}

fn line(hit: Option<Hit>, parts: Parts) -> Line {
    Line { hit, parts, lit: false }
}

/// Text in the middle of `w` columns.
fn centered(text: &str, w: i32) -> String {
    let text = clip(text, w.max(1) as usize);
    let left = (w - wide(&text)).max(0) / 2;
    format!("{}{text}{}", " ".repeat(left as usize), " ".repeat((w - wide(&text) - left).max(0) as usize))
}

/// The only computer with a problem, and what the title says about it if it has room.
fn ill_one(view: &View, w: i32) -> Option<(&str, String)> {
    let mut ill = view.machines.iter().filter(|m| header::ill(m));
    let m = ill.next().filter(|_| ill.next().is_none())?;
    let why = m.problem.as_ref().map(|problem| format!("{}: {}", m.name, problem.brief()));
    let text = why.into_iter().chain([m.name.clone()]).find(|text| wide(text) <= w - 8 - wide(tx("AGENTS")))?;
    Some((m.name.as_str(), text))
}

/// How a button looks. There is one filled one on a screen at most.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Filled,
    Plain,
    /// For what cannot be taken back.
    Danger,
    /// It cannot be pressed yet.
    Off,
}

/// What a key is called on a button.
fn name_of(key: &Key) -> String {
    match key {
        Key::Char(c) => c.to_string(),
        Key::Enter => "Enter".into(),
        Key::Esc => "Esc".into(),
        _ => String::new(),
    }
}

/// Three lines high, which is as much as a finger needs. `key`: what does the same, for whoever goes by keys.
fn button(x: i32, w: i32, key: &str, text: &str, look: Look) -> [Parts; 3] {
    let across = |sign: &str| sign.repeat((w - 2).max(0) as usize);
    let key = if wide(key) + 2 + wide(text) > w - 2 { "" } else { key };
    // As long as it does not count it is not named, but the word stands where it will stand.
    let shown = if look == Look::Off { &*" ".repeat(wide(key) as usize) } else { key };
    let text = if key.is_empty() { text } else { &format!("{shown}  {text}") };
    let color = match look {
        Look::Filled => {
            let rim = |sign: &str| vec![part(x, sign.repeat(w.max(0) as usize), Color::Rim)];
            return [rim("▄"), vec![bold(x, centered(text, w), Color::Button)], rim("▀")];
        }
        // Without a frame it has room.
        Look::Off if wide(text) > w - 2 => return [vec![], vec![part(x, centered(text, w), Color::Dim)], vec![]],
        Look::Plain => Color::Plain,
        Look::Danger => Color::Bad,
        Look::Off => Color::Dim,
    };
    let text = clip(text, (w - 2).max(1) as usize);
    let at = x + 1 + (w - 2 - wide(&text)) / 2;
    // One that does nothing yet looks it, and the others can be seen on any background.
    let (middle, frame) = match look {
        Look::Off => (vec![part(at, text, color)], Color::Line),
        _ => (vec![bold(at, key, Color::Head), bold(at + wide(key), &text[key.len()..], color)], Color::Dim),
    };
    let side = |x| part(x, "│", frame);
    [
        vec![part(x, format!("╭{}╮", across("─")), frame)],
        [vec![side(x)], middle, vec![side(x + w - 1)]].concat(),
        vec![part(x, format!("╰{}╯", across("─")), frame)],
    ]
}

/// The bar of a page below another one: back on the left, the one main action on the right.
struct Bar {
    back: String,
    to: Hit,
    others: Vec<(Key, String)>,
    main: Option<(Key, String)>,
}

impl Screen {
    // ---- the list

    pub(super) fn phone_view(&mut self, c: &mut Canvas, view: &View) {
        let (h, w) = (c.grid.h, c.grid.w);
        let start = self.phone_title(c, view);
        let bottom = if self.typing || self.folder.is_some() { h - 4 } else { h - 3 };
        let lines = match self.folder {
            Some(folder) => self.folder_lines(view, folder, w),
            None => self.home_lines(view, w, bottom - start),
        };
        let left = self.scrolled(c, lines, start, bottom);
        if self.typing {
            return self.search_bar(c, view);
        }
        if self.folder.is_some() {
            return self.bar(c, Bar { back: tx("AGENTS").into(), to: Hit::Back, others: vec![], main: None }, left);
        }
        self.tabs(c, view, 0, left);
    }

    /// The first line; returns where the page begins.
    fn phone_title(&mut self, c: &mut Canvas, view: &View) -> i32 {
        let (s, w) = (&view.now, c.grid.w);
        if self.stale() {
            let closed = self.error == Some(crate::model::Trouble::Closed);
            let text = if closed { tf!("Paseo is off. Data: %s", &s.time) } else { tf!("! No response. Data: %s", &s.time) };
            c.put(0, 2, &text, if closed { Color::Wait } else { Color::Bad });
            self.zones.push((0, 0, w, Hit::Key(Key::Char('r'))));
        } else if s.off == Off::Broken {
            c.put(0, 2, &format!("! {}", tx("Paseo is not responding")), Color::Bad);
        } else if let Some(folder) = self.folder {
            let (title, color) = match folder {
                Folder::Section(section) => (section.title(), section.color()),
                Folder::Others => (tx("OTHER LOAD").to_owned(), Color::Dim),
            };
            c.parts(0, &heading(&title, color, &self.rows_here(view).len().to_string(), w));
        } else {
            c.put_bold(0, 2, tx("AGENTS"), Color::Head);
            match (view.machines.iter().filter(|m| header::ill(m)).count(), ill_one(view, w)) {
                (0, _) => c.put_right(0, w - 2, crate::text::first(&s.time, 5), Color::Dim),
                (_, Some((_, text))) => c.put_right(0, w - 2, &format!("! {text}"), Color::Wait),
                (ill, None) => c.put_right(0, w - 2, &format!("! {}", tf!("problems: %d", ill)), Color::Wait),
            }
        }
        if c.grid.h >= 18 { 2 } else { 1 }
    }

    /// Draw what fits of a page between two lines; returns how many lines follow.
    fn scrolled(&mut self, c: &mut Canvas, lines: Vec<Line>, start: i32, bottom: i32) -> i32 {
        // The news stand in front of its last lines. What is selected is above them, for the next key is about that.
        let news = self.news_lines(c.grid.h, c.grid.w);
        self.show |= news > 0 && (self.moved || self.menu) && !self.rolled;
        let (room, count) = ((bottom - news - start).max(1), lines.len() as i32);
        if std::mem::take(&mut self.show) {
            // A key moved the selection: it has to be in sight.
            let mine = || lines.iter().enumerate().filter(|(_, line)| line.lit).map(|(i, _)| i as i32);
            if let (Some(first), Some(last)) = (mine().next(), mine().next_back()) {
                let is_first = lines.iter().take(first as usize).all(|line| line.hit.is_none());
                self.top = if is_first { 0 } else { self.top.max(last - room + 1).min(first) };
            }
        }
        self.top = self.top.min(count - room).max(0);
        for (y, line) in (start..).zip(lines.into_iter().skip(self.top as usize).take(room as usize)) {
            if line.lit {
                c.put(y, 0, "▌", Color::Head);
                c.grid.focus.get_or_insert((y, line.parts.iter().map(|part| part.x).min().unwrap_or(2)));
            }
            c.parts(y, &line.parts);
            if let Some(hit) = line.hit {
                self.zones.push((y, 0, c.grid.w, hit));
            }
        }
        (count - room - self.top).max(0)
    }

    /// Everything the first page shows: as much as fits, what matters least left out or folded.
    pub(super) fn home_lines(&self, view: &View, w: i32, room: i32) -> Vec<Line> {
        let shown = self.agents(view);
        let mut lines: Vec<Line> = vec![];
        let warn = |lines: &mut Vec<Line>, what: &str, text: &str, brief: &str, color, most| {
            let whole = wrapped(4, &format!("{what}: {text}"), most + 1, w);
            let fits = whole.len() <= most || brief.is_empty();
            let text = wrapped(4, &format!("{what}: {}", if fits { text } else { brief }), most, w);
            lines.extend(text.into_iter().enumerate().map(|(i, text)| {
                line(Some(Hit::Key(Key::Char('o'))), vec![bold(2, if i == 0 { "!" } else { "" }, color), part(4, text, color)])
            }));
        };
        for note in alarms(view).iter().filter(|note| note.urgent).take(1) {
            warn(&mut lines, &note.what, &note.text, &note.brief, Color::Bad, 2);
            lines.push(Line::default());
        }
        lines.extend(self.searched_for(w));
        let above = lines.len() as i32;
        let sections: Vec<(Section, Vec<&Agent>, Parts)> = Section::ALL
            .into_iter()
            .filter(|section| !matches!(section, Section::Needs | Section::Maybe)) // they stand in front
            .filter_map(|section| {
                let title = self.heading_of(view, section, &shown, w - 2)?;
                Some((section, shown.iter().copied().filter(|a| self.section(a) == section).collect(), title))
            })
            .collect();
        let folded = 3 * sections.len() as i32;
        let mut front = self.front(view, &shown, w, true);
        // The window goes before the sections do; only the idle ones may slip below the edge for it.
        let kept = 3 * sections.iter().filter(|(section, ..)| *section != Section::Idle).count() as i32;
        if above + front.len() as i32 + kept > room + 1 {
            front = self.front(view, &shown, w, false);
        }
        lines.extend(front);

        let mut free = room - lines.len() as i32 - folded;
        if self.welcome && self.query.is_empty() && !view.now.agents.is_empty() {
            let text = tx("Welcome. Each agent has a window. When one needs you, its light goes on, and Nochka, the cat, sits there.");
            let text = wrapped(2, text, usize::MAX, w);
            let count = text.len() as i32 + 1;
            if count <= free {
                lines.extend(text_lines(2, text, Color::Head).map(|parts| line(None, parts)).chain([Line::default()]));
                free -= count;
            }
        }
        // Each of them in two lines, or in one.
        let mut notes: Vec<[Vec<Line>; 2]> = vec![];
        let mut tell = |what: &str, text: &str, brief: &str| {
            let mut note = [vec![], vec![]];
            note.iter_mut().zip([2, 1]).for_each(|(lines, most)| warn(lines, what, text, brief, Color::Wait, most));
            notes.push(note);
        };
        alarms(view).iter().filter(|note| !note.urgent).take(2).for_each(|note| tell(&note.what, &note.text, &note.brief));
        // The one that the title names is known.
        let ill = view.machines.iter().filter(|m| m.is_ill());
        ill.take(2).filter(|m| ill_one(view, w).is_none_or(|(one, _)| one != m.name)).for_each(|m| tell(&m.name, &out_of_sight(m), ""));
        if let Some(ended) = self.absent().map(|since| self.ended(view, since).len()).filter(|ended| *ended > 0) {
            let parts = vec![bold(2, "✓", Color::Ok), part(4, tf!("%d finished", ended), Color::Plain)];
            notes.push([vec![line(Some(Hit::Key(Key::Char('o'))), parts)], vec![]]);
        }
        // As many as have room; what the sections say in short comes before them.
        let (mut told, least) = (0, 1 + 2 * i32::from(!sections.is_empty()));
        for note in notes.into_iter().filter(|_| self.query.is_empty()) {
            if let Some(mut note) = note.into_iter().find(|note| told + note.len() as i32 + least <= free) {
                told += note.len() as i32;
                lines.append(&mut note);
            }
        }
        if told > 0 {
            free -= told + 1;
            lines.push(Line::default());
        }
        if !self.query.is_empty() {
            free = i32::MAX; // what was searched for is shown whole
        }
        for (section, agents, mut title) in sections {
            title.push(bold(w - 3, "›", Color::Head));
            // One agent is one place to touch, unless there are hidden ones besides it.
            let all = view.now.agents.iter().filter(|a| self.section(a) == section).count();
            let open = match &agents[..] {
                [a] if all == 1 => Hit::Row(a.id.clone()),
                _ => Hit::Folder(Folder::Section(section)),
            };
            lines.push(line(Some(open.clone()), title));
            let extra = agents.len() as i32 - 1;
            let (whole, some) = (extra <= free, (free >= 3).then_some(free));
            let mine = |a: &Agent| self.moved && self.selected.as_ref() == Some(&a.id);
            let hit = |a: &Agent| if agents.len() == 1 { Hit::Row(a.id.clone()) } else { open.clone() };
            if whole || some.is_some() {
                let count = if whole { agents.len() } else { some.unwrap_or(0) as usize };
                // The selected one is among those shown.
                let at = agents.iter().position(|a| mine(a)).unwrap_or(0);
                let from = (at + 1).saturating_sub(count);
                for a in agents.iter().skip(from).take(count) {
                    lines.push(Line { hit: Some(hit(a)), parts: self.brief(a, w), lit: mine(a) });
                }
                if whole {
                    free -= extra.max(0);
                } else {
                    lines.push(line(Some(open), vec![part(4, tf!("and %d more", agents.len() - count), Color::Dim)]));
                    free = 0;
                }
            } else {
                let held = agents.iter().find(|a| mine(a));
                let parts = held.map_or_else(|| self.folded(section, &agents, w), |a| self.brief(a, w));
                lines.push(Line { hit: Some(open), parts, lit: held.is_some() });
            }
            lines.push(Line::default());
        }
        lines.extend(self.computer_lines(view, w, free));
        while lines.last().is_some_and(|line| line.parts.is_empty()) {
            lines.pop();
        }
        lines
    }

    /// What else the computer does, and how it is: only where there is room.
    fn computer_lines(&self, view: &View, w: i32, mut free: i32) -> Vec<Line> {
        let mut lines = vec![];
        let others = self.others(view);
        let mine = |id: &str| self.moved && self.selected.as_deref() == Some(id);
        let held = others.iter().any(|row| mine(row.id()));
        if !others.is_empty() && (held || others.len() as i32 + 2 <= free) {
            let mut title = heading(tx("OTHER LOAD"), Color::Dim, "", w - 2);
            title.push(bold(w - 3, "›", Color::Head));
            let open = Some(if let [one] = &others[..] { Hit::Row(one.id().into()) } else { Hit::Folder(Folder::Others) });
            lines.push(line(open.clone(), title));
            for row in &others {
                let Row::Other(o) = row else { continue };
                let mut parts = vec![part(4, clip(&(o.name.clone() + &o.at_machine()), (w - 11).max(1) as usize), Color::Plain)];
                parts.extend(if row.is_known() {
                    load(w - 17, row.load(), &[], 25.0, self.is_slow(*row))
                } else {
                    vec![part(w - 3, "–", Color::Dim)]
                });
                lines.push(Line { hit: open.clone(), parts, lit: mine(&o.id) });
            }
            lines.push(Line::default());
            free -= others.len() as i32 + 2;
        }
        if !self.query.is_empty() {
            return lines;
        }
        let open = || Some(Hit::Key(Key::Char('o')));
        if view.machines.is_empty() && free >= 1 {
            lines.push(line(open(), header::figures_line(&view.now, 2, w)));
        } else if !view.machines.is_empty() && view.machines.len() as i32 <= free {
            for m in &view.machines {
                let mut parts = vec![part(2, shorten(&m.name, 14), Color::Dim)];
                match &m.look {
                    Some(s) if m.problem.is_none() => parts.extend(header::figures_line(s, 18, w)),
                    _ => parts.push(part(18, clip(&out_of_sight(m), (w - 20).max(1) as usize), Color::Dim)),
                }
                lines.push(line(open(), parts));
            }
        }
        lines
    }

    /// The window: lit, with the cat, and beside it who needs the user; or dark. `tall`: there is room for it.
    fn front(&self, view: &View, shown: &[&Agent], w: i32, tall: bool) -> Vec<Line> {
        let waits: Vec<&Agent> = shown.iter().copied().filter(|a| matches!(self.section(a), Section::Needs | Section::Maybe)).collect();
        let Some(a) = waits.first().copied() else {
            let tells = self.query.is_empty() || self.nobody(view, shown).is_some();
            return if tells { self.quiet(view, shown, w, tall) } else { vec![] };
        };
        let section = self.section(a);
        let row = Hit::Row(a.id.clone());
        let mine = self.moved && self.selected.as_ref() == Some(&a.id);
        // From a lost machine it is only what the agent did last.
        let color_of = |a: &Agent| if a.lost { Color::Dim } else { self.section(a).color() };
        let color = color_of(a);
        let (doing, since) = self.doing(a);
        let since = if since.is_empty() { ago(a.quiet) } else { since.into_owned() };
        let title = section.title();
        let title = title.as_str();
        let count = waits.iter().filter(|a| self.section(a) == section).count();
        let count = if count > 1 { count.to_string() } else { String::new() };
        let place = a.project.clone() + &a.at_machine();
        let from = [crate::words::program_of(a), program(&a.tool)]
            .map(|kind| if kind.is_empty() { place.clone() } else { format!("{place} · {kind}") });
        let mut lines: Vec<Line> = vec![];
        if tall {
            let x = 4 + street::WIDTH;
            let room = (w - x - 2).max(8);
            let mut side = vec![vec![bold(x, title, color), part(x + 1 + wide(title), count, Color::Dim)]];
            side.extend(crate::text::wrap(&a.name, room as usize, Some(2)).into_iter().map(|text| vec![bold(x, text, Color::Plain)]));
            // Which program it is comes last, whole or not at all.
            let from = from.into_iter().find(|from| wide(from) <= room).unwrap_or(place);
            side.push(vec![part(x, clip(&from, room as usize), Color::Dim)]);
            side.push(vec![part(x, clip(doing, room as usize), color)]);
            side.push(vec![part(x, since, Color::Dim)]);
            for (window, beside) in
                street::painted(2, street::window(self.light(a))).into_iter().zip(side.into_iter().chain(std::iter::repeat(vec![])))
            {
                lines.push(Line { hit: Some(row.clone()), parts: window.into_iter().chain(beside).collect(), lit: mine });
            }
        } else {
            lines.push(Line { hit: Some(row.clone()), parts: heading(title, color, &count, w), lit: mine });
            let place = clip(a.machine.as_deref().unwrap_or(&a.project), (w / 3) as usize).into_owned();
            let name = shorten(&a.name, (w - 6 - wide(&place)).max(1) as usize).into_owned();
            let parts = vec![bold(2, name, Color::Plain), part(w - 2 - wide(&place), place, Color::Dim)];
            lines.push(Line { hit: Some(row.clone()), parts, lit: mine });
        }
        if tall {
            lines.push(Line::default());
        }
        let asked = if a.question.is_empty() { &a.asks } else { &a.question };
        if asked.is_empty() {
            let said = if a.note.is_empty() { doing } else { &a.note };
            lines.extend(
                text_lines(2, wrapped(2, said, if tall { 3 } else { 1 }, w), Color::Dim).map(|parts| line(Some(row.clone()), parts)),
            );
        } else {
            if tall {
                let tool = a.requests.first().map_or("", |r| r.tool.as_str());
                let title = if a.question.is_empty() { tx("ASKS YOU") } else { tx("ASKS FOR") };
                lines.push(line(Some(row.clone()), heading(title, Color::Head, tool, w)));
            }
            let text = wrapped(2, asked, 3, w);
            lines.extend(text.into_iter().map(|text| line(Some(row.clone()), vec![bold(2, text, Color::Plain)])));
        }
        match self.main_action(a) {
            Some((key, text)) => {
                let shown = if self.leads_to(&key, a) { self.key_on(&key) } else { String::new() };
                let hit = Hit::On(a.id.clone(), key);
                lines.extend(button(2, w - 4, &shown, &text, Look::Filled).map(|parts| line(Some(hit.clone()), parts)));
            }
            None if a.lost => lines.push(line(None, vec![part(2, tx("No connection to its machine"), Color::Wait)])),
            None if !a.requests.is_empty() => lines.push(line(None, vec![part(2, tx("Your answer is on its way"), Color::Plain)])),
            None if a.alone => {
                let text = capital(&super::answer_there(a, tx("Answer in its terminal")));
                lines.push(line(None, vec![part(2, text, Color::Dim)]));
            }
            None => lines.push(line(None, vec![part(2, tx("Answer in Paseo"), Color::Dim)])),
        }
        lines.push(Line::default());
        // Whoever else waits, with a question in two lines at most.
        for other in waits.iter().skip(1) {
            let hit = Some(Hit::Row(other.id.clone()));
            let lit = self.moved && self.selected.as_ref() == Some(&other.id);
            let place = clip(other.machine.as_deref().unwrap_or(&other.project), (w / 3) as usize).into_owned();
            let name = shorten(&other.name, (w - 8 - wide(&place)).max(1) as usize).into_owned();
            let says = [&other.question, &other.asks, &other.doing].into_iter().find(|text| !text.is_empty()).map_or("", |text| text);
            let (mark, color) = (self.section(other).mark(), color_of(other));
            let title = vec![bold(2, mark, color), bold(4, name, Color::Plain), part(w - 2 - wide(&place), place, Color::Dim)];
            lines.push(Line { hit: hit.clone(), parts: title, lit });
            let says = text_lines(4, wrapped(4, says, if tall { 2 } else { 1 }, w), color);
            lines.extend(says.map(|parts| Line { hit: hit.clone(), parts, lit }));
            lines.push(line(hit, vec![]));
        }
        lines
    }

    /// Nobody needs the user, as far as is known.
    fn quiet(&self, view: &View, shown: &[&Agent], w: i32, tall: bool) -> Vec<Line> {
        let about = self.verdict(view, 0).about;
        // That the last one is gone in the middle of its work is told first.
        if let Some(text) = self.nobody(view, shown).filter(|_| about != About::Ended || !self.query.is_empty()) {
            let mut lines: Vec<Line> = vec![];
            if tall && self.query.is_empty() {
                let window = street::watching(2, self.lids(Some(about)), false);
                lines.extend(window.into_iter().map(|parts| line(Some(Hit::Cat), parts)));
                lines.push(Line::default());
            }
            lines.extend(text_lines(2, wrapped(2, &text, 6, w), Color::Plain).map(|parts| line(None, parts)));
            lines.push(Line::default());
            return lines;
        }
        let x = if tall { 4 + street::WIDTH } else { 2 };
        let (room, most) = ((w - x - 2).max(8) as usize, if tall { 3 } else { 2 });
        let nobody = about == About::Nobody;
        let end = if nobody { ". " } else { "\n" };
        let in_lines = |text: &str| text.split_inclusive(end).flat_map(|text| crate::text::wrap(text, room, None)).collect::<Vec<String>>();
        // Who is gone stands nowhere else, so that gets as many lines as a window beside it has.
        let limit = if about == About::Ended { 6 } else { most };
        let says = |lines: i32| self.verdict(view, lines * room as i32);
        let says = (most..=limit).rev().map(says).find(|says| in_lines(&says.text).len() <= 6).unwrap_or_else(|| says(most));
        let mut texts = in_lines(&says.text);
        if nobody && texts.len() > most as usize {
            texts = in_lines(&self.all_dark(view, 0)); // the others have to fit in below
        }
        if tall && texts.len() > 6 {
            return self.quiet(view, shown, w, false); // beside the window its end would be lost
        }
        let mut side: Vec<Parts> = if tall && texts.len() < 6 { vec![vec![]] } else { vec![] };
        side.extend(texts.into_iter().map(|text| vec![bold(x, text, says.color)]));
        // The one whose ball of yarn the cat watches: the latest.
        let yarn = shown.iter().filter(|a| nobody && self.light(a) == Light::Yarn).min_by_key(|a| a.quiet);
        if nobody && (tall || yarn.is_some()) {
            let count = |section| shown.iter().filter(|a| self.section(a) == section).count();
            let (working, waiting, unfinished) = (count(Section::Working), count(Section::Waiting), count(Section::Unfinished));
            let counts = [(working, tf!("%d working", working)), (waiting, tf!("%d waiting", waiting))];
            let counts: Vec<String> = counts.into_iter().filter(|(count, _)| *count > 0).map(|(_, text)| text).collect();
            // What the yarn means stands beside it.
            let (text, color) =
                if yarn.is_some() { (tf!("%d left unfinished", unfinished), Color::Thread) } else { (counts.join(", "), Color::Dim) };
            side.extend(tall.then(Vec::new).into_iter().chain([vec![part(x, clip(&text, room), color)]]));
        }
        let odd = self.odd(shown).filter(|_| says.about == About::Stuck);
        let hit = odd.map(|a| Hit::Row(a.id.clone()));
        if !tall {
            let last = side.len() - 1;
            let hit = |i: usize| yarn.filter(|_| i == last).map(|a| Hit::Row(a.id.clone())).or(hit.clone());
            return side.into_iter().enumerate().map(|(i, parts)| line(hit(i), parts)).chain([Line::default()]).collect();
        }
        let hit = hit.or(Some(Hit::Cat));
        let beside = side.into_iter().chain(std::iter::repeat(vec![]));
        let window = street::watching(2, self.lids(Some(says.about)), yarn.is_some());
        let lines = window.into_iter().zip(beside).enumerate().map(|(y, (window, beside))| {
            let below = yarn.filter(|_| y >= 2).map(|a| Hit::Row(a.id.clone())); // above it are the eyes
            line(below.or(hit.clone()), window.into_iter().chain(beside).collect())
        });
        lines.chain([Line::default()]).collect()
    }

    /// A section in one line: whoever deserves a look, else the names.
    fn folded(&self, section: Section, agents: &[&Agent], w: i32) -> Parts {
        if let Some(a) = agents.iter().find(|a| self.sign(a).is_some()).or_else(|| agents.iter().find(|a| self.is_open(a))) {
            return self.brief(a, w);
        }
        if let [a] = agents {
            return self.brief(a, w);
        }
        let new = agents.iter().filter(|a| a.new).count();
        if let (Section::Idle, Some(a), true) = (section, agents.first(), new > 0) {
            let when = ago(a.quiet);
            let text = clip(&tf!("%d done, not viewed", new), (w - 8 - wide(&when)).max(1) as usize).into_owned();
            return vec![part(4, text, Color::Plain), part(w - 2 - wide(&when), when, Color::Dim)];
        }
        let names: Vec<&str> = agents.iter().map(|a| a.name.as_str()).collect();
        let color = if section == Section::Idle { Color::Dim } else { Color::Plain };
        vec![part(4, clip(&names.join(", "), (w - 6).max(1) as usize), color)]
    }

    /// Someone who can wait: the name, and in a word or two what it does.
    fn brief(&self, a: &Agent, w: i32) -> Parts {
        let (text, since) = split_time(&a.doing);
        let open = a.group == Group::Idle && self.is_open(a);
        let (says, color) = match self.kept.sort {
            _ if a.lost => (text.to_owned(), Color::Dim),
            _ if a.stuck => {
                let all = if since.is_empty() { tx("may be stuck").to_owned() } else { tf!("may be stuck, %s", since) };
                let fits = since.is_empty() || wide(&a.name) + wide(&all) <= w - 8;
                (if fits { all } else { tf!("stuck? %s", since) }, Color::Wait)
            }
            1 if a.found => (percent(Row::Agent(a).load()), Color::Dim),
            2 => (if a.priced { money(a.usd) } else { "–".into() }, Color::Dim),
            _ if open => (tx("Has a question").into(), Color::Plain),
            _ if a.left() > 0 => (tf!("%d left", a.left()), if self.section(a) == Section::Unfinished { Color::Plain } else { Color::Dim }),
            _ if a.group == Group::Idle && !since.is_empty() => (since.to_owned(), Color::Dim),
            _ => (capital(briefly(text)), Color::Dim),
        };
        // The name gets what it needs, but leaves some words for the state.
        let room = w - 8;
        let least = if a.stuck { 9 } else { 11 }; // of 20 columns: since when it is stuck counts more
        let name_w = wide(&a.name).min((room - wide(&says)).max(room * least / 20));
        let name = shorten(&a.name, name_w.max(1) as usize);
        let says = clip(&says, (room - wide(&name)).max(1) as usize).into_owned();
        let name = part(4, name, if self.section(a) == Section::Idle && !open { Color::Dim } else { Color::Plain });
        let mut parts = vec![name, part(w - 2 - wide(&says), says, color)];
        parts.extend(self.sign(a).map(|(sign, color)| bold(2, sign, color)));
        parts
    }

    /// The rows of an opened section, three lines each.
    fn folder_lines(&self, view: &View, folder: Folder, w: i32) -> Vec<Line> {
        let mut lines = self.searched_for(w);
        let above = lines.len();
        for row in self.rows_here(view) {
            let hit = Some(Hit::Row(row.id().to_owned()));
            let lit = self.moved && self.selected.as_deref() == Some(row.id());
            let (place, says, color) = match row {
                Row::Agent(a) => {
                    let kind = program(&a.tool);
                    let place = a.machine.clone().unwrap_or_else(|| a.project.clone());
                    let (doing, since) = self.doing(a);
                    // The program stands there whole or not at all, and the time in any case.
                    let after = |text: &str| if text.is_empty() { String::new() } else { format!(" · {text}") };
                    let (since, kind, room) = (after(&since), after(&kind), w - 6);
                    let kind = if wide(doing) + wide(&since) + wide(&kind) <= room { kind } else { String::new() };
                    let says = clip(doing, (room - wide(&since) - wide(&kind)).max(1) as usize).into_owned() + &since + &kind;
                    (place, says, if a.stuck { Color::Wait } else { Color::Dim })
                }
                Row::Other(o) if row.is_known() => (percent(row.load()), gigabytes(o.mem) + &o.at_machine(), Color::Dim),
                Row::Other(o) => ("–".into(), o.machine.clone().unwrap_or_default(), Color::Dim),
            };
            let place = clip(&place, (w / 3) as usize).into_owned();
            let name = shorten(row.name(), (w - 8 - wide(&place)).max(1) as usize).into_owned();
            let mut title = vec![bold(4, name, Color::Plain), part(w - 2 - wide(&place), place, Color::Dim)];
            title.extend(row.agent().and_then(|a| self.sign(a)).map(|(sign, color)| bold(2, sign, color)));
            lines.push(Line { hit: hit.clone(), parts: title, lit });
            lines.push(Line { hit: hit.clone(), parts: vec![part(4, clip(&says, (w - 6).max(1) as usize), color)], lit });
            lines.push(line(hit, vec![]));
        }
        if lines.len() == above {
            let text =
                if above == 0 { tx("Nobody is here now.").to_owned() } else { tf!("Nothing matches “%s”.", visible(&self.query)) };
            lines.extend(text_lines(2, wrapped(2, &text, 3, w), Color::Dim).map(|parts| line(None, parts)));
        }
        if folder == Folder::Section(Section::Idle) {
            let text = if self.kept.idle { tx("Hide older ones") } else { tx("Show all idle agents") };
            let key = Key::Char(first_of(tx("i")));
            lines.extend(button(2, w - 4, &self.key_on(&key), text, Look::Plain).map(|parts| line(Some(Hit::Key(key.clone())), parts)));
        }
        lines
    }

    // ---- what stands at the bottom

    /// What a button says of the key that does the same: nothing to whoever taps, and not while that key is a letter of a text.
    fn key_on(&self, key: &Key) -> String {
        if self.by_keys && !self.typing { name_of(key) } else { String::new() }
    }

    /// Whether a key in the list is about this agent, as its button is. Another one may be selected.
    fn leads_to(&self, key: &Key, a: &Agent) -> bool {
        let selected = self.with_selected(|row| row.agent().map(|a| (a.id.clone(), self.can_answer(a)))).flatten();
        match selected {
            Some((id, can)) if can || *key != Key::Char('a') => id == a.id,
            _ => *key == Key::Char('a') && self.who_asks().is_some_and(|first| first.id == a.id),
        }
    }

    /// What a tap on an agent's one button does, and its words.
    fn main_action(&self, a: &Agent) -> Option<(Key, String)> {
        let (key, text) = self.agent_keys(Some(a)).into_iter().find(|(key, _)| ["a", "p"].contains(key))?;
        let text = if key == "a" { tx("Allow or deny").to_owned() } else { capital(&text) };
        Some((Key::Char(first_of(key)), text))
    }

    /// News of what was just done, above the bar.
    fn news(&mut self, c: &mut Canvas, bottom: i32) {
        self.note = bottom;
        let told = self.told(c.grid.h, c.grid.w);
        let Some((lines, color)) = told.or_else(|| Some((vec![self.on_its_way()?], Color::Plain))) else { return };
        let top = bottom - lines.len() as i32;
        self.note = top;
        self.zones.retain(|(line, ..)| !(top..bottom).contains(line));
        for (i, text) in lines.iter().enumerate() {
            c.grid.clear_row(top + i as i32);
            c.put_bold(top + i as i32, 2, text, color);
            // A tap takes it away. But a warning may have come to lie on the row under More that is to be pressed once more: then the
            // finger is still there.
            let warns = |at: &usize| matches!(self.choices().get(*at), Some((Key::Char('q' | 'l'), ..)));
            let is_there = (top..bottom).contains(&self.tapped);
            let again = self.choice.filter(|at| self.menu && is_there && self.warning().is_some() && warns(at));
            self.zones.push((top + i as i32, 0, c.grid.w, again.map_or(Hit::Key(Key::Opened), Hit::Choice)));
        }
    }

    fn rule(c: &mut Canvas, y: i32, left: i32) {
        let w = c.grid.w;
        c.put(y, 2, &"─".repeat((w - 4).max(0) as usize), Color::Line);
        Self::follows(c, y, left, 0..0);
    }

    /// How many lines follow, on the line below the page, beside the columns that are `taken`.
    fn follows(c: &mut Canvas, y: i32, left: i32, taken: std::ops::Range<i32>) {
        if left <= 0 {
            return;
        }
        let (long, short) = (format!(" {} ", super::below(left)), format!(" ↓ {left} "));
        let right = |text: &str| c.grid.w - 4 - wide(text);
        let places = [(right(&long), &long), (right(&short), &short), (4, &short)];
        let free = |(x, text): &(i32, &String)| *x >= taken.end || x + wide(text) <= taken.start;
        if let Some((x, text)) = places.into_iter().find(free) {
            c.put(y, x, text, Color::Dim);
        }
    }

    /// The three places of the program. `active`: where the user is; `left`: lines that follow.
    pub(super) fn tabs(&mut self, c: &mut Canvas, view: &View, active: usize, left: i32) {
        let (h, w) = (c.grid.h, c.grid.w);
        let y = h - 3;
        self.news(c, y);
        self.zones.retain(|(line, ..)| *line < y);
        Self::rule(c, y, 0);
        let third = (w - 4) / 3;
        let is_bad = !alarms(view).is_empty() || view.machines.iter().any(|m| m.is_ill());
        let is_done = || self.absent().is_some_and(|since| !self.ended(view, since).is_empty());
        let news = is_bad.then_some(("!", Color::Wait)).or_else(|| is_done().then_some(("✓", Color::Ok)));
        for (i, text) in [tx("Agents"), tx("Overview"), tx("More")].into_iter().enumerate() {
            let x = 2 + i as i32 * third;
            let at = x + (third - wide(text)).max(0) / 2;
            if i == active {
                c.put(y, x, &"━".repeat(third as usize), Color::Rim);
                c.put_bold(y + 1, at, text, Color::Head);
            } else {
                c.put(y + 1, at, text, Color::Plain);
                // The last line is theirs, too, unless it names the keys.
                let lines = y..h - i32::from(self.by_keys);
                self.zones.extend(lines.map(|line| (line, x, x + third, Hit::Tab(i))));
            }
            if let Some((sign, color)) = news.filter(|_| i == 1 && active != 1) {
                // In a very narrow window it would stand closer to the next word.
                let gap = i32::from(wide(text) + 2 < third);
                c.put_bold(y + 1, at + wide(text) + gap, sign, color);
            }
        }
        if self.by_keys {
            let mut keys = vec![("← →", tx("page").to_owned()), ("Tab", tx("next button").into()), ("?", tx("all keys").into())];
            keys.push(("q", if active == 0 { tx("quit") } else { tx("back") }.into()));
            while 2 + super::width_of_keys(&keys) > w - 1 && keys.len() > 1 {
                keys.pop_if(|(key, _)| *key == "q").map_or_else(|| drop(keys.remove(0)), drop);
            }
            self.keys_from(c, 2, &keys);
        }
        let x = 2 + active as i32 * third;
        Self::follows(c, y, left, x..x + third);
    }

    fn bar(&mut self, c: &mut Canvas, bar: Bar, left: i32) {
        let (h, w) = (c.grid.h, c.grid.w);
        let y = h - 3;
        self.news(c, y - 1);
        self.zones.retain(|(line, ..)| *line < y - 1);
        for line in y - 1..h {
            c.grid.clear_row(line);
        }
        Self::rule(c, y - 1, left);
        let mut end = w - 2;
        // For whoever goes by keys they stand there, too, rather with shorter words than without them.
        let words = |is_short: bool, key: &Key, text: &str| {
            let word = match key {
                Key::Char('a') if is_short => tx("Review"),
                Key::Char('p') if is_short => tx("Open"),
                _ => text,
            };
            word.to_owned()
        };
        let width_of = |by_keys: bool, key: &Key, text: &str| wide(text) + 4 + if by_keys { wide(&name_of(key)) + 1 } else { 0 };
        let all = |by_keys: bool, is_short: bool| {
            let main = bar.main.as_ref().map_or(0, |(key, text)| width_of(by_keys, key, &words(is_short, key, text)) + i32::from(by_keys));
            main + bar.others.iter().map(|(key, text)| width_of(by_keys, key, text)).sum::<i32>()
        };
        let ways = [(true, false), (true, true), (false, false)].into_iter().filter(|(by_keys, _)| self.by_keys || !by_keys);
        let (by_keys, is_short) =
            ways.into_iter().find(|(by_keys, is_short)| all(*by_keys, *is_short) + 10 <= w - 4).unwrap_or((false, true));
        let key_on = |key: &Key| if by_keys { name_of(key) } else { String::new() };
        let room_of = |key: &Key, text: &str| width_of(by_keys, key, text);
        let others: i32 = bar.others.iter().map(|(key, text)| room_of(key, text)).sum();
        if let Some((key, text)) = bar.main {
            let text = words(is_short, &key, &text);
            // It gets its margins before the way back gets its long name.
            let width = (room_of(&key, &text) + i32::from(by_keys)).max(12).min(w - 12 - others);
            for (i, parts) in button(end - width, width, &key_on(&key), &text, Look::Filled).iter().enumerate() {
                c.parts(y + i as i32, parts);
                self.zones.push((y + i as i32, end - width - 1, w, Hit::Key(key.clone())));
            }
            end -= width + 1;
        }
        for (key, text) in bar.others.into_iter().rev() {
            let width = room_of(&key, &text);
            c.put_bold(y + 1, end - width + 2, &key_on(&key), Color::Head);
            c.put(y + 1, end - 2 - wide(&text), &text, if key == Key::Char('x') { Color::Bad } else { Color::Plain });
            self.zones.extend((y..h).map(|line| (line, end - width, end, Hit::Key(key.clone()))));
            end -= width;
        }
        let room = end - 5;
        let back = if wide(&bar.back) <= room { bar.back } else { capital(tx("back")) };
        c.put_bold(y + 1, 2, "‹", Color::Head);
        c.put(y + 1, 4, &clip(&back, room.max(1) as usize), Color::Head);
        self.zones.extend((y..h).map(|line| (line, 0, end - 1, bar.to.clone())));
    }

    fn search_bar(&mut self, c: &mut Canvas, view: &View) {
        let found = if self.query.is_empty() { String::new() } else { tf!("%d found", self.rows_here(view).len()) };
        self.typing_bar(c, tx("Search:"), &self.query.clone(), &[tx("name, project, activity")], &found);
    }

    /// What the list is searched for, and how to end that.
    fn searched_for(&self, w: i32) -> Vec<Line> {
        if self.query.is_empty() || self.typing {
            return vec![]; // while it is typed it stands below
        }
        let (label, clear) = (tx("Search:"), tx("Clear"));
        let query = visible(&self.query);
        let query = clip(&query, (w - 9 - wide(label) - wide(clear)).max(4) as usize);
        let parts = vec![part(2, format!("{label} {query}"), Color::Head), bold(w - 2 - wide(clear), clear, Color::Head)];
        vec![line(Some(Hit::Key(Key::Esc)), parts), line(Some(Hit::Key(Key::Esc)), vec![])] // two lines for a finger
    }

    /// What is typed, and beside it what else there is to say, above the buttons that end it.
    fn typing_bar(&mut self, c: &mut Canvas, label: &str, text: &Field, hints: &[&str], beside: &str) {
        let y = c.grid.h - 4;
        let main = Some((Key::Enter, tx("Done").to_owned()));
        self.bar(c, Bar { back: tx("Cancel").into(), to: Hit::Key(Key::Esc), others: vec![], main }, 0);
        c.grid.clear_row(y);
        c.put_right(y, c.grid.w - 2, beside, Color::Dim);
        text.draw(c, y, 2, label, hints, c.grid.w - 4 - wide(beside));
    }

    /// A page of text: details, the overview or the help. `links`: lines that lead to an agent.
    /// Returns which lines are in sight.
    pub(super) fn phone_page(
        &mut self,
        c: &mut Canvas,
        view: Option<&View>,
        lines: Vec<Parts>,
        links: &[(usize, String)],
    ) -> std::ops::Range<usize> {
        let above = self.help || self.leaving; // another page, whatever is open below it
        let (h, open) = (c.grid.h, self.detail.clone().filter(|_| !above && self.summary.is_none()));
        let tabs = self.summary.is_some() && !above;
        let bottom = if tabs { h - 3 } else { h - 4 };
        let (room, count) = (bottom.max(1), lines.len() as i32);
        self.scroll = self.scroll.min(count - room).max(0);
        for (i, parts) in lines.iter().enumerate().skip(self.scroll as usize).take(room as usize) {
            let y = i as i32 - self.scroll;
            c.parts(y, parts);
            if let Some((_, id)) = links.iter().find(|(line, _)| *line == i) {
                self.zones.push((y, 0, c.grid.w, Hit::Row(id.clone())));
            }
        }
        let left = (count - room - self.scroll).max(0);
        if let (true, Some(view)) = (tabs, view) {
            self.tabs(c, view, 1, left);
            return self.in_sight(room);
        }
        let back = match self.folder {
            _ if above && self.menu => tx("More").to_owned(),
            _ if above && (self.detail.is_some() || self.summary.is_some()) => capital(tx("back")),
            _ if self.from.is_some() => tx("Overview").to_owned(),
            Some(Folder::Section(section)) => section.label().to_owned(),
            Some(Folder::Others) => tx("OTHER LOAD").to_owned(),
            None => tx("AGENTS").to_owned(),
        };
        let mut bar = Bar { back, to: Hit::Key(Key::Esc), others: vec![], main: None };
        if let Some(a) = open.as_ref().and_then(|open| open.row().agent()) {
            let keys = self.agent_keys(Some(a));
            let has = |key: &str| keys.iter().any(|(known, _)| *known == key);
            bar.main = self.main_action(a);
            // Where there is little room, a message matters more than to stop one that waits.
            let short = matches!(bar.main, None | Some((Key::Char('a'), _)));
            if has("x") && (bar.main.is_none() || short && c.grid.w >= 46 || c.grid.w >= 60) {
                bar.others.push((Key::Char('x'), tx("Stop").into()));
            }
            if has("m") {
                let message = (Key::Char('m'), tx("Message").to_owned());
                if bar.main.is_none() {
                    bar.main = Some(message);
                } else {
                    bar.others.push(message);
                }
            }
            if bar.main.is_none() {
                bar.main = self.visit_key(Some(a)).map(|(_, text)| (Key::Char('p'), capital(&text)));
            }
        }
        self.bar(c, bar, left);
        self.in_sight(room)
    }

    // ---- More

    /// (key, name, how it is now, what it does)
    pub(super) fn choices(&self) -> Vec<(Key, &'static str, &str, &'static str)> {
        let on = |yes: bool| if yes { tx("on") } else { tx("off") };
        let cat = if self.cat().is_empty() { tx("none") } else { self.cat() };
        let idle = if self.kept.idle { tx("Older ones are shown, too") } else { tx("Only the latest are shown") };
        let is_alone = self.view.as_ref().is_none_or(|view| view.machines.is_empty());
        let ways = if is_alone { tx("By name, load or cost") } else { tx("Name, load, cost, machine") };
        vec![
            (Key::Char('/'), tx("Search"), "", tx("Name, project, activity")),
            (Key::Char('w'), tx("Before you go"), "", tx("What may stop your agents")),
            (Key::Char('s'), tx("Sort by"), self.sorted(), ways),
            (Key::Char('i'), tx("All idle agents"), on(self.kept.idle), idle),
            (Key::Char('n'), tx("Notifications"), on(self.kept.alerts), tx("Where whodo runs")),
            (Key::Char('l'), tx("Language"), tx("English"), tx("Switch to Turkish / Türkçe")),
            (Key::Char('c'), tx("The cat's name"), cat, tx("The cat in the windows")),
            (Key::Char('?'), tx("Help"), "", tx("What everything means")),
            (Key::Char('q'), tx("Quit"), "", tx("Your agents keep working")),
        ]
    }

    pub(super) fn more_view(&mut self, c: &mut Canvas, view: &View) {
        let (h, w) = (c.grid.h, c.grid.w);
        c.put_bold(0, 2, tx("MORE"), Color::Head);
        let mut lines = vec![];
        for (i, (_, name, now, about)) in self.choices().into_iter().enumerate() {
            let (hit, lit) = (Some(Hit::Choice(i)), self.choice == Some(i));
            let name = clip(name, (w - 7 - wide(now)).max(1) as usize);
            let title = vec![bold(4, name, Color::Plain), part(w - 2 - wide(now), now, Color::Head)];
            lines.push(Line { hit: hit.clone(), parts: title, lit });
            lines.push(Line { hit: hit.clone(), parts: vec![part(4, clip(about, (w - 6).max(1) as usize), Color::Dim)], lit });
            lines.push(line(hit, vec![]));
        }
        lines.pop();
        let kept = std::mem::replace(&mut self.top, self.scroll);
        let left = self.scrolled(c, lines, 2, if self.naming.is_some() { h - 4 } else { h - 3 });
        self.scroll = std::mem::replace(&mut self.top, kept);
        match self.naming.clone() {
            Some(name) => {
                // In a narrow window the name needs the room, unless there is nothing more to type.
                let (label, used) = (tx("The cat's name:"), super::used(&name));
                let has_room = wide(label) + 18 + wide(&used) + 6 <= w || name_in(&format!("{}x", &*name)) == *name;
                self.typing_bar(c, label, &name, &[tx("no name")], if has_room { &used } else { "" });
            }
            None => self.tabs(c, view, 2, left),
        }
    }

    // ---- before anything is sent

    /// The message, stop or permission being prepared, on a screen of its own. The buttons stay where they are, and what
    /// allows is never where something else was a moment ago.
    pub(super) fn phone_ask(&mut self, c: &mut Canvas) {
        let (h, w) = (c.grid.h, c.grid.w);
        let Some(mut ask) = self.ask.take() else { return };
        self.zones.clear();
        for y in 0..h {
            c.grid.clear_row(y);
        }
        let complete = ask.request.as_ref().is_none_or(|r| r.complete);
        let yes = Key::Char(first_of(tx("y")));
        let no = Key::Char(first_of(tx("n")));
        let mut buttons: Vec<(Option<Key>, &str, Look)> = vec![];
        let (title, color) = match ask.kind {
            Kind::Permit => {
                // Neither answer is the usual one.
                buttons.extend([
                    if complete { (Some(yes), tx("Allow"), Look::Plain) } else { (None, tx("Allow"), Look::Off) },
                    (Some(no), tx("Deny"), Look::Plain),
                    (Some(Key::Esc), tx("Later"), Look::Plain),
                ]);
                (tx("PERMISSION"), Color::Wait)
            }
            Kind::Stop => {
                buttons.extend([(Some(yes), tx("Stop"), Look::Danger), (Some(Key::Esc), tx("Cancel"), Look::Filled)]);
                (tx("STOP"), Color::Bad)
            }
            Kind::Message if ask.sure => {
                buttons.extend([(Some(yes), tx("Send"), Look::Filled), (Some(Key::Esc), tx("Cancel"), Look::Plain)]);
                (tx("SEND THIS?"), Color::Head)
            }
            Kind::Message => {
                let empty = ask.words().trim().is_empty();
                let next = if empty { (None, tx("Continue"), Look::Off) } else { (Some(Key::Enter), tx("Continue"), Look::Filled) };
                buttons.extend([next, (Some(Key::Esc), tx("Cancel"), Look::Plain)]);
                (tx("MESSAGE"), Color::Head)
            }
        };
        // No answer counts before the question could be seen.
        if ask.settles().is_some() && (ask.sure || ask.kind == Kind::Permit) {
            let answers = buttons.iter_mut().filter(|(key, ..)| *key != Some(Key::Esc));
            answers.for_each(|(.., look)| *look = Look::Off);
        }
        // Below each other; in a low window the lesser ones, or all, side by side.
        let count = buttons.len() as i32;
        let rows: Vec<usize> = match h {
            _ if h >= 14 + 3 * count => vec![1; count as usize],
            18.. if count > 2 => vec![1, count as usize - 1],
            _ => vec![count as usize],
        };
        let bottom = h - 3 * rows.len() as i32;

        // Whose it is, in full: a machine's name is never cut.
        c.parts(0, &heading(title, color, ask.place.trim_start_matches(" · "), w));
        let clear = (ask.kind == Kind::Message && !ask.sure && !ask.text.is_empty()).then(|| tx("Clear"));
        if let Some(clear) = clear {
            c.put(0, w - 3 - wide(clear), " ", Color::Plain);
            c.put_bold(0, w - 2 - wide(clear), clear, Color::Head);
        }
        let (mut y, mut text_at) = (1, 0);
        c.grid.focus = Some((y, 2));
        c.put_bold(y, 2, &shorten(&ask.agent.name, (w - 4) as usize), Color::Plain);
        y += 1;
        if let Some(machine) = &ask.agent.machine {
            for text in crate::text::broken(&crate::text::steady(&tf!("on %s", machine)), (w - 4).max(1) as usize) {
                c.put_bold(y, 2, &text, color);
                y += 1;
            }
        } else if h >= 16 {
            c.put(y, 2, &clip(&ask.agent.project, (w - 4) as usize), Color::Dim);
            y += 1;
        }
        y += i32::from(h >= 20);
        match ask.kind {
            Kind::Permit => {
                let tool = ask.request.as_ref().map(|r| r.tool.clone()).unwrap_or_default();
                if h >= 16 {
                    c.parts(y, &heading(tx("ASKS FOR"), Color::Head, &tool, w));
                    y += 1;
                }
                let unsure = ask.unsure();
                // The request itself has at least a line, and one below it that leads on.
                let unsure = if complete { vec![] } else { wrapped(2, unsure, (bottom - y - 2).clamp(1, 5) as usize, w) };
                let end = bottom - 1 - unsure.len() as i32 - if complete { gap(bottom - y) } else { 0 };
                let lines = ask.request.as_ref().map_or(vec![], |r| whole(&r.text, w));
                let page = Self::request_page(&mut ask, (end - y).max(1), w);
                let after = lines.len() as i32 - ask.top - page.len() as i32;
                for (i, (text, color)) in page.iter().enumerate() {
                    c.put_bold(y + i as i32, 2, text, *color);
                }
                if lines.len() > page.len() {
                    // The whole text is the target, far from the button that allows.
                    let hit = Hit::Key(if after > 0 { Key::PageDown } else { Key::Home });
                    self.zones.extend((y..end + 1).map(|line| (line, 0, w, hit.clone())));
                    let text = self.read_on(after, w - 4);
                    let look = if ask.read { Color::Dim } else { Color::Button };
                    c.put_bold(end, 2, &centered(&text, w - 4), look);
                }
                y += page.len() as i32;
                for (i, text) in unsure.iter().enumerate() {
                    c.put(end + 1 + i as i32, 2, text, Color::Wait);
                }
                // What it said helps to decide, where there is room.
                let said = wrapped(2, &ask.agent.note, 6, w);
                if complete && lines.len() <= page.len() && !ask.agent.note.is_empty() && y + 3 + said.len() as i32 <= bottom {
                    c.parts(y + 1, &heading(tx("LATEST REPLY"), Color::Head, "", w));
                    for (i, text) in said.iter().enumerate() {
                        c.put(y + 2 + i as i32, 2, text, Color::Plain);
                    }
                }
                if end <= y - page.len() as i32 {
                    ask.read = false; // not a line of it had room
                }
                if !ask.read && complete {
                    buttons[0] = (None, tx("Allow"), Look::Off); // not before its end was shown
                }
            }
            Kind::Stop => {
                for text in wrapped(2, &super::overview::stopping(&ask.agent), (bottom - y).max(1) as usize, w) {
                    c.put(y, 2, &text, Color::Plain);
                    y += 1;
                }
            }
            Kind::Message => {
                text_at = y;
                let end = bottom - 1 - if ask.sure { gap(bottom - y) } else { 0 };
                let (text, cursor, hidden) = ask.message((end - y).max(1), w);
                let shade = if ask.text.is_empty() { Color::Dim } else { Color::Plain }; // only offered
                for (i, text) in text.iter().enumerate() {
                    c.put(y + i as i32, 2, text, shade);
                }
                if ask.words().is_empty() {
                    c.put(y, 3, &clip(tx("Type your message"), (w - 5) as usize), Color::Dim);
                }
                if let Some((line, x)) = cursor {
                    c.cursor(y + line, 2 + x);
                }
                let after = hidden - ask.top;
                if ask.sure && hidden > 0 {
                    let hit = Hit::Key(if after > 0 { Key::PageDown } else { Key::Home });
                    self.zones.extend((y..end + 1).map(|line| (line, 0, w, hit.clone())));
                    let text = self.read_on(after, w - 4);
                    c.put(end, 2, &centered(&text, w - 4), Color::Dim);
                } else {
                    c.put(end, 2, &clip(ask.arrives(), (w - 4) as usize), Color::Dim);
                }
            }
        }
        self.buttons(c, bottom, rows, buttons);
        // Behind the buttons for whoever goes from one to the next with Tab. It is no place to touch the text.
        let lines = 0..text_at.min(3);
        self.zones
            .extend(clear.into_iter().flat_map(|clear| lines.clone().map(move |y| (y, w - 6 - wide(clear), w, Hit::Key(Key::Clear)))));
        self.ask = Some(ask);
    }

    /// Buttons from line `top` on, so many in each row. One without a key does nothing yet.
    fn buttons(&mut self, c: &mut Canvas, mut top: i32, rows: Vec<usize>, all: Vec<(Option<Key>, &str, Look)>) {
        let mut all = all.into_iter();
        for count in rows {
            let row: Vec<_> = all.by_ref().take(count).collect();
            let count = count as i32;
            let width = (c.grid.w - 4 - 2 * (count - 1)) / count;
            // Without a frame there is room for a long word, but no answer may look more usual than the one beside it.
            let tight = row.iter().any(|(_, text, look)| *look == Look::Plain && wide(text) > width - 2);
            let name = |key: &Option<Key>| key.as_ref().map_or(0, |key| wide(&name_of(key)) + 2);
            let fits = row.iter().all(|(key, text, _)| name(key) + wide(text) <= width - 2); // all of them, or none
            for (j, (key, text, look)) in row.into_iter().enumerate() {
                let x = 2 + j as i32 * (width + 2);
                let look = if look == Look::Plain && tight { Look::Filled } else { look };
                let shown = key.as_ref().map_or(String::new(), |key| self.key_on(key));
                for (y, parts) in (top..).zip(&button(x, width, if fits { &shown } else { "" }, text, look)) {
                    c.parts(y, parts);
                    self.zones.extend(key.as_ref().map(|key| (y, x, x + width, Hit::Key(key.clone()))));
                }
            }
            top += 3;
        }
    }

    /// What stands below a text that goes on, or below its end, in `room` columns.
    fn read_on(&self, after: i32, room: i32) -> String {
        match after {
            ..=0 => tx("↑ Back to its beginning").into(),
            _ if self.by_keys => tf!("↓ Read on, %d more", after),
            _ => {
                let long = tf!("↓ Tap here to read on, %d more", after);
                if wide(&long) <= room { long } else { tf!("↓ Tap to read on, %d more", after) }
            }
        }
    }

    /// Before the first look has ended, or when there is nothing to look at.
    pub(super) fn phone_first(&mut self, c: &mut Canvas, text: &str, color: Color) {
        let (h, w) = (c.grid.h, c.grid.w);
        let mut y = 2;
        if h >= TALL - 12 {
            for (i, parts) in street::painted(2, street::window(Light::Off)).iter().enumerate() {
                c.parts(y + i as i32, parts);
            }
            y += street::TALLEST + 1;
        }
        let mut buttons = vec![(Some(Key::Char('q')), tx("Quit"), Look::Plain)];
        let has_room = h >= 23;
        if self.error.is_some() && (has_room || !self.can_show_demo()) {
            // whodo does that by itself every few seconds, so in a low window it is not worth a button beside the other two.
            buttons.insert(0, (Some(Key::Char('r')), tx("Try again"), if self.can_show_demo() { Look::Plain } else { Look::Filled }));
        }
        if self.can_show_demo() {
            buttons.insert(0, (Some(Key::Char('d')), tx("Look around"), Look::Filled));
        }
        let rows = if has_room { vec![1; buttons.len()] } else { vec![buttons.len()] };
        let bottom = h - 3 * rows.len() as i32;
        for text in wrapped(2, text, (bottom - y).max(1) as usize, w) {
            c.put(y, 2, &text, color);
            y += 1;
        }
        self.buttons(c, bottom, rows, buttons);
    }
}

/// The free lines between what reads on and the button that allows or sends, where `room` leaves any: a finger may be a line too
/// low.
fn gap(room: i32) -> i32 {
    i32::from(room >= 5)
}

fn first_of(key: &str) -> char {
    key.chars().next().unwrap_or(' ')
}
