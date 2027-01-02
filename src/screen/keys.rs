//! What the keys do. Nothing here sends anything: a confirmed action becomes a `Task`.

use super::{Agent, Ask, Choice, Field, Flow, Group, Hit, Key, Kind, Row, Screen, Sent, Task, Visit, app_of, whose};
use std::sync::Arc;

use crate::canvas::{Canvas, Color};
use crate::lang::{Lang, lang, tx};
use crate::state::{LONGEST, SORTS, name_in};
use crate::{clock, tf};

/// How far a key moves the selection or scrolls: a line or, with `false`, ten and more.
fn step_of(key: &Key) -> Option<(i32, bool)> {
    Some(match key {
        Key::Up | Key::Char('k') => (-1, true),
        Key::Down | Key::Char('j') => (1, true),
        Key::PageUp => (-10, false),
        Key::PageDown | Key::Char(' ') => (10, false),
        Key::Home | Key::Char('g') => (-1_000_000, false),
        Key::End | Key::Char('G') => (1_000_000, false),
        _ => return None,
    })
}

impl Screen {
    /// Whether text is being typed: then a line break may be part of a paste.
    pub fn is_typing(&self) -> bool {
        self.typing || self.naming.is_some() || self.ask.as_ref().is_some_and(|ask| ask.kind == Kind::Message && !ask.sure)
    }

    /// Handle one key, on a screen of `h` lines and `w` columns.
    pub fn press(&mut self, key: Key, h: i32, w: i32) -> Flow {
        if super::too_small(h, w) {
            // Hardly anything is shown, so nothing may happen unseen.
            if key == Key::Away {
                self.turns_away(super::has_street(h, w) && self.ask.is_none());
            }
            self.in_front = key == Key::Look || self.in_front && key != Key::Away;
            if matches!(key, Key::Resize | Key::Away) {
                return Flow::GoOn;
            }
            self.look_up();
            // Turning to the window is no answer to what it says.
            if key == Key::Look {
                return Flow::GoOn;
            }
            self.knows(super::has_street(h, w) && self.ask.is_none());
            self.has_seen(clock::mono(), self.ask.is_some());
            self.armed = self.warned.take();
            let goes = matches!(key, Key::Char('q' | 'Q')) && self.may_leave();
            self.armed = None;
            return if goes { Flow::Quit } else { Flow::GoOn };
        }
        self.phone = w < super::PHONE;
        // What is typed into a field tells nothing: a phone has letters, too.
        if !matches!(key, Key::Resize | Key::Look | Key::Away | Key::Tap(..) | Key::Wheel(_)) && !self.is_typing() {
            self.by_keys = true;
        }
        // The user is here. What he presses or taps may lead to another page.
        if !matches!(key, Key::Resize | Key::Look | Key::Away) {
            self.knows(self.is_about_all());
        }
        let key = match key {
            Key::Resize => {
                self.finger = None;
                self.show = true; // what is chosen has to stay in sight
                return Flow::GoOn;
            }
            Key::Away => {
                self.turns_away(self.is_about_all());
                self.in_front = false;
                return Flow::GoOn;
            }
            Key::Look => {
                self.in_front = true;
                // The cat knows whoever comes back.
                if clock::now() - self.kept.last > 60.0 {
                    self.touched = Some(clock::mono());
                }
                self.look_up();
                return Flow::GoOn;
            }
            Key::Tap(..) | Key::Wheel(_) => match self.tap(&key) {
                Some(key) => key,
                None => return Flow::GoOn,
            },
            Key::Next | Key::Previous if !self.phone => return Flow::GoOn,
            Key::Next | Key::Previous => key,
            key => match (self.finger.take(), self.beside(&key)) {
                (Some((finger, since)), _) if key == Key::Enter => {
                    // Before anyone saw what Tab chose, it is a part of a paste and no answer. Tab has to choose again: the
                    // next Enter may be the same one, held down.
                    let pressed = self.pressed.unwrap_or_else(clock::mono);
                    if self.ask.as_ref().is_some_and(|ask| ask.sure) && since.is_none_or(|since| pressed - since < 0.2) {
                        return Flow::GoOn;
                    }
                    match self.hit(finger) {
                        Some(key) => key,
                        None => return Flow::GoOn,
                    }
                }
                (_, Some(page)) => self.hit(page).unwrap_or(Key::Opened),
                _ if key == Key::Right && !self.is_typing() => return Flow::GoOn,
                _ => key,
            },
        };
        let at = self.pressed.take().unwrap_or_else(clock::mono);
        let before = (self.shown_page(), self.said_until);
        self.armed = self.warned.take();
        let flow = self.pressed_at(key, at, h);
        self.armed = None; // after any other key he is warned again
        // What was done on another page is told there.
        if self.shown_page() != before.0 && self.said_until == before.1 && self.ask.is_none() {
            self.said_until = 0.0;
        }
        flow
    }

