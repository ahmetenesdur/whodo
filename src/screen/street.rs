//! Every agent has a window. A light is on, with a cat in it, where one needs the user, and a question mark stands where one
//! may. The windows keep their places; only the light moves.

use super::{Hit, Screen, Section, wrapped};
use crate::canvas::{Canvas, Color, Parts, part, wide};
use crate::lang::tx;
use crate::model::{Agent, View};
use crate::text::shorten;
use crate::tf;

/// How many lines the windows take: where there is room, and in a low window, where only the head of the cat fits.
pub const TALLEST: i32 = CAT.len() as i32 / 2;
pub const LOW: i32 = HEAD.len() as i32 / 2;
/// The width of the one window on a phone.
pub const WIDTH: i32 = CAT[0].len() as i32;

/// Two pixels are one character: `#` is the cat, everything else the light behind it.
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
/// `#` is what stands in the dark window of a phone.
const MARK: [&str; 12] = [
    "              ",
    "              ",
    "     ####     ",
    "    ##  ##    ",
    "        ##    ",
    "       ##     ",
    "      ##      ",
    "              ",
    "      ##      ",
    "              ",
    "              ",
    "              ",
];

/// A closed laptop with the cat asleep on it, and the window of a terminal that is about to close.
pub(super) const ASLEEP: [&str; 12] = [
    "              ",
    "          ### ",
    "            # ",
    "           #  ",
    "   #  #   ### ",
    "   ####       ",
    "   ########   ",
    "  ########### ",
    " ############ ",
    "              ",
    "##############",
    "##############",
];
pub(super) const SHUT: [&str; 12] = [
    "              ",
    " ############ ",
    " ####### # ## ",
    " ######## ### ",
    " ####### # ## ",
    " ############ ",
    " #          # ",
    " # #        # ",
    " #  #       # ",
    " # #  ####  # ",
    " #          # ",
    " ############ ",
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
    /// Dark, but its agent may need the user.
    Maybe,
    Off,
    /// Dark, and nobody needs the user: only the eyes of the cat are seen.
    Eyes,
}

/// The window of a phone, line by line, from column x.
pub fn window(x: i32, light: Light) -> [Parts; TALLEST as usize] {
    let wall = "█".repeat(WIDTH as usize);
    std::array::from_fn(|row| match (light, row) {
        (Light::On, _) => vec![part(x, pixels(&CAT, row), Color::Cat)],
        (_, 0) => vec![part(x, "▀".repeat(WIDTH as usize), Color::Edge)],
        (Light::Maybe, _) => vec![part(x, pixels(&MARK, row), Color::Eyes)],
        (Light::Eyes, 2) => vec![part(x, wall.as_str(), Color::Window), part(x + 4, "▄", Color::Eyes), part(x + 8, "▄", Color::Eyes)],
        _ => vec![part(x, wall.as_str(), Color::Window)],
    })
}

/// A dark window with the cat awake behind a closed laptop.
pub(super) fn awake(x: i32) -> [Parts; TALLEST as usize] {
    let mut lines = window(x, Light::Eyes);
    lines[TALLEST as usize - 1] = vec![part(x, "█".repeat(WIDTH as usize), Color::Edge)];
    lines
}

/// Such a drawing before the light, from column x.
pub(super) fn drawing(x: i32, of: &[&str; 12]) -> [Parts; TALLEST as usize] {
    std::array::from_fn(|row| vec![part(x, pixels(of, row), Color::Cat)])
}

/// A line of such a drawing.
fn pixels(drawing: &[&str], row: usize) -> String {
    let both = drawing[2 * row].chars().zip(drawing[2 * row + 1].chars());
    both.map(|both| match both {
        ('#', '#') => '█',
        ('#', _) => '▀',
        (_, '#') => '▄',
        _ => ' ',
    })
    .collect()
}

