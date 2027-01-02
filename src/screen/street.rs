//! Every agent has a window, and at the bottom of the screen they stand side by side like the houses of a street. A light is
//! on, with a cat in it, where one needs the user. Where one may, the light is faint and the cat wonders. Where all are dark, only
//! its eyes are seen. A ball of yarn lies where an agent has stopped and its own list is not done. Every agent keeps its place in
//! the row. With several computers the houses of each stand together above its name, and where whodo cannot see one, its blinds are
//! down.

use super::{Failure, Hit, Key, Screen, Section, TALL, wrapped};
use crate::canvas::{Canvas, Color, Parts, part, wide};
use crate::lang::tx;
use crate::model::{Agent, Group, View};
use crate::text::shorten;
use crate::{clock, tf};

/// How many lines the windows take: where there is room, and in a low window, where only the head of the cat fits.
pub const TALLEST: i32 = CAT.len() as i32 / 2;
pub const LOW: i32 = HEAD.len() as i32 / 2;
/// The width of a window with the cat in it, and of the one on a phone.
pub const WIDTH: i32 = CAT[0].len() as i32;

/// Two pixels are one character: `#` is the cat, `o` its eyes, `?` a question mark and `y` yarn, with a strand on it (`s`). Behind
/// them is the light (` `), a faint one (`.`) or a dark wall (`:`) with its upper edge (`-`).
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

/// The ball of yarn with its loose end, and the cat behind it. With the thread below its eyes it would be a snail.
const YARN: [&str; 12] = [
    "--------------",
    "::::::::::::::",
    "::::::::::::::",
    ":o::o:::::::::",
    "::::::yyyy::::",
    ":::::yyssyy:::",
    "::::yyssyysy::",
    "::::yssyyssy::",
    "::::ysyyssyy::",
    ":::::yyssyy:::",
    "::::::yyyy::yy",
    "::::::::yyyyy:",
];
/// A thread would make a paw of so small a ball.
const LOW_YARN: [&str; 6] = ["------------", "::::::::::::", ":::::::yyy::", ":o:o::yyssy:", "::::::yssyy:", ":::::::yyy::"];
/// The ball alone. It has the same size wherever there is room: a larger one would look as if more was left.
const BALLS: [&[&str]; 2] = [&["::yyy::", ":yyssy:", ":yssyy:", "::yyy::"], &[":yy:", "yysy", "ysyy", ":yy:"]];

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
    /// One that is gone.
    Ended,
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
    /// Dark, with a ball of yarn: its agent has stopped with something left on its own list.
    Yarn,
    /// Nobody knows what is behind it now: its computer cannot be seen.
    Blind,
}

/// How far the cat has its eyes open: half while it cannot see everyone.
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

/// The dark window with the eyes of the cat, line by line, from column x. `yarn`: it watches that.
pub(super) fn watching(x: i32, lids: Lids, yarn: bool) -> Vec<Parts> {
    with_eyes(x, if yarn { &YARN } else { &EYES }, Some(lids))
}

/// A dark window in which the eyes of the cat stand in the lower half of their line, or are not there.
fn with_eyes(x: i32, drawing: Drawing, lids: Option<Lids>) -> Vec<Parts> {
    let mut lines = painted(x, drawing);
    for eye in lines.iter_mut().flatten().filter(|part| part.color == Color::Eyes) {
        match lids {
            Some(lids) => eye.text = lids.eye(false).into(),
            None => (eye.text, eye.color) = ("█".into(), Color::Window),
        }
    }
    lines
}