    /// Which page is open, for whatever belongs to one.
    fn shown_page(&self) -> (bool, bool, bool, bool, bool) {
        (self.help, self.leaving, self.summary.is_some(), self.detail.is_some(), self.menu)
    }

    fn pressed_at(&mut self, key: Key, at: f64, h: i32) -> Flow {
        self.welcome = false;
        self.look_up();
        // `a next: …` leads to the one that it names, whoever is selected or open.
        let next = self.next.take_if(|next| self.is_next_shown && key == Key::Char('a') && next.key == "a");
        if let Some(next) = next {
            (self.leaving, self.summary, self.detail, self.from, self.scroll) = (false, None, None, None, 0);
            self.below.clear();
            self.select(next.id);
        }
        // What was told goes with the next key, unless that was on its way already. On a phone it lies over the page.
        let is_covered = self.ask.is_some() || !self.phone && (self.typing || self.naming.is_some());
        if !self.has_seen(at, is_covered) && (self.phone || at - self.said_at > 1.0) {
            self.said_until = 0.0;
        }
        if matches!(key, Key::Next | Key::Previous) {
            self.point(key == Key::Next);
            return Flow::GoOn;
        }
        if self.ask.is_some() {
            self.answer(key, at);
        } else if self.naming.is_some() {
            self.type_name(key);
        } else if key == Key::Touch {
            self.touch();
        } else if self.typing {
            self.type_query(key);
        } else if matches!(key, Key::Paste(_)) {
            // Where nothing is typed it is no key.
        } else if key == Key::Opened {
            // The tap has done it all.
        } else if self.menu && !self.help && !self.leaving && self.view.is_some() {
            return self.choose(key, h);
        } else {
            return self.command(key, h);
        }
        self.follow();
        Flow::GoOn
    }

    /// A key was pressed: whether a failure was in sight, which it takes away. One that was on its way when that came was not
    /// for it. `is_covered`: a field stands in its place, and what is typed there takes nothing away.
    fn has_seen(&mut self, at: f64, is_covered: bool) -> bool {
        if is_covered {
            self.seen = None;
        }
        let Some(since) = self.seen else { return false };
        if at - since > 0.5 {
            self.failures.pop_front();
            self.seen = None;
        }
        true
    }

    /// The user is here now.
    fn look_up(&mut self) {
        let now = clock::now();
        self.away = self.absent();
        if now - self.kept.last > super::AWAY {
            self.absences.push((self.kept.last, now));
        }
        self.kept.last = now;
    }

    /// The page of a phone that an arrow leads to: the three of them stand beside each other.
    fn beside(&self, key: &Key) -> Option<Hit> {
        let typing = self.ask.is_some() || self.typing || self.naming.is_some();
        let deeper = typing || self.help || self.leaving || self.detail.is_some() || self.folder.is_some();
        if !self.phone || deeper || self.view.is_none() {
            return None;
        }
        let here = if self.menu { 2 } else { usize::from(self.summary.is_some()) };
        match key {
            Key::Right if here < 2 => Some(Hit::Tab(here + 1)),
            Key::Left if here > 0 => Some(Hit::Tab(here - 1)),
            _ => None,
        }
    }

    /// Go to the next thing that a finger could press and no arrow reaches, or to the one before; behind the last one to none.
    fn point(&mut self, on: bool) {
        let mut places: Vec<&Hit> = vec![];
        // In a bar the main button stands on the right, and comes first: one key leads to what nearly everybody wants there.
        for (.., hit) in &self.zones {
            let reached = match hit {
                Hit::Tab(_) | Hit::Choice(_) | Hit::Cat => true,
                Hit::Row(_) => self.summary.is_none(),
                // To read on, to take news away, and what is on the page beside.
                Hit::Key(key) => matches!(key, Key::PageDown | Key::Home | Key::Opened | Key::Char('o')),
                Hit::On(..) | Hit::Folder(_) | Hit::Back => false,
            };
            if !reached && !places.contains(&hit) {
                places.push(hit);
            }
        }
        let at = self.finger.as_ref().and_then(|(finger, _)| places.iter().position(|hit| *hit == finger));
        let next = match at {
            None if on => Some(0),
            None => places.len().checked_sub(1),
            Some(at) if on => Some(at + 1),
            Some(at) => at.checked_sub(1),
        };
        self.finger = next.and_then(|at| places.get(at)).map(|hit| ((*hit).clone(), None));
    }

    /// What was drawn is on the terminal now.
    pub fn shown(&mut self) {
        if let Some((_, since @ None)) = &mut self.finger {
            *since = Some(clock::mono());
        }
    }

