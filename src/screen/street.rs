//! Every agent has a window, and at the bottom of the screen they stand side by side like the houses of a street. A light is
//! on, with a cat in it, where one needs the user. Where one may, the light is faint and the cat wonders. Where all are dark, only
//! its eyes are seen. Every agent keeps its place in the row.

use super::{Hit, Screen, Section, TALL, wrapped};
use crate::canvas::{Canvas, Color, Parts, part, wide};
use crate::lang::tx;
use crate::model::{Agent, View};
use crate::text::shorten;
use crate::tf;

/// How many lines the windows take: where there is room, and in a low window, where only the head of the cat fits.
pub const TALLEST: i32 = CAT.len() as i32 / 2;
pub const LOW: i32 = HEAD.len() as i32 / 2;
/// The width of a window with the cat in it, and of the one on a phone.
pub const WIDTH: i32 = CAT[0].len() as i32;

/// Two pixels are one character: `#` is the cat, `o` its eyes and `?` a question mark. Behind them is the light (` `), a faint
/// one (`.`) or a dark wall (`:`) with its upper edge (`-`).
pub(super) type Drawing<'a> = &'a [&'a str];

const CAT: [&str; 12] = [
    "              ",
    "   #    #     ",
    "   ##  ##     ",
    "   ######     ",
    "   # ## #     ",
    "   ######     ",
    "    ####      ",
    "   ######   # ",
    "  ########   #",
    "  ########   #",
    "  ########  # ",
    "  ##########  ",
];
const HEAD: [&str; 6] = ["            ", "   #   #    ", "   #####  # ", "   # # #   #", "   #####  # ", "  ########  "];
const WONDERS: [&str; 12] = [
    "..............",
    "..#....#......",
    "..##..##..??..",
    "..######.?..?.",
    "..#o##o#....?.",
    "..######...?..",
    "...####...?...",
    "..######......",
    ".########.?...",
    ".########.....",
    ".########..#..",
    ".###########..",
];
const HEAD_WONDERS: [&str; 6] = ["............", "..#...#.??..", "..#####...?.", "..#o#o#..?..", "..#####.....", ".#######.?.."];
/// The same light in the window of another agent, where the cat is not.
const MARK: [&str; 5] = ["??.", "..?", ".?.", "...", ".?."];
const DARK: [&str; 12] = [
    "--------------",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
];
const EYES: [&str; 12] = [
    "--------------",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::o:::o:::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
];

/// A closed laptop with the cat asleep on it, or awake behind it.
pub(super) const ASLEEP: [&str; 12] = [
    "..............",
    "........????..",
    "..........?...",
    ".........?....",
    "..#..#..????..",
    "..####........",
    "..########....",
    ".##########...",
    ".############.",
    "..............",
    "##############",
    "##############",
];
pub(super) const AWAKE: [&str; 12] = [
    "--------------",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::o:::o:::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "::::::::::::::",
    "--------------",
    "--------------",
];
/// The prompt of a terminal, a window with its blind down, and the cat running after its tail.
pub(super) const PROMPT: [&str; 12] = [
    "..............",
    "..............",
    ".??...........",
    "..??..........",
    "...??.........",
    "....??........",
    "...??.........",
    "..??..........",
    ".??...???????.",
    "......???????.",
    "..............",
    "..............",
];
pub(super) const BLIND: [&str; 12] = [
    "--------------",
    "::::::::::::::",
    "--------------",
    "::::::::::::::",
    "::::::::::::::",
    "::::o:::o:::::",
    "::::::::::::::",
    "--------------",
    "::::::::::::::",
    "--------------",
    "::::::::::::::",
    "--------------",
];
pub(super) const ROUND: [&str; 12] = [
    "..............",
    "....#######...",
    "..##########..",
    ".####....####.",
    ".###......###.",
    ".##....#..#.#.",
    ".##....######.",
    ".###...#o##o#.",
    "..###..######.",
    "...###..####..",
    "....###.......",
    "..............",
];

/// The answer to who needs the user.
pub(super) struct Verdict {
    pub text: String,
    pub color: Color,
    pub about: About,
}

/// Whom it is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum About {
    Needs,
    Maybe,
    Stuck,
    /// All is well.
    Nobody,
    /// Not everything is known.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    On,
    /// Its agent may need the user.
    Maybe,
    Off,
    /// Dark, but the eyes of the cat are seen: where one deserves a look, or anywhere if all is well.
    Eyes,
}