/// What is seen in the one window of a phone.
pub(super) fn window(light: Light) -> Drawing<'static> {
    match light {
        Light::On => &CAT,
        Light::Maybe => &WONDERS,
        Light::Off | Light::Yarn | Light::Blind => &DARK,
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
    let faint = drawing.iter().any(|row| row.contains('.'));
    let cell = |(upper, lower): (char, char)| {
        let has = |pixel| upper == pixel || lower == pixel;
        let (front, color) = match () {
            () if has('?') => ('?', Color::Glow),
            () if has('o') => ('o', if has(':') { Color::Eyes } else { Color::Glint }),
            () if has('s') => ('s', Color::Strand),
            () if has('y') => ('y', Color::Yarn),
            () if has('-') => ('-', Color::Edge),
            () if has(':') => (':', Color::Window),
            () if has('.') => ('#', Color::Dusk),
            // Without colors this is what sets the cat off from the light.
            () if faint => ('#', Color::Dusk),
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
    /// It is a large one, for the cat or the first ball of yarn.
    pub large: bool,
    pub yarn: bool,
    pub x: i32,
    pub w: i32,
    /// How many lines it has, from the ground.
    pub h: i32,
}

/// Who lives in the street: its id, its own name for good, its light, and the place of its computer among all of them.
pub(super) type Dweller<'a> = (&'a str, &'a str, Light, usize);

/// Where the windows are in columns 2 to `end`, `high` lines at most, and for each computer the first column of its houses and how
/// many it has. `agents`: whoever needs the user first. `signs`: the columns that each computer needs for what stands below its
/// houses. `between`: how many there are between two computers. `looks_out`: no light is on, and nobody deserves a look, so the eyes of the cat are seen in any of them. They are as
/// different as the houses of a street, and the same every day. With many agents they get narrower, down to two columns; whoever
/// still finds no room has none.
pub(super) fn places<'a>(
    agents: &[Dweller<'a>],
    signs: &[i32],
    between: i32,
    end: i32,
    high: i32,
    looks_out: bool,
) -> (Vec<Window<'a>>, Vec<(i32, i32)>) {
    const FACE: i32 = 8; // columns for two eyes, as far apart as in the large drawings, with some dark around them
    let (tall, room) = (high == TALLEST, end - 2 - between * (signs.len() as i32 - 1));
    let large = if tall { WIDTH } else { HEAD[0].len() as i32 };
    // How many columns all of it takes, by those that the houses of each computer have with a gap behind every one.
    let across = |houses: &[i32], gap: i32| houses.iter().zip(signs).map(|(w, sign)| (w - gap).max(*sign)).sum::<i32>();
    // The cat has its room also while it is in no window, so that the houses stay as they are when a light goes on.
    let lit = agents.iter().filter(|(_, _, light, _)| *light == Light::On).count().max(1) as i32;
    let of = |quarter: usize| agents.iter().filter(|agent| agent.3 == quarter).count() as i32;
    let crowds: Vec<i32> = (0..signs.len()).map(of).collect();
    let taken =
        |size: i32, gap: i32| across(&crowds.iter().map(|count| count * (size + gap)).collect::<Vec<_>>(), gap) + lit * (large - size);
    let sizes = (5..=15).rev().map(|size| (size, 2)).chain((2..=5).rev().map(|size| (size, 1)));
    let (size, gap) = sizes.into_iter().find(|(size, gap)| taken(*size, *gap) <= room).unwrap_or((2, 1));
    let more = ((size - 7) / 2).clamp(0, 4); // in a street with room some are large
    // Where each of them stands, and what it is like.
    let place_of = |full: &str| full.bytes().fold(0x811c_9dc5_u32, |sum, b| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193));
    let kind_of = |place: u32| ((place ^ place >> 15).wrapping_mul(0x2c1b_3c6d) >> 8) as i32;
    let natural_of = |place: u32| if tall { 5 } else { 4 } + kind_of(place) % 3 + more;
    // Columns that are left over make some of the narrow ones wider, so that the street ends where the list does.
    let spare = (room - taken(size, gap)).max(0) as usize;
    let mut wider: Vec<(u32, &str)> = agents.iter().map(|(id, full, ..)| (place_of(full), *id)).collect();
    wider.retain(|(place, _)| natural_of(*place) > size);
    wider.sort_unstable();
    wider.truncate(spare);

    let mut houses = vec![0; signs.len()];
    let mut full_up = vec![false; signs.len()];
    let mut windows: Vec<((usize, u32), Window)> = vec![];
    for (i, (id, full, light, quarter)) in agents.iter().enumerate() {
        let place = place_of(full);
        let kind = kind_of(place);
        // Where no light is on, the cat is with the first who may need the user, or beside the first ball of yarn.
        let is_large = *light == Light::On || i == 0 && matches!(light, Light::Maybe | Light::Yarn);
        let w = match () {
            () if is_large => large,
            () if wider.contains(&(place, *id)) => size + 1,
            () => size.min(natural_of(place)),
        };
        if full_up[*quarter] {
            continue;
        }
        houses[*quarter] += w + gap;
        if across(&houses, gap) > room {
            houses[*quarter] -= w + gap;
            // Nobody gets a window in the place of one who needs the user.
            if *light == Light::Off {
                full_up[*quarter] = true
            } else {
                full_up.fill(true)
            }
            continue;
        }
        let h = match () {
            () if is_large || !tall && matches!(light, Light::Maybe | Light::Yarn) => high,
            () if !tall => 2 + kind / 3 % 2,
            () if w > 8 => 4 + kind / 3 % 2,
            () => 3 + kind / 3 % 3,
        };
        windows.push(((*quarter, place), Window { id, light: *light, large: is_large, yarn: *light == Light::Yarn, x: 0, w, h }));
    }
    windows.sort_by_key(|(place, window)| (*place, window.id));
    if looks_out {
        // It looks out of a high house near the middle, unless there is yarn.
        let middle = windows.len() / 2;
        let far = |i: usize| {
            let window = &windows[i].1;
            (window.light == Light::Blind, !window.large, window.yarn, i.abs_diff(middle) as i32 - 2 * window.h)
        };
        if let Some(i) = (0..windows.len()).min_by_key(|i| far(*i)) {
            windows[i].1.light = Light::Eyes;
        }
    }
    if let Some(((quarter, _), window)) = windows.iter_mut().find(|(_, window)| window.light == Light::Eyes) {
        let w = window.w.max(FACE.min(room));
        houses[*quarter] += w - window.w;
        window.w = w;
        while across(&houses, gap) > room {
            let Some(last) = windows.iter().rposition(|(_, window)| window.light != Light::Eyes) else { break };
            let ((quarter, _), window) = windows.remove(last);
            houses[quarter] -= window.w + gap;
        }
    }
    let mut x = 2;
    let quarters = houses.iter().zip(signs).map(|(w, sign)| {
        let quarter = (x, (w - gap).max(*sign));
        x += quarter.1 + between;
        quarter
    });
    let quarters: Vec<(i32, i32)> = quarters.collect();
    let mut next: Vec<i32> = quarters.iter().map(|(x, _)| *x).collect();
    let stand = |((quarter, _), mut window): ((usize, u32), Window<'a>)| {
        window.x = next[quarter];
        next[quarter] += window.w + gap;
        window
    };
    (windows.into_iter().map(stand).collect(), quarters)
}

/// The street, ready to be drawn.
pub(super) struct Street<'a> {
    windows: Vec<Window<'a>>,
    /// For each computer the first column of its houses and how many it has.
    pub quarters: Vec<(i32, i32)>,
    /// Whether everybody has a window.
    is_whole: bool,
    high: i32,
    looks_out: bool,
    lids: Lids,
}