    /// Show where Tab went to, as long as it is there.
    pub(super) fn point_out(&mut self, c: &mut Canvas) {
        let Some((finger, since)) = self.finger.take() else { return };
        let lines: Vec<(i32, i32)> = self.zones.iter().filter(|(.., hit)| *hit == finger).map(|(y, from, ..)| (*y, *from)).collect();
        // What stands in the line of a title is one line high, whatever a finger may hit below it.
        let sign = |y: i32, x: i32| c.grid.row(y).get(x as usize).map_or(' ', |cell| cell.sign[0]);
        let in_title = lines.first().is_some_and(|(y, from)| sign(*y, *from) == '─');
        let lines = if in_title { lines[..1].to_vec() } else { lines };
        // In front of a button that begins where it can be hit.
        let free = lines.iter().all(|(y, from)| c.grid.row(*y).get(*from as usize).is_some_and(|cell| cell.sign[0] == ' '));
        for (y, from) in &lines {
            c.put_bold(*y, (from - i32::from(!free)).max(0), "▌", Color::Lamp);
        }
        // Its words, in the middle of the frame if it has one.
        let is_word = |cell: &crate::canvas::Cell| cell.sign[0].is_alphanumeric();
        let word = |(y, from): &(i32, i32)| Some((*y, c.grid.row(*y).iter().skip(*from as usize).position(is_word)? as i32 + from));
        if let Some((y, x)) = lines.iter().find_map(word) {
            c.grid.focus = Some((y, x));
        }
        if !lines.is_empty() {
            self.finger = Some((finger, since));
        }
    }

    fn command(&mut self, key: Key, h: i32) -> Flow {
        let open = self.help || self.leaving || self.detail.is_some() || self.summary.is_some();
        let step = step_of(&key);
        // What a page that only tells something knows besides scrolling; any other key closes it.
        let is_for_page = match key {
            Key::Char('?' | 'r' | 'R') => true,
            Key::Char('a' | 'A') => self.who_asks().is_some(),
            Key::Char('w' | 'W') => !self.leaving,
            Key::Char('o' | 'O') => self.leaving,
            _ => false,
        };
        match (&key, step) {
            (Key::Char('q' | 'Q'), _) => {
                if !open && self.folder.is_none() {
                    return if self.may_leave() { Flow::Quit } else { Flow::GoOn };
                }
                self.close();
            }
            // On a phone the arrows read on in the details, for nothing else might.
            (_, Some((step, line))) if open && (!line || self.help || self.leaving || self.summary.is_some() || self.phone) => {
                let page = (h - if self.phone { 4 } else { 3 }).max(1);
                self.scroll += if step.abs() == 10 { step.signum() * page } else { step };
                self.scroll = self.scroll.clamp(0, 1_000_000);
            }
            _ if self.help || !is_for_page && (self.leaving || self.summary.is_some()) => self.close(),
            (Key::Char('?'), _) => {
                self.help = true;
                self.below.push(std::mem::take(&mut self.scroll));
            }
            (Key::Char('l' | 'L'), _) => {
                if !self.may(tx("Your unsent message would be lost. Once more to switch")) {
                    return Flow::GoOn;
                }
                let other = lang().other();
                self.tasks.push(Task::Save(Choice::Lang(other)));
                return Flow::Speak(other);
            }
            (Key::Char('r' | 'R'), _) => {
                self.tasks.push(Task::Retry);
                self.say(tx("Refreshing"), true);
            }
            (Key::Char('n' | 'N'), _) => {
                self.kept.alerts = !self.kept.alerts;
                self.tasks.push(Task::Save(Choice::Alerts(self.kept.alerts)));
                let text = if self.kept.alerts {
                    tx("Notifications on: agents that need you, and urgent warnings")
                } else {
                    tx("Notifications off")
                };
                self.say(text, true);
            }
            (Key::Char('d' | 'D'), _) if self.can_show_demo() => return Flow::Demo,
            _ if self.view.is_none() => {}
            (Key::Char('a' | 'A'), _) => {
                // The first line says who needs the user, so this leads there, whatever is open or selected.
                // The overview and the page before you go are about everybody, whoever is selected or open below them.
                let is_of_all = self.leaving || self.summary.is_some();
                if is_of_all {
                    (self.leaving, self.summary, self.detail, self.from, self.scroll) = (false, None, None, None, 0);
                    self.below.clear();
                }
                let can = |row: Row| row.agent().is_some_and(|a| self.can_answer(a));
                let is_chosen = !is_of_all && (self.detail.is_some() || self.with_selected(can).unwrap_or(false));
                if let Some(first) = self.who_asks().filter(|_| !is_chosen).map(|a| a.id.clone()) {
                    self.select(first);
                }
                self.prepare(Kind::Permit);
            }
            (Key::Char('m' | 'M'), _) => self.prepare(Kind::Message),
            (Key::Char('x' | 'X'), _) => self.prepare(Kind::Stop),
            (Key::Char('p' | 'P'), _) => self.visit(),
            (Key::Char('o' | 'O'), _) => {
                (self.leaving, self.scroll) = (false, 0);
                self.below.clear();
                self.summary = Some(self.away.take().unwrap_or_else(|| clock::now() - 3600.0));
            }
            (Key::Char('w' | 'W'), _) => {
                self.leaving = true;
                self.below.push(std::mem::take(&mut self.scroll));
                self.tasks.push(Task::Leave);
            }
            (Key::Enter, _) => {
                (self.moved, self.scroll) = (true, 0);
                if !self.leave_details() {
                    self.detail = self.with_selected(|row| row.kept());
                }
            }
            // The innermost first.
            (Key::Esc | Key::Left, _) => match () {
                () if self.leave_details() => {}
                () if !self.query.is_empty() => self.query.clear(),
                () => drop(self.leave_folder()),
            },
            (Key::PageUp | Key::PageDown | Key::Char(' '), _) if !self.phone => self.turn_page(key != Key::PageUp),
            (_, Some((step, _))) => self.move_by(step),
            _ if self.detail.is_some() => {}
            (Key::Char(','), _) if self.phone => (self.menu, self.choice, self.scroll) = (true, Some(0), 0),
            (Key::Char('/'), _) => {
                self.searched = Some((self.selected.clone(), self.moved, self.folder, self.top));
                self.typing = true;
                self.query.clear();
            }
            (Key::Char('c' | 'C'), _) => self.naming = Some(Field::from(self.cat())),
            (Key::Char('s' | 'S'), _) => {
                let kinds = if self.view.as_ref().is_some_and(|view| view.machines.is_empty()) { SORTS - 1 } else { SORTS };
                self.kept.sort = (self.kept.sort + 1) % kinds;
                self.loads.clear();
                self.tasks.push(Task::Save(Choice::Sort(self.kept.sort)));
                self.say(tx("Sorted by ").to_owned() + self.sorted(), true);
            }
            (Key::Char('b' | 'B' | 'i' | 'I'), _) => self.show_idle(),
            _ => {}
        }
        self.follow();
        Flow::GoOn
    }

