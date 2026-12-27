//! Where a tall window has room to spare: every agent has a window, and a light is on, with a cat in it, where one needs
//! the user. The windows keep their places; only the light moves.

use super::{Group, tx};
use crate::canvas::{Canvas, Color, wide};
use crate::model::Agent;
use crate::text::shorten;
use crate::tf;

/// What it takes: a free line above, the windows, and what they mean.
pub const HEIGHT: i32 = 8;
const TALLEST: i32 = 6;
const GAP: i32 = 2;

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

struct Window {
    /// Its place in the street.
    place: u32,
    lit: bool,
    w: i32,
    h: i32,
}

impl Window {
    fn of(id: &str, lit: bool) -> Window {
        // As different as the houses of a street, and the same every day.
        let place = id.bytes().fold(0x811c_9dc5_u32, |sum, b| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193));
        let kind = (place ^ place >> 15).wrapping_mul(0x2c1b_3c6d) >> 8;
        if lit {
            return Window { place, lit, w: CAT[0].len() as i32, h: TALLEST };
        }
        Window { place, lit, w: 5 + (kind % 3) as i32, h: 3 + (kind / 3 % 3) as i32 }
    }
}

/// `agents`: whoever needs the user first. An empty street has windows too.
pub fn street(c: &mut Canvas, y: i32, w: i32, agents: &[&Agent]) {
    let mut windows: Vec<Window> = vec![];
    let mut room = w - 4;
    for a in agents {
        let window = Window::of(&a.full, a.group == Group::Needs);
        if window.w > room {
            break;
        }
        room -= window.w + GAP;
        windows.push(window);
    }
    windows.sort_by_key(|window| window.place);
    if windows.is_empty() {
        windows = ["one", "two", "three", "four", "five", "six"].map(|id| Window::of(id, false)).into();
    }
    let dark = !windows.iter().any(|window| window.lit);
    let watcher = windows.len() / 2;
    let ground = y + TALLEST;
    let mut x = 2;
    for (i, window) in windows.iter().enumerate() {
        for row in 0..window.h {
            let (sign, color) = if row == 0 { ("▀", Color::Edge) } else { ("█", Color::Window) };
            c.put(ground - window.h + row, x, &sign.repeat(window.w as usize), color);
        }
        if window.lit {
            for (row, pair) in CAT.chunks(2).enumerate() {
                let both = pair[0].chars().zip(pair[1].chars());
                let pixels: String = both
                    .map(|both| match both {
                        ('#', '#') => '█',
                        ('#', _) => '▀',
                        (_, '#') => '▄',
                        _ => ' ',
                    })
                    .collect();
                c.put(y + row as i32, x, &pixels, Color::Cat);
            }
        } else if dark && i == watcher {
            // Nobody needs the user: only its eyes are seen.
            for eye in [1, 3] {
                c.put(ground - window.h + 1, x + (window.w - 5) / 2 + eye, "▄", Color::Eyes);
            }
        }
        x += window.w + GAP;
    }
    let waiting: Vec<_> = agents.iter().filter(|a| a.group == Group::Needs).collect();
    let (text, color) = match waiting[..] {
        [] => (tx("All dark. Nobody needs you.").to_owned(), Color::Dim),
        [one] => (tf!("%s needs you.", shorten(&one.name, (w - 24).max(8) as usize).into_owned()), Color::Lamp),
        _ => (tf!("%d lights are on.", waiting.len()), Color::Lamp),
    };
    debug_assert!(wide(&text) < w);
    c.put(ground + 1, 2, &text, color);
}