impl Street<'_> {
    /// Whether everybody has a window of so many columns.
    pub(super) fn is_roomy(&self, least: i32) -> bool {
        self.is_whole && self.windows.iter().all(|window| window.w >= least)
    }
}

impl Window<'_> {
    /// `ground`: the line below it.
    fn draw(&self, c: &mut Canvas, ground: i32, high: i32, lids: Lids) {
        let Window { light, x, w, h, .. } = *self;
        if self.large {
            let drawing: Drawing = match (light, high == TALLEST) {
                (Light::On, true) => &CAT,
                (Light::On, false) => &HEAD,
                (Light::Maybe, true) => &WONDERS,
                (Light::Maybe, false) => &HEAD_WONDERS,
                (_, true) => &YARN,
                (_, false) => &LOW_YARN,
            };
            for (y, parts) in (ground - high..).zip(with_eyes(x, drawing, (light == Light::Eyes).then_some(lids))) {
                c.parts(y, &parts);
            }
            return;
        }
        let top = ground - h;
        if light == Light::Blind {
            return (top..ground).for_each(|y| c.put(y, x, &"▀".repeat(w as usize), Color::Edge));
        }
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
        match self.yarn.then(|| with_ball(w as usize, 2 * h as usize)) {
            Some(Some(rows)) => {
                let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                (top..).zip(painted(x, &rows)).for_each(|(y, parts)| c.parts(y, &parts));
            }
            Some(None) => c.put(ground - 1, x + (w - 1) / 2, Section::Unfinished.mark(), Color::Yarn), // that of the list
            None => {}
        }
        match light {
            Light::Eyes => {
                let apart = if w > 8 { 4 } else { 2 } + (w + 1) % 2; // in the middle
                let sign = lids.eye(h == 2); // never on its floor
                [0, apart].iter().for_each(|eye| c.put(top + 1, x + (w - apart - 1) / 2 + eye, sign, Color::Eyes));
            }
            Light::Maybe => c.put_bold(top + h / 2, x + (w - 1) / 2, "?", Color::Eyes), // too small for a drawn one
            Light::On | Light::Off | Light::Yarn | Light::Blind => {}
        }
    }
}

