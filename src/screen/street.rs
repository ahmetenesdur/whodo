//! Where a tall window has room to spare: every agent has a window, and a light is on, with a cat in it, where one needs
//! the user. The windows keep their places; only the light moves.

use super::{Group, tx};
use crate::canvas::{Canvas, Color, Parts, part, wide};
use crate::model::Agent;
use crate::text::shorten;
use crate::tf;

/// What it takes: a free line above, the windows, and what they mean.
pub const HEIGHT: i32 = 8;
pub const TALLEST: i32 = 6;
/// The width of a lit window, and of the one on a phone.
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

/// The one window of a phone.
#[derive(Clone, Copy, PartialEq)]
pub enum Light {
    On,
    Off,
    /// Dark, and nobody needs the user: only the eyes of the cat are seen.
    Eyes,
}

/// It alone, line by line, from column x.
pub fn window(x: i32, light: Light) -> [Parts; TALLEST as usize] {
    let wall = "█".repeat(WIDTH as usize);
    std::array::from_fn(|row| match (light, row) {
        (Light::On, _) => vec![part(x, pixels(row), Color::Cat)],
        (_, 0) => vec![part(x, "▀".repeat(WIDTH as usize), Color::Edge)],
        (Light::Eyes, 2) => vec![part(x, wall.as_str(), Color::Window), part(x + 4, "▄", Color::Eyes), part(x + 8, "▄", Color::Eyes)],
        _ => vec![part(x, wall.as_str(), Color::Window)],
    })
}

/// A line of the cat in the light.
fn pixels(row: usize) -> String {
    let both = CAT[2 * row].chars().zip(CAT[2 * row + 1].chars());
    both.map(|both| match both {
        ('#', '#') => '█',
        ('#', _) => '▀',
        (_, '#') => '▄',
        _ => ' ',
    })
    .collect()
}

struct Window {
    /// Its place in the street.
    place: u32,
    lit: bool,
    w: i32,
    h: i32,
}

impl Window {
    /// `room`: how wide a dark one may be.
    fn of(id: &str, lit: bool, room: i32) -> Window {
        // As different as the houses of a street, and the same every day.
        let place = id.bytes().fold(0x811c_9dc5_u32, |sum, b| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193));
        let kind = ((place ^ place >> 15).wrapping_mul(0x2c1b_3c6d) >> 8) as i32;
        let (w, h) = if lit { (WIDTH, TALLEST) } else { (room.min(5 + kind % 3), 3 + kind / 3 % 3) };
        Window { place, lit, w, h }
    }
}

/// `agents`: whoever needs the user first. An empty street has windows too. `sure`: everybody's state is known.
pub fn street(c: &mut Canvas, y: i32, w: i32, agents: &[&Agent], sure: bool) {
    let needs = |a: &Agent| a.group == Group::Needs && !a.lost;
    // With many agents the dark windows get smaller, down to two columns; whoever still finds no room has none.
    let lit = agents.iter().filter(|a| needs(a)).count() as i32;
    let others = (agents.len() as i32 - lit).max(1);
    let size = |gap: i32| (w - 4 + gap - lit * (WIDTH + gap)) / others - gap;
    let gap = if size(2) >= 5 { 2 } else { 1 };
    let mut windows: Vec<Window> = vec![];
    let mut room = w - 4;
    for a in agents {
        let window = Window::of(&a.full, needs(a), size(gap).max(2));
        if window.w > room {
            break;
        }
        room -= window.w + gap;
        windows.push(window);
    }
    windows.sort_by_key(|window| window.place);
    if windows.is_empty() {
        windows = ["one", "two", "three", "four", "five", "six"].map(|id| Window::of(id, false, 7)).into();
    }
    let dark = !windows.iter().any(|window| window.lit);
    let middle = windows.len() / 2;
    let watcher = (0..windows.len()).filter(|i| windows[*i].w >= 5).min_by_key(|i| i.abs_diff(middle));
    let ground = y + TALLEST;
    let mut x = 2;
    for (i, window) in windows.iter().enumerate() {
        for row in 0..window.h {
            let (sign, color) = if row == 0 { ("▀", Color::Edge) } else { ("█", Color::Window) };
            c.put(ground - window.h + row, x, &sign.repeat(window.w as usize), color);
        }
        if window.lit {
            for row in 0..TALLEST {
                c.put(y + row, x, &pixels(row as usize), Color::Cat);
            }
        } else if dark && sure && Some(i) == watcher {
            // Nobody needs the user: only its eyes are seen.
            for eye in [1, 3] {
                c.put(ground - window.h + 1, x + (window.w - 5) / 2 + eye, "▄", Color::Eyes);
            }
        }
        x += window.w + gap;
    }
    let name = |name: &str| shorten(name, (w - 40).max(8) as usize).into_owned();
    let odd = agents.iter().find(|a| a.stuck || a.failing);
    let waiting: Vec<_> = agents.iter().filter(|a| needs(a)).collect();
    let (text, color) = match waiting[..] {
        [] if !sure => return,
        [] if odd.is_some() => (tf!("All dark, but have a look at %s.", name(odd.map_or("", |a| &a.name))), Color::Wait),
        [] => (tx("All dark. Nobody needs you.").to_owned(), Color::Dim),
        [one] => (tf!("%s needs you.", name(&one.name)), Color::Lamp),
        _ => (tf!("%d agents need you.", waiting.len()), Color::Lamp),
    };
    debug_assert!(wide(&text) < w);
    c.put(ground + 1, 2, &text, color);
}