    /// One step back.
    fn close(&mut self) {
        if self.help || self.leaving {
            (self.leaving, self.help) = (self.leaving && self.help, false);
            self.scroll = self.below.pop().unwrap_or(0);
        } else if self.summary.take().is_some() || !self.leave_details() && !self.leave_folder() {
            self.scroll = 0;
        }
    }

    /// From the details back to the list, or to the overview that led there; false if none are open.
    pub(super) fn leave_details(&mut self) -> bool {
        let left = self.detail.take().is_some();
        if left {
            self.show = true; // once it was read it may stand elsewhere
            let from = self.from.take();
            (self.summary, self.scroll) = (from.map(|(since, _)| since), from.map_or(0, |(_, scroll)| scroll));
        }
        left
    }

    /// Back from an opened group to everything; false if there is none.
    fn leave_folder(&mut self) -> bool {
        let left = self.folder.take().is_some();
        if left {
            (self.moved, self.top) = (false, 0);
        }
        left
    }

    /// A key on a phone's page More. The letters do there what they do everywhere.
    fn choose(&mut self, key: Key, h: i32) -> Flow {
        let keys: Vec<Key> = self.choices().into_iter().map(|(key, ..)| key).collect();
        match key {
            Key::Up | Key::Down | Key::Char('j' | 'k') => {
                let last = keys.len() - 1;
                self.choice = Some(match self.choice {
                    None => 0,
                    Some(at) if matches!(key, Key::Up | Key::Char('k')) => at.saturating_sub(1),
                    Some(at) => (at + 1).min(last),
                });
                (self.show, self.rolled) = (true, false);
            }
            Key::Enter => {
                let Some(key) = self.choice.and_then(|at| keys.into_iter().nth(at)) else { return Flow::GoOn };
                if key == Key::Char('q') {
                    return if self.may_leave() { Flow::Quit } else { Flow::GoOn };
                }
                self.menu = key != Key::Char('/');
                return self.command(key, h);
            }
            Key::Esc | Key::Left | Key::Char('q' | 'Q' | ',') => (self.menu, self.scroll) = (false, 0),
            Key::Char('s' | 'S' | 'i' | 'I' | 'b' | 'B' | 'n' | 'N' | 'l' | 'L' | 'r' | 'R' | '?') => return self.command(key, h),
            Key::Char(_) => {
                self.menu = false;
                return self.command(key, h);
            }
            _ => {}
        }
        self.follow();
        Flow::GoOn
    }