/// How far the cat has its eyes open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Lids {
    Open,
    Half,
    Closed,
}

/// Until when after a touch they are how, in seconds: slowly closed and open again, as cats do it with those they trust.
pub(super) const BLINK: [(f64, Lids); 3] = [(0.12, Lids::Half), (0.6, Lids::Closed), (0.75, Lids::Half)];

impl Lids {
    /// One eye, in the `upper` half of its character or in the lower one.
    fn eye(self, upper: bool) -> &'static str {
        match (self, upper) {
            (Lids::Open, true) => "▀",
            (Lids::Open, false) => "▄",
            (Lids::Half, false) => "▂",
            (Lids::Closed, false) => "▁",
            (_, true) => "▔",
        }
    }
}

/// The dark window with the eyes of the cat, line by line, from column x.
pub(super) fn watching(x: i32, lids: Lids) -> Vec<Parts> {
    let mut lines = painted(x, &EYES);
    for eye in lines.iter_mut().flatten().filter(|part| part.color == Color::Eyes) {
        eye.text = lids.eye(false).into();
    }
    lines
}

/// What is seen in the one window of a phone.
pub(super) fn window(light: Light) -> Drawing<'static> {
    match light {
        Light::On => &CAT,
        Light::Maybe => &WONDERS,
        Light::Off => &DARK,
        Light::Eyes => &EYES,
    }
}

/// A drawing twice as large, line by line, from column x.
pub(super) fn painted_large(x: i32, drawing: Drawing) -> Vec<Parts> {
    let twice = |row: &&str| row.chars().flat_map(|pixel| [pixel; 2]).collect::<String>();
    let rows: Vec<String> = drawing.iter().map(twice).collect();
    let rows: Vec<&str> = rows.iter().flat_map(|row| [row.as_str(); 2]).collect();
    painted(x, &rows)
}

/// A drawing, line by line, from column x.
pub(super) fn painted(x: i32, drawing: Drawing) -> Vec<Parts> {
    let cell = |(upper, lower): (char, char)| {
        let has = |pixel| upper == pixel || lower == pixel;
        let (front, color) = match () {
            () if has('?') => ('?', Color::Glow),
            () if has('o') => ('o', if has(':') { Color::Eyes } else { Color::Glint }),
            () if has('-') => ('-', Color::Edge),
            () if has(':') => (':', Color::Window),
            () if has('.') => ('#', Color::Dusk),
            () => ('#', Color::Cat),
        };
        let sign = match (upper == front, lower == front) {
            (true, true) => '█',
            (true, false) => '▀',
            (false, true) => '▄',
            (false, false) => ' ',
        };
        (sign, color)
    };
    let line = |rows: &[&str; 2]| {
        let mut parts: Parts = vec![];
        for (at, (sign, color)) in rows[0].chars().zip(rows[1].chars()).map(cell).enumerate() {
            match parts.last_mut().filter(|last| last.color == color) {
                Some(last) => last.text.push(sign),
                None => parts.push(part(x + at as i32, sign, color)),
            }
        }
        parts
    };
    drawing.as_chunks().0.iter().map(line).collect()
}

/// A window of the street, and where it is.
pub(super) struct Window<'a> {
    /// Whose it is; an empty street has windows too.
    pub id: &'a str,
    pub light: Light,
    /// The cat is in it.
    pub cat: bool,
    pub x: i32,
    pub w: i32,
    /// How many lines it has, from the ground.
    pub h: i32,
}