/// A window of the street, and where it is: `top` and `h` in pixels, two of them for each line.
pub(super) struct Window<'a> {
    /// Whose it is; an empty street has windows too.
    pub id: &'a str,
    pub light: Light,
    pub x: i32,
    pub top: i32,
    pub w: i32,
    pub h: i32,
}

/// Where the windows are in columns 2 to `end` and `high` lines from the first one. `agents`: whoever needs the user first, as
/// (id, its own name for good, light). As different as the houses of a street, and the same every day. With many agents they
/// get smaller, and then the dark ones share two or three floors; whoever still finds no room has none.
pub(super) fn places<'a>(agents: &[(&'a str, &str, Light)], end: i32, high: i32) -> Vec<Window<'a>> {
    let (tall, room) = (high == TALLEST, end - 2);
    let lit = if tall { WIDTH } else { HEAD[0].len() as i32 };
    let count = |light| agents.iter().filter(|(.., other)| *other == light).count() as i32;
    let (on, marked) = (count(Light::On), count(Light::Maybe));
    let others = agents.len() as i32 - on;
    let stacked = |count: i32, floors: i32| (count + floors - 1) / floors;
    let size = |on: i32, houses: i32, gap: i32| (room + gap - on * (lit + gap)) / houses.max(1) - gap;
    // The others stay on their floor when the first light goes on.
    let fits = |floors, gap, least| size(on.max(1), stacked(others, floors), gap) >= least;
    let (floors, gap) = match tall {
        _ if fits(1, 2, 5) => (1, 2),
        true if fits(2, 1, 4) => (2, 1),
        true => (3, 1),
        false if fits(1, 1, 4) => (1, 1),
        false => (2, 1),
    };
    // A question mark is better seen in a house of its own, if all of them have room.
    let apart = marked + stacked(others - marked, floors);
    let is_apart = floors > 1 && size(on, apart, gap) >= 3;
    let size = size(on, if is_apart { apart } else { stacked(others, floors) }, gap).max(2);
    // Of the houses in a street with room, some are large.
    let more = if floors == 1 { ((size - 7) / 2).clamp(0, 4) } else { 0 };

    let (mut left, mut seen) = (room, 0);
    let mut windows: Vec<(u32, &str, Light)> = vec![];
    for (id, full, light) in agents {
        let alone = *light == Light::On || is_apart && *light == Light::Maybe;
        let needs = match light {
            Light::On => lit + gap,
            _ if alone || seen % floors == 0 => size + gap,
            _ => 0, // it is below another one
        };
        if needs > left + gap {
            break;
        }
        seen += i32::from(!alone);
        left -= needs;
        windows.push((full.bytes().fold(0x811c_9dc5_u32, |sum, b| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193)), id, *light));
    }
    windows.sort_by_key(|(place, ..)| *place);

    let mut x = 2;
    let mut house = (0, 0, floors); // where it is, how wide, and how many of its floors are taken
    let place = |(place, id, light): (u32, &'a str, Light)| {
        let kind = ((place ^ place >> 15).wrapping_mul(0x2c1b_3c6d) >> 8) as i32;
        if light == Light::On {
            x += lit + gap;
            return Window { id, light, x: x - lit - gap, top: 0, w: lit, h: 2 * high };
        }
        let w = size.min(if tall { 5 } else { 4 } + kind % 3 + more);
        if light == Light::Maybe && is_apart {
            x += w + gap;
            return Window { id, light, x: x - w - gap, top: 0, w, h: 2 * high };
        }
        if house.2 == floors {
            house = (x, w, 0);
            x += w + gap;
        }
        let (x, w, floor) = house;
        house.2 += 1;
        let (top, h) = match (floors, tall) {
            (1, true) => (2 * high, 2 * if w > 8 { 4 + kind / 3 % 2 } else { 3 + kind / 3 % 3 }),
            (1, false) => (2 * high, 4 + 2 * (kind / 3 % 2)),
            (2, true) => (6 * floor, 5 + floor), // half a line is between them
            (_, true) => (4 * floor, 4),
            (_, false) => (3 * floor, 3),
        };
        Window { id, light, x, top: if floors == 1 { top - h } else { top }, w, h }
    };
    windows.into_iter().map(place).collect()
}