    fn show_idle(&mut self) {
        self.kept.idle = !self.kept.idle;
        self.tasks.push(Task::Save(Choice::Idle(self.kept.idle)));
        if !self.kept.idle {
            self.fresh.clear();
            // Being selected alone does not keep one in sight now.
            let held = std::mem::replace(&mut self.moved, false);
            let view = self.view.clone();
            let seen = view.is_some_and(|view| self.rows(&view).iter().any(|row| Some(row.id()) == self.selected.as_deref()));
            self.moved = held && seen;
        }
        self.say(if self.kept.idle { tx("Showing all idle agents") } else { tx("Older idle agents are hidden") }, true);
    }

    /// The key that a tap or a turn of the wheel stands for.
    fn tap(&mut self, key: &Key) -> Option<Key> {
        self.finger = None;
        let (x, y) = match key {
            Key::Wheel(turn) if (self.detail.is_some() || self.summary.is_some() || self.help || self.leaving) && self.ask.is_none() => {
                self.scroll = (self.scroll + 3 * turn).clamp(0, 1_000_000);
                return None;
            }
            Key::Wheel(turn) if self.phone && self.ask.is_none() => {
                let top = if self.menu { &mut self.scroll } else { &mut self.top };
                *top = (*top + 3 * turn).clamp(0, 1_000_000);
                self.rolled = true;
                return None;
            }
            Key::Wheel(turn) => return Some(if *turn > 0 { Key::Down } else { Key::Up }),
            Key::Tap(x, y) => (*x, *y),
            _ => return None,
        };
        (self.keys_only, self.by_keys, self.tapped) = (false, false, y);
        let at = |zones: &[super::Zone]| {
            zones.iter().find(|(line, from, to, _)| *line == y && (*from..*to).contains(&x)).map(|(.., hit)| hit.clone())
        };
        let hit = at(&self.zones)?;
        // The list moved under the finger: nobody meant what has just come to be there.
        if self.before.as_ref().is_some_and(|(before, when)| clock::mono() - when < 0.5 && at(before).as_ref() != Some(&hit)) {
            return None;
        }
        self.hit(hit)
    }

    /// The key that such a place stands for.
    fn hit(&mut self, hit: Hit) -> Option<Key> {
        if !matches!(hit, Hit::Key(Key::Enter | Key::Esc | Key::Opened) | Hit::Cat) {
            self.naming = None;
        }
        match hit {
            Hit::Cat => {
                self.typing = false;
                Some(Key::Touch)
            }
            Hit::Key(key) => {
                self.typing &= matches!(key, Key::Enter | Key::Esc | Key::Opened); // a tap is no letter
                Some(key)
            }
            Hit::Row(id) => {
                // Select it and open its details. The overview and the windows show everybody.
                (self.from, self.detail, self.typing) = (self.summary.take().map(|since| (since, self.scroll)), None, false);
                self.select(id);
                Some(Key::Enter)
            }
            Hit::On(id, key) => {
                (self.selected, self.moved, self.typing) = (Some(id), true, false);
                Some(key)
            }
            Hit::Back => {
                self.typing = false;
                self.leave_folder();
                Some(Key::Opened)
            }
            Hit::Folder(folder) => {
                (self.folder, self.moved, self.top, self.typing) = (Some(folder), false, 0, false);
                Some(Key::Opened)
            }
            Hit::Tab(place) => {
                (self.help, self.leaving, self.summary, self.from, self.detail, self.typing) = (false, false, None, None, None, false);
                self.below.clear();
                (self.menu, self.choice, self.scroll) = (place == 2, None, 0);
                self.leave_folder();
                Some(if place == 1 { Key::Char('o') } else { Key::Opened })
            }
            Hit::Choice(at) => {
                (self.choice, self.rolled) = (Some(at), false);
                Some(Key::Enter)
            }
        }
    }

    fn type_query(&mut self, key: Key) {
        match key {
            Key::Enter => self.typing = false,
            Key::Esc => {
                self.typing = false;
                self.query.clear();
                // Nothing was found that he wanted, so he is where he was.
                if let Some(place) = self.searched.take() {
                    (self.selected, self.moved, self.folder, self.top) = place;
                }
            }
            Key::Up => self.move_by(-1),
            Key::Down => self.move_by(1),
            _ => self.query.press(&key),
        }
    }

    /// The cat blinks, and the user hears who it is.
    fn touch(&mut self) {
        self.touched = Some(clock::mono());
        let text = match (self.cat(), self.phone) {
            ("", true) => tx("The cat has no name. Give it one under More").into(),
            ("", false) => tx("The cat has no name. Press c to give it one").into(),
            (name, true) => tf!("This is %s. You can rename the cat under More", name),
            (name, false) => tf!("This is %s. Press c to rename the cat", name),
        };
        self.say(text, true);
    }