/// Where the windows are in columns 2 to `end`, `high` lines at most. `agents`: whoever needs the user first, as (id, its own
/// name for good, light). `calm`: all is well, that is sure. They are as different as the houses of a street, and the
/// same every day. With many agents they get narrower, down to two columns; whoever still finds no room has none.
pub(super) fn places<'a>(agents: &[(&'a str, &str, Light)], end: i32, high: i32, calm: bool) -> Vec<Window<'a>> {
    const SHY: i32 = 3; // columns that two eyes need
    let (tall, room) = (high == TALLEST, end - 2);
    let large = if tall { WIDTH } else { HEAD[0].len() as i32 };
    // The cat has its room also while it is in no window, so that the houses stay as they are when a light goes on.
    let lit = agents.iter().filter(|(.., light)| *light == Light::On).count().max(1) as i32;
    let others = (agents.len() as i32 - lit).max(1);
    let size = |gap: i32| (room + gap - lit * (large + gap)) / others - gap;
    let gap = if size(2) >= 5 { 2 } else { 1 };
    let size = size(gap).max(2);
    let more = ((size - 7) / 2).clamp(0, 4); // in a street with room some are large
    // Where each of them stands, and what it is like.
    let place_of = |full: &str| full.bytes().fold(0x811c_9dc5_u32, |sum, b| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193));
    let kind_of = |place: u32| ((place ^ place >> 15).wrapping_mul(0x2c1b_3c6d) >> 8) as i32;
    let natural_of = |place: u32| if tall { 5 } else { 4 } + kind_of(place) % 3 + more;
    // Columns that are left over make some of the narrow ones wider, so that the street ends where the list does.
    let spare = (room + gap - lit * (large + gap) - others * (size + gap)).max(0) as usize;
    let mut wider: Vec<(u32, &str)> = agents.iter().map(|(id, full, _)| (place_of(full), *id)).collect();
    wider.retain(|(place, _)| natural_of(*place) > size);
    wider.sort_unstable();
    wider.truncate(spare);

    let mut left = room;
    let mut windows: Vec<(u32, Window)> = vec![];
    for (i, (id, full, light)) in agents.iter().enumerate() {
        let place = place_of(full);
        let kind = kind_of(place);
        // Where no light is on, it is with the first who may need the user.
        let cat = *light == Light::On || *light == Light::Maybe && i == 0;
        let w = match () {
            () if cat => large,
            () if wider.contains(&(place, *id)) => size + 1,
            () => size.min(natural_of(place)),
        };
        if w > left {
            break;
        }
        left -= w + gap;
        let h = match () {
            () if cat || !tall && *light == Light::Maybe => high,
            () if !tall => 2 + kind / 3 % 2,
            () if w > 8 => 4 + kind / 3 % 2,
            () => 3 + kind / 3 % 3,
        };
        windows.push((place, Window { id, light: *light, cat, x: 0, w, h }));
    }
    windows.sort_by_key(|(place, window)| (*place, window.id));
    if calm {
        // It looks out of a high house near the middle.
        let middle = windows.len() / 2;
        let far = |i: usize| i.abs_diff(middle) as i32 - 2 * windows[i].1.h;
        if let Some(i) = (0..windows.len()).min_by_key(|i| far(*i)) {
            windows[i].1.light = Light::Eyes;
        }
    }
    if let Some((_, window)) = windows.iter_mut().find(|(_, window)| window.light == Light::Eyes) {
        window.w = window.w.max(SHY.min(room));
        while windows.iter().map(|(_, window)| window.w + gap).sum::<i32>() > room + gap {
            let Some(last) = windows.iter().rposition(|(_, window)| window.light != Light::Eyes) else { break };
            windows.remove(last);
        }
    }
    let mut x = 2;
    let stand = |(_, mut window): (u32, Window<'a>)| {
        window.x = x;
        x += window.w + gap;
        window
    };
    windows.into_iter().map(stand).collect()
}