impl Window<'_> {
    /// The lines that are all wall, below the edge; between them is what there is to see.
    fn wall(&self) -> std::ops::RangeInclusive<i32> {
        (self.top + 2) / 2..=(self.top + self.h) / 2 - 1
    }

    fn draw(&self, c: &mut Canvas, y: i32, cat: &[&str]) {
        let Window { light, x, top, w, h, .. } = *self;
        for row in top / 2..(top + h + 1) / 2 {
            let (sign, color) = match row {
                _ if light == Light::On => (pixels(cat, row as usize), Color::Cat),
                _ if 2 * row == top => ("▀".repeat(w as usize), Color::Edge),
                _ if 2 * row < top => ("▄".repeat(w as usize), Color::Edge), // the wall of the one above it is there too
                _ => (if 2 * row + 1 < top + h { "█" } else { "▀" }.repeat(w as usize), Color::Window),
            };
            c.put(y + row, x, &sign, color);
        }
        let wall = self.wall();
        match light {
            Light::Eyes => {
                let apart = if w > 8 { 4 } else { 2 } + (w + 1) % 2; // in the middle
                let sign = if wall.start() == wall.end() { "▀" } else { "▄" }; // never on its floor
                [0, apart].iter().for_each(|eye| c.put(y + wall.start(), x + (w - apart - 1) / 2 + eye, sign, Color::Eyes));
            }
            Light::Maybe => {
                let row = if wall.is_empty() { top / 2 } else { (wall.start() + wall.end()) / 2 };
                c.put_bold(y + row, x + (w - 1) / 2, "?", Color::Eyes);
            }
            Light::On | Light::Off => {}
        }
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

    /// The windows of all agents in columns 2 to `end` and `high` lines from y; returns the line after them. Without a view
    /// nobody has looked yet.
    pub(super) fn street(&mut self, c: &mut Canvas, view: Option<&View>, y: i32, end: i32, high: i32) -> i32 {
        let agents = view.map_or(vec![], |view| self.everybody(view));
        let mut lights: Vec<_> = agents.iter().map(|a| (a.id.as_str(), a.full.as_str(), self.light(a))).collect();
        lights.sort_by_key(|(.., light)| [Light::On, Light::Maybe].iter().position(|first| first == light).unwrap_or(2));
        if lights.is_empty() {
            lights = ["one", "two", "three", "four", "five", "six"].map(|name| ("", name, Light::Off)).into();
        }
        let mut windows = places(&lights, end, high);
        if view.is_some_and(|view| self.verdict(view, 0).about == About::Nobody) {
            let middle = windows.len() / 2;
            let fits = |i: &usize| ![1, 2, 4].contains(&windows[*i].w) && !windows[*i].wall().is_empty();
            if let Some(i) = (0..windows.len()).filter(fits).min_by_key(|i| i.abs_diff(middle)) {
                windows[i].light = Light::Eyes;
            }
        }
        for window in &windows {
            window.draw(c, y, if high == TALLEST { &CAT } else { &HEAD });
            if !window.id.is_empty() {
                let lines = (window.top + 1) / 2..(window.top + window.h + 1) / 2;
                self.zones.extend(lines.map(|row| (y + row, window.x, window.x + window.w, Hit::Row(window.id.into()))));
            }
        }
        y + high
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
        match agents.iter().find(|a| a.stuck || a.failing) {
            Some(odd) => is(named(odd, |name| tf!("All dark, but have a look at %s.", name)), Color::Wait, About::Stuck),
            None => is(tx("All dark. Nobody needs you.").into(), Color::Plain, About::Nobody),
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
            self.street(c, view.as_deref(), y, w - 2, high);
        }
        self.zones.clear(); // a tap would open what has no room here
    }
}