    /// A key while the cat gets a name.
    fn type_name(&mut self, key: Key) {
        let Some(mut name) = self.naming.take() else { return };
        match key {
            Key::Esc => return,
            Key::Enter => {
                let name = name.trim().to_owned();
                let text = if name.is_empty() { tx("The cat has no name now").into() } else { tf!("The cat is called %s now", &name) };
                self.say(text, true);
                self.tasks.push(Task::Save(Choice::Cat(name.clone())));
                self.kept.cat = Some(name);
                return;
            }
            _ => {}
        }
        // A letter that has no room is not typed, and of a pasted text as many are as have.
        let keys = match key {
            Key::Paste(text) => text.trim().chars().map(|c| Key::Char(if c.is_whitespace() { ' ' } else { c })).collect(),
            key => vec![key],
        };
        for key in &keys {
            let mut new = name.clone();
            new.press(key);
            // A space in front may be left of a word that he has deleted there. It goes when the name is saved.
            let words = new.trim_start();
            if new.len() > name.len() && (name_in(words) != words || super::wide(&new) > LONGEST as i32) {
                break;
            }
            name = new;
        }
        self.naming = Some(name);
    }

    /// To the last row in sight, which is one of the first then, or the other way round: so no row is passed over.
    fn turn_page(&mut self, on: bool) {
        let edge = self.edges.as_ref().map(|(first, last)| if on { last } else { first });
        match edge.filter(|edge| Some(*edge) != self.selected.as_ref()).cloned() {
            Some(edge) => {
                (self.selected, self.moved) = (Some(edge), true);
                self.top = if on { i32::MAX / 2 } else { 0 };
            }
            None => self.move_by(if on { 1 } else { -1 }),
        }
    }

    fn move_by(&mut self, step: i32) {
        (self.moved, self.show, self.rolled) = (true, true, false);
        let Some(view) = self.view.clone() else { return };
        let rows = self.rows_here(&view);
        let at = rows.iter().position(|row| Some(row.id()) == self.selected.as_deref()).unwrap_or(0) as i32;
        let Some(row) = rows.get((at + step).clamp(0, (rows.len() as i32 - 1).max(0)) as usize) else { return };
        self.selected = Some(row.id().into());
        if self.detail.is_some() {
            self.detail = Some(row.kept());
            self.scroll = 0;
        }
    }

    /// Something about the selected row.
    pub(super) fn with_selected<T>(&self, tell: impl FnOnce(Row) -> T) -> Option<T> {
        if let Some(open) = &self.detail {
            return Some(tell(open.row()));
        }
        let view = self.view.as_ref()?;
        self.rows(view).into_iter().find(|row| Some(row.id()) == self.selected.as_deref()).map(tell)
    }

    /// On a phone that passes on no taps. Whoever holds it is not at the computer, where p would open something.
    pub(super) fn is_held(&self) -> bool {
        self.phone && self.keys_only
    }

    /// Begin a message, a stop or a permission.
    fn prepare(&mut self, kind: Kind) {
        let Some(agent) = self.with_selected(|row| row.agent().cloned()).flatten() else {
            return self.say(tx("Select an agent first"), false);
        };
        if agent.watch_only {
            let machine = agent.machine.as_deref().unwrap_or_default();
            return self.say(tf!("whodo only watches %s: watch-only in config.ini", machine), false);
        }
        let (waiting, more) = (self.requests(&agent), Self::asks_more(&agent));
        if kind == Kind::Permit && waiting.is_empty() && !more && !agent.lost {
            let (text, well) = match agent.requests.is_empty() {
                true => (tx("It is not asking for permission"), false),
                false => (tx("Your answer is on its way"), true),
            };
            return self.say(text, well);
        }
        // OpenCode's server takes a yes or no, but what a question is answered with is chosen in its window.
        if agent.alone && (!agent.takes_orders() || kind == Kind::Permit && waiting.is_empty() && more) {
            let there = self.leads(&agent) && Self::has_place(&agent);
            let text = match (app_of(&agent), kind) {
                ("", Kind::Stop) => tx("Stop it in its own terminal").to_owned(),
                ("", Kind::Permit) => tx("Answer in its own terminal").into(),
                ("", Kind::Message) => tx("Write to it in its own terminal").into(),
                (app, Kind::Stop) => tf!("Stop it in %s", app),
                (app, Kind::Permit) => tf!("Answer in %s", app),
                (app, Kind::Message) => tf!("Write to it in %s", app),
            };
            return self.say(if there { text + tx(". Press p to go there") } else { text }, false);
        }
        if agent.lost {
            return self.say(tx("No connection to its machine"), false);
        }
        if kind == Kind::Stop && !super::is_at_it(&agent) {
            return self.say(tx("It is not running"), false);
        }
        let (mut text, mut request, mut place) = (Field::default(), None, String::new());
        if kind == Kind::Permit {
            request = waiting.first().map(|r| (*r).clone());
            if waiting.len() > 1 {
                place = format!(" · 1 / {}", waiting.len());
            }
            if request.is_none() {
                let leads = self.leads(&agent);
                let text = if leads {
                    tx("It has a question. Press p to answer it in Paseo")
                } else {
                    tx("It has a question. Answer it in the Paseo app")
                };
                return self.say(text, false);
            }
        }
        if kind == Kind::Message
            && let Some(draft) = self.kept(&agent)
        {
            text = draft; // it lives in the question now
        }
        // To one that has stopped too early nearly everybody writes the same, unless it has asked something or a job starts it again.
        let has_left = agent.group == Group::Idle && agent.left() > 0 && agent.asks.is_empty() && !crate::words::job_goes_on(&agent);
        let offer = (kind == Kind::Message && has_left).then(|| go_on(&agent));
        self.ask = Some(Ask {
            kind,
            agent,
            text,
            request,
            allow: false,
            place,
            offer,
            top: 0,
            read: false,
            missing: 0,
            width: 0,
            room: 1,
            size: (0, 0),
            sure: kind != Kind::Message,
            at: clock::mono(),
        });
    }