impl Window<'_> {
    /// `ground`: the line below it.
    fn draw(&self, c: &mut Canvas, ground: i32, high: i32, lids: Lids) {
        let Window { light, x, w, h, .. } = *self;
        if self.cat {
            let drawing: Drawing = match (light, high == TALLEST) {
                (Light::On, true) => &CAT,
                (Light::On, false) => &HEAD,
                (_, true) => &WONDERS,
                (_, false) => &HEAD_WONDERS,
            };
            for (y, parts) in (ground - high..).zip(painted(x, drawing)) {
                c.parts(y, &parts);
            }
            return;
        }
        let top = ground - h;
        let marks = light == Light::Maybe;
        if let Some(rows) = marked(w, 2 * h).filter(|_| marks) {
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            for (y, parts) in (top..).zip(painted(x, &rows)) {
                c.parts(y, &parts);
            }
            return;
        }
        c.put(top, x, &"▀".repeat(w as usize), Color::Edge);
        for y in top + 1..ground {
            c.put(y, x, &"█".repeat(w as usize), Color::Window);
        }
        match light {
            Light::Eyes => {
                let apart = if w > 8 { 4 } else { 2 } + (w + 1) % 2; // in the middle
                let sign = lids.eye(h == 2); // never on its floor
                [0, apart].iter().for_each(|eye| c.put(top + 1, x + (w - apart - 1) / 2 + eye, sign, Color::Eyes));
            }
            Light::Maybe => c.put_bold(top + h / 2, x + (w - 1) / 2, "?", Color::Eyes), // too small for a drawn one
            Light::On | Light::Off => {}
        }
    }
}

/// A window of `w` by `high` pixels with a question mark, if it has room for one.
fn marked(w: i32, high: i32) -> Option<Vec<String>> {
    let (wide, tall) = (MARK[0].len() as i32, MARK.len() as i32);
    let left = (w - wide) / 2;
    let above = ((high - tall) / 2).max(1);
    let light = |n: i32| ".".repeat(n as usize);
    let row = |y: i32| match MARK.get((y - above) as usize) {
        Some(mark) => light(left) + mark + &light(w - left - wide),
        None => light(w),
    };
    (left >= 1 && above + tall <= high).then(|| (0..high).map(row).collect())
}

/// Whoever deserves a look though nobody needs the user.
pub(super) fn odd<'a>(agents: &[&'a Agent]) -> Option<&'a Agent> {
    agents.iter().find(|a| a.stuck || a.failing).copied()
}

/// How many lines the windows have at the bottom of a window of `h` lines. A very low one has none for them.
pub(super) fn high(h: i32) -> i32 {
    match h {
        TALL.. => TALLEST,
        14.. => LOW,
        _ => 0,
    }
}

impl Screen {
    /// What is seen in the window of an agent.
    pub(super) fn light(&self, a: &Agent) -> Light {
        match self.section(a) {
            _ if self.stale() => Light::Off, // nobody knows how it is now
            Section::Needs => Light::On,
            Section::Maybe => Light::Maybe,
            _ => Light::Off,
        }
    }

    /// The windows of all agents in columns 2 to `end`, `high` lines at most, on the line `ground`. Without a view nobody has
    /// looked yet.
    pub(super) fn street(&mut self, c: &mut Canvas, view: Option<&View>, ground: i32, end: i32, high: i32) {
        let agents = view.map_or(vec![], |view| self.everybody(view));
        let about = view.map(|view| self.verdict(view, 0).about);
        let odd = odd(&agents).filter(|_| about == Some(About::Stuck)).map(|a| &a.id);
        let light = |a: &Agent| if odd == Some(&a.id) { Light::Eyes } else { self.light(a) };
        let mut lights: Vec<_> = agents.iter().map(|a| (a.id.as_str(), a.full.as_str(), light(a))).collect();
        lights.sort_by_key(|(.., light)| [Light::On, Light::Maybe, Light::Eyes].iter().position(|first| first == light).unwrap_or(3));
        if lights.is_empty() {
            lights = ["one", "two", "three", "four", "five", "six"].map(|name| ("", name, Light::Off)).into();
        }
        let calm = about == Some(About::Nobody);
        let lids = if calm { self.lids() } else { Lids::Open };
        for window in places(&lights, end, high, calm) {
            window.draw(c, ground, high, lids);
            let hit = match window.light {
                Light::Eyes if calm => Hit::Cat, // it only looks out there, that agent is like any other
                _ if window.id.is_empty() => continue,
                _ => Hit::Row(window.id.into()),
            };
            let lines = ground - window.h..ground;
            self.zones.extend(lines.map(|y| (y, window.x, window.x + window.w, hit.clone())));
        }
    }