/// A dark window of `w` by `high` pixels with a ball of yarn on its floor, if it has room for one.
fn with_ball(w: usize, high: usize) -> Option<Vec<String>> {
    let ball = BALLS.iter().find(|ball| ball[0].len() <= w && ball.len() + 2 <= high)?;
    let beside = w - ball[0].len();
    let right = usize::from(beside > 1);
    let row = |y: usize| match (y + ball.len()).checked_sub(high) {
        _ if y == 0 => "-".repeat(w),
        None => ":".repeat(w),
        Some(at) => ":".repeat(beside - right) + ball[at] + &":".repeat(right),
    };
    Some((0..high).map(row).collect())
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
            Section::Unfinished => Light::Yarn,
            _ => Light::Off,
        }
    }

    /// Whoever deserves a look though nobody needs the user now: one that may be stuck, or whose question the user has read and
    /// not answered.
    pub(super) fn odd<'a>(&self, agents: &[&'a Agent]) -> Option<&'a Agent> {
        let stuck = agents.iter().find(|a| a.stuck || a.failing);
        stuck.or_else(|| agents.iter().find(|a| self.is_open(a))).copied()
    }

    /// The street for columns 2 to `end`, `high` lines at most. `signs`: the columns that each computer needs below its houses; none
    /// if all of them stand in one row. `between`: the columns between two computers. Without a view nobody has looked yet.
    pub(super) fn street<'a>(&self, view: Option<&'a View>, signs: &[i32], between: i32, end: i32, high: i32) -> Street<'a> {
        let agents = view.map_or(vec![], |view| self.everybody(view));
        let about = view.map(|view| self.verdict(view, 0).about);
        let odd = self.odd(&agents).filter(|_| about == Some(About::Stuck)).map(|a| &a.id);
        let light = |a: &Agent| match self.light(a) {
            _ if odd == Some(&a.id) => Light::Eyes,
            Light::Off if a.lost => Light::Blind,
            light => light,
        };
        let mut lit: Vec<_> = agents.iter().map(|a| (*a, light(a))).collect();
        let first = [Light::On, Light::Maybe, Light::Eyes, Light::Yarn];
        // Of several balls of yarn the cat is with the latest, in whatever order the list is.
        lit.sort_by_key(|(a, light)| {
            (first.iter().position(|first| first == light).unwrap_or(first.len()), if *light == Light::Yarn { a.quiet } else { 0 })
        });
        let machines = view.filter(|_| !signs.is_empty()).map_or(&[][..], |view| &view.machines);
        let quarter = |a: &Agent| machines.iter().position(|m| Some(&m.name) == a.machine.as_ref()).unwrap_or(0);
        let mut lights: Vec<Dweller> = lit.iter().map(|(a, light)| (a.id.as_str(), a.full.as_str(), *light, quarter(a))).collect();
        for (i, m) in machines.iter().enumerate() {
            // Where nobody can look now, those who were there last still live there. Some of them are in the list.
            let is_known = |a: &Agent| agents.iter().any(|known| known.full == a.full && known.machine.as_ref() == Some(&m.name));
            let there = m.then.iter().flat_map(|then| &then.agents).filter(|a| a.group != Group::Idle || self.kept.idle);
            lights.extend(there.filter(|a| !is_known(a)).map(|a| ("", a.full.as_str(), Light::Blind, i)));
            if m.is_unseen() && !lights.iter().any(|dweller| dweller.3 == i) {
                lights.push(("", &m.name, Light::Blind, i)); // nobody knows whether anyone lives there
            }
        }
        if lights.is_empty() {
            let empty = || ["one", "two", "three", "four", "five", "six"].map(|name| ("", name, Light::Off, 0)).into();
            let each = || machines.iter().enumerate().map(|(i, m)| ("", m.name.as_str(), Light::Off, i)).collect();
            lights = if machines.is_empty() { empty() } else { each() };
        }
        // The cat is always there: in the light, with whoever deserves a look, or it just looks out.
        let looks_out = !matches!(about, Some(About::Needs | About::Maybe | About::Stuck));
        let (windows, quarters) = places(&lights, if signs.is_empty() { &[0] } else { signs }, between, end, high, looks_out);
        Street { is_whole: windows.len() == lights.len(), windows, quarters, high, looks_out, lids: self.lids(about) }
    }

    /// Draw it on the line `ground`; the window of the selected agent has a roof in the color of its row.
    pub(super) fn build(&mut self, c: &mut Canvas, street: &Street, ground: i32) {
        for window in &street.windows {
            window.draw(c, ground, street.high, street.lids);
            if self.selected.as_deref() == Some(window.id) && !super::too_small(c.grid.h, c.grid.w) {
                let (top, roof) = (ground - window.h, |half: &str| half.repeat(window.w as usize));
                if c.grid.row(top)[window.x as usize].style.color == Color::Edge {
                    c.put(top, window.x, &roof("▀"), Color::Roof);
                } else if c.grid.h >= 20 || window.h < street.high {
                    // A light has none, and the cat needs all of it. In a low screen the notes stand right above the highest ones.
                    c.put(top - 1, window.x, &roof("▄"), Color::Head);
                }
            }
            let hit = match window.light {
                Light::Eyes if street.looks_out && !window.yarn => Hit::Cat, // that agent is like any other
                Light::Blind if window.id.is_empty() => Hit::Key(Key::Char('o')), // where more is told of its computer
                _ if window.id.is_empty() => continue,
                _ => Hit::Row(window.id.into()),
            };
            let lines = ground - window.h..ground;
            self.zones.extend(lines.map(|y| (y, window.x, window.x + window.w, hit.clone())));
        }
    }

    /// All is well. The cat has a part in it where its name has room in so many columns.
    pub(super) fn all_dark(&self, view: &View, room: i32) -> String {
        if view.now.agents.is_empty() {
            return tx("All dark. Nobody is here.").into(); // or whodo cannot see them
        }
        let text = tf!("All dark. %s checked: nobody needs you.", self.cat());
        if self.cat().is_empty() || wide(&text) > room { tx("All dark. Nobody needs you.").into() } else { text }
    }

    /// What the windows mean, in `room` columns. A name gets half of them at most, or 40.
    pub(super) fn verdict(&self, view: &View, room: i32) -> Verdict {
        let agents = self.everybody(view);
        let of = |light| agents.iter().filter(move |a| self.light(a) == light);
        // What the user wrote may read like a sentence of its own.
        let named = |a: &Agent, text: fn(&str) -> String| {
            let name = |room: i32| shorten(&a.name, room.max(8) as usize).into_owned();
            let room = (room - wide(&text(""))).min((room / 2).max(40));
            text(&if a.untitled { format!("“{}”", name(room - 2)) } else { name(room) })
        };
        let is = |text, color, about| Verdict { text, color, about };
        let unknown = || {
            let mut away = Self::away(view);
            let known = Self::tells_all(view) && !self.stale();
            let only = away.next().filter(|m| away.next().is_none() && m.name != tx("here") && known).map(|m| shorten(&m.name, 14));
            let (cat, only) = (self.cat(), only.as_deref());
            let named =
                only.map_or_else(|| tf!("%s cannot see everyone right now.", cat), |one| tf!("%s cannot see %s right now.", cat, one));
            let all = [(!cat.is_empty()).then_some(named), only.map(|one| tf!("%s cannot be seen right now.", one))];
            let text = all.into_iter().flatten().find(|text| wide(text) <= room);
            is(text.unwrap_or_else(|| tx("Not everything is known right now.").into()), Color::Wait, About::Nothing)
        };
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
                1 if self.asks(first) && !first.lost => named(first, |name| tf!("%s has a question for you.", name)),
                1 => named(first, |name| tf!("%s may need you.", name)),
                _ => tf!("%d agents may need you.", maybe),
            };
            return is(text, Color::Wait, About::Maybe);
        }
        if !Self::is_sure(view, &agents) {
            return unknown();
        }
        if let Some(end) = self.failures.iter().find(|failure| failure.is_end()) {
            let text = |room: i32| tf!("All dark, but %s.", end.text(room));
            return is(text(room - wide(&tf!("All dark, but %s.", ""))), Color::Wait, About::Ended);
        }
        let open = agents.iter().filter(|a| self.is_open(a)).count();
        match self.odd(&agents) {
            Some(a) if a.stuck || a.failing => {
                is(named(a, |name| tf!("All dark, but have a look at %s.", name)), Color::Wait, About::Stuck)
            }
            Some(a) if open == 1 => {
                is(named(a, |name| tf!("All dark, but %s still waits for your answer.", name)), Color::Plain, About::Stuck)
            }
            Some(_) => is(tf!("All dark, but %d agents still wait for your answer.", open), Color::Plain, About::Stuck),
            None => is(self.all_dark(view, room), Color::Plain, About::Nobody),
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
        let is_told = self.failures.front().is_some_and(Failure::is_end);
        if is_told && view.as_deref().is_some_and(|view| self.verdict(view, 0).about == About::Ended) {
            self.seen.get_or_insert_with(clock::mono);
        } else {
            self.seen = None; // something else is told now
        }
        let lines = wrapped(2, &text, h as usize, w);
        for (y, line) in lines.iter().enumerate() {
            c.put_bold(y as i32, 2, line, color);
        }
        let mut y = lines.len() as i32;
        let high = [TALLEST, LOW].into_iter().find(|high| h - y >= *high);
        // What for, where that is one thing.
        let agents = view.as_deref().map_or(vec![], |view| self.everybody(view));
        let mut lit = agents.iter().filter(|a| self.light(a) == Light::On);
        if let (Some(a), None) = (lit.next().filter(|a| !a.question.is_empty() && h - y > high.unwrap_or(0)), lit.next()) {
            c.put(y, 2, &crate::text::clip(&a.question, (w - 4) as usize), Color::Plain);
            y += 1;
        }
        if let Some(high) = high {
            let spare = h - y - high;
            if let Some(view) = view.as_deref().filter(|_| spare > 0 && !self.stale()) {
                self.counts(c, view, self.verdict(view, w).about, y, 2, w - 2);
                y += spare.min(2);
            }
            self.build(c, &self.street(view.as_deref(), &[], 0, w - 2, high), y + high);
        }
        self.zones.clear(); // a tap would open what has no room here
    }
}