    /// Open the selected agent in the Paseo app, or bring its terminal or app to the front.
    fn visit(&mut self) {
        let Some(a) = self.with_selected(|row| row.agent().cloned()).flatten() else {
            return self.say(tx("Select an agent first"), false);
        };
        self.moved = true; // it stays the selected one, wherever it stands next
        if a.alone {
            match (&a.machine, a.process()) {
                (Some(machine), _) if !super::is_here(&a) && !app_of(&a).is_empty() => {
                    self.say(tf!("It runs in %s", &format!("{}, {machine}", app_of(&a))), false)
                }
                (Some(machine), Some(pid)) if !super::is_here(&a) && a.can_be_visited => {
                    self.say_for(tf!("Going to its terminal on %s…", machine), true, 30.0);
                    let visit = Visit { id: a.id.clone(), machine: machine.clone(), pid, is_held: self.is_held(), trip: Arc::default() };
                    self.tasks.push(Task::Visit(Box::new(visit)));
                }
                (Some(machine), _) if !super::is_here(&a) => {
                    self.say(tf!("It runs in a terminal on %s. whodo can show it here if it runs in tmux there", machine), false)
                }
                (_, Some(_)) if a.tool == "opencode" && !a.app.is_empty() => {
                    let text = tx("Opening in OpenCode: ").to_owned() + &a.name;
                    self.say(text.as_str(), true);
                    self.tasks.push(Task::Open(format!("opencode://session/{}", escaped(&a.full)), text));
                }
                (_, Some(pid)) => self.tasks.push(Task::GoTo(pid)),
                _ if a.tool == "opencode" && a.near.is_empty() => {
                    self.say_for(tf!("No window shows it: opencode -s %s", &a.full), false, 12.0)
                }
                _ => self.say(tf!("Its terminal is not known. The agent works in: %s", &a.project), false),
            }
            return;
        }
        if a.server.is_empty() {
            return self.say(tx("Could not open Paseo on this computer"), false);
        }
        // The link is made here, so another machine cannot have anything else opened.
        let link = format!("paseo://h/{}/agent/{}", escaped(&a.server), escaped(&a.full));
        let text = tx("Opening in Paseo: ").to_owned() + &a.name;
        self.say(text.as_str(), true);
        self.tasks.push(Task::Open(link, text));
    }