    /// All is well. The cat says so where its name has room in so many columns.
    pub(super) fn all_dark(&self, room: i32) -> String {
        let text = tf!("All dark. %s sees nobody who needs you.", self.cat());
        if self.cat().is_empty() || wide(&text) > room { tx("All dark. Nobody needs you.").into() } else { text }
    }

    /// What the windows mean, in `room` columns.
    pub(super) fn verdict(&self, view: &View, room: i32) -> Verdict {
        let agents = self.everybody(view);
        let of = |light| agents.iter().filter(move |a| self.light(a) == light);
        let named = |a: &Agent, text: fn(&str) -> String| text(&shorten(&a.name, (room - wide(&text(""))).max(8) as usize));
        let is = |text, color, about| Verdict { text, color, about };
        let unknown = || is(tx("Not everything is known right now.").into(), Color::Wait, About::Nothing);
        if self.stale() {
            return unknown();
        }
        let (needs, maybe) = (of(Light::On).count(), of(Light::Maybe).count());
        if let Some(first) = of(Light::On).next() {
            let text = if needs == 1 { named(first, |name| tf!("%s needs you.", name)) } else { tf!("%d agents need you.", needs) };
            return is(text, Color::Lamp, About::Needs);
        }
        if let Some(first) = of(Light::Maybe).next() {
            let text = match maybe {
                1 if self.asks(first) => named(first, |name| tf!("%s has a question for you.", name)),
                1 => named(first, |name| tf!("%s may need you.", name)),
                _ => tf!("%d agents may need you.", maybe),
            };
            return is(text, Color::Wait, About::Maybe);
        }
        if !Self::is_sure(view, &agents) {
            return unknown();
        }
        match odd(&agents) {
            Some(odd) => is(named(odd, |name| tf!("All dark, but have a look at %s.", name)), Color::Wait, About::Stuck),
            None => is(self.all_dark(room), Color::Plain, About::Nobody),
        }
    }

    /// All there is in a window that is too small for anything else: the words, the windows if both have room, and where even
    /// more is left, how many do what.
    pub(super) fn only_street(&mut self, c: &mut Canvas) {
        let (h, w) = (c.grid.h, c.grid.w);
        let view = self.view.clone();
        let says = |room| match view.as_deref().map(|view| self.verdict(view, room)) {
            Some(says) => (says.text, says.color),
            None => self.first_words(false),
        };
        // A shorter name rather than no window, but nothing that is said about it is left out.
        let shorter = || std::iter::once(i32::MAX).chain((1..=h).rev().map(|lines| lines * (w - 4))).map(says);
        let within = |most: i32| shorter().find(|(text, _)| wrapped(2, text, usize::MAX, w).len() as i32 <= most);
        let (text, color) = within(h - LOW).or_else(|| within(h)).unwrap_or_else(|| says(w - 4));
        let lines = wrapped(2, &text, h as usize, w);
        for (y, line) in lines.iter().enumerate() {
            c.put_bold(y as i32, 2, line, color);
        }
        let mut y = lines.len() as i32;
        if let Some(high) = [TALLEST, LOW].into_iter().find(|high| h - y >= *high) {
            let spare = h - y - high;
            if let Some(view) = view.as_deref().filter(|_| spare > 0 && !self.stale()) {
                self.counts(c, view, self.verdict(view, w).about, y, 2, w - 2);
                y += spare.min(2);
            }
            self.street(c, view.as_deref(), y + high, w - 2, high);
        }
        self.zones.clear(); // a tap would open what has no room here
    }
}