    /// A key while a message, stop or permission is being prepared.
    pub(super) fn answer(&mut self, key: Key, at: f64) {
        let Some(mut ask) = self.ask.take() else { return };
        // Keys right after the question are the rest of a paste, not an answer.
        let settled = at - ask.at > super::SETTLED;
        let is = |key: &Key, letter: &str| matches!(key, Key::Char(c) if c.to_lowercase().eq(letter.chars()));
        let (yes, no) = (is(&key, tx("y")), is(&key, tx("n")));
        // q leads back from everything, but it is a letter of a message.
        if key == Key::Esc || settled && is(&key, "q") && (ask.sure || ask.kind != Kind::Message) {
            // What was only offered is there again the next time, and nothing of his own is lost.
            let is_own = !ask.text.trim().is_empty() && ask.offer.as_deref() != Some(&*ask.text);
            let text = match ask.kind {
                Kind::Message if is_own => tx("Not sent. Your text is kept"),
                Kind::Message => tx("Canceled. Nothing was sent"),
                Kind::Permit => tx("No decision made. The agent is still waiting"),
                Kind::Stop => tx("Canceled. The agent was not stopped"),
            };
            if ask.kind == Kind::Message && is_own {
                self.keep(&ask.agent, clock::mono(), ask.text);
            }
            return self.say(text, true);
        }
        match ask.kind {
            Kind::Permit => {
                if let Some((step, _)) = step_of(&key) {
                    let page = ask.room.max(1); // a page at most, so that no part is jumped over
                    ask.top = if key == Key::Home { 0 } else { ask.top + step.clamp(-page, page) };
                } else if settled
                    && ask.missing == 0
                    && (no || yes && ask.read)
                    && let Some(request) = ask.request.clone()
                {
                    ask.allow = yes;
                    self.answered.insert((whose(&ask.agent), request.id.clone()), false); // not asked again while Paseo still lists it
                    let verb = if yes { "allow" } else { "deny" };
                    let mut command = match ask.agent.alone {
                        true => ["opencode", verb, &request.id].map(str::to_owned).to_vec(),
                        false => ["paseo", "permit", verb, &ask.agent.full, &request.id].map(str::to_owned).to_vec(),
                    };
                    if yes && !request.input.is_empty() {
                        command.push(format!("--input={}", request.input));
                    }
                    return self.send(ask, command);
                }
            }
            _ if ask.sure => {
                if ask.kind == Kind::Message
                    && let Some((step, _)) = step_of(&key)
                {
                    let page = ask.room.max(1);
                    ask.top = if key == Key::Home { 0 } else { ask.top + step.clamp(-page, page) };
                } else if yes && settled {
                    let full = ask.agent.full.clone();
                    let program = if ask.agent.alone { "opencode" } else { "paseo" };
                    let command = if ask.kind == Kind::Stop {
                        vec![program.into(), "stop".into(), full]
                    } else {
                        let how = if ask.joins() { "steer" } else { "queue" }; // Paseo's default would cut a running turn off
                        let text = format!("--prompt={}", ask.text.trim());
                        if ask.agent.alone {
                            vec![program.into(), how.into(), full, text]
                        } else {
                            let words = [program, "send", "--no-wait", "--behavior", how].map(str::to_owned);
                            words.into_iter().chain([text, full]).collect()
                        }
                    };
                    return self.send(ask, command);
                }
            }
            _ if key == Key::Enter && !ask.words().trim().is_empty() => {
                ask.text = Field::from(ask.words());
                (ask.sure, ask.at, ask.top) = (true, clock::mono(), 0);
            }
            _ if matches!(key, Key::Right | Key::End) && ask.text.is_empty() => ask.text = Field::from(ask.words()),
            _ => ask.text.press(&key),
        }
        self.ask = Some(ask);
    }

    fn send(&mut self, ask: Ask, command: Vec<String>) {
        self.said_until = 0.0;
        if ask.kind == Kind::Permit && !ask.allow {
            (self.selected, self.moved) = (Some(ask.agent.id.clone()), true); // he may want to tell it why
        }
        let text = if ask.kind == Kind::Stop { tx("Stopping…") } else { tx("Sending…") };
        // The name may stand in the terminal once whodo is closed, where others can read it.
        let name = crate::words::plainly(ask.agent.title()) + &ask.agent.at_machine();
        self.sent.push(Sent { at: ask.at, id: ask.agent.id.clone(), name, text });
        self.tasks.push(Task::Act(Box::new(ask), command));
    }
}

impl Screen {
    /// Tell which language it is now, and how to go back. On a phone the page stays open where that was chosen.
    pub fn spoke(&mut self, phone: bool) {
        self.menu = phone;
        if phone {
            let at = self.choices().iter().position(|(key, ..)| *key == Key::Char('l'));
            (self.choice, self.show) = (at, true);
        }
        let text = match (lang(), phone) {
            (Lang::Tr, true) => "Türkçe. English: Dil",
            (Lang::En, true) => "English. Türkçe: Language",
            (Lang::Tr, false) => "Türkçe. Press l for English.",
            (Lang::En, false) => "English. Türkçe için l tuşuna bas.",
        };
        self.say_for(text, true, 6.0);
    }
}

/// What sets one to work again that has stopped with something left on its list.
fn go_on(a: &Agent) -> String {
    let all = a.unfinished.join("; ");
    let is_told = a.unfinished.len() == a.left() && all.chars().count() <= 200;
    if is_told { tf!("Go on with what is left: %s", all) } else { tx("Go on with what is left on your to-do list").into() }
}

/// A part of a link: everything but plain letters and digits is written as a number.
fn escaped(part: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    part.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
