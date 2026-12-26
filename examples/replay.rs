//! Draws what a script tells it, for tests/parity: one JSON step per line in, the cells of the screen out.

use std::io::{BufRead, Write};
use std::sync::Arc;

use serde_json::Value;
use whodo::canvas::Canvas;
use whodo::clock;
use whodo::model::{MachineLook, Snapshot, Trouble, View};
use whodo::screen::{Flow, Key, Screen, Task};
use whodo::state::State;

fn view(v: &Value) -> View {
    let look = |v: &Value| serde_json::from_value::<Snapshot>(v.clone()).expect("a snapshot");
    let machines = v["machines"].as_array().into_iter().flatten().map(|m| MachineLook {
        name: m["name"].as_str().unwrap().into(),
        problem: m["problem"].as_str().unwrap().into(),
        look: (!m["look"].is_null()).then(|| Arc::new(look(&m["look"]))),
    });
    View { machines: machines.collect(), now: look(&v["now"]) }
}

fn key(v: &Value) -> Key {
    match v.as_str().unwrap() {
        "\n" => Key::Enter,
        "\x1b" => Key::Esc,
        "\x7f" => Key::Backspace,
        "\x17" => Key::DeleteWord,
        "\x15" => Key::DeleteAll,
        "UP" => Key::Up,
        "DOWN" => Key::Down,
        "LEFT" => Key::Left,
        "PPAGE" => Key::PageUp,
        "NPAGE" => Key::PageDown,
        "HOME" => Key::Home,
        "END" => Key::End,
        other => Key::Char(other.chars().next().unwrap()),
    }
}

fn main() {
    let (mut screen, mut h, mut w) = (Screen::new(State::default()), 40, 120);
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let step: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if let Some(at) = step["time"].as_f64() {
            clock::fix(at);
        }
        if let Some(kept) = step.get("new") {
            let last = kept["last"].as_f64().unwrap();
            screen = Screen::new(State {
                sort: kept["sort"].as_u64().unwrap() as usize,
                idle: kept["idle"].as_bool().unwrap(),
                alerts: false,
                last,
                lang: String::new(),
            });
        }
        if let Some(size) = step["size"].as_array() {
            (h, w) = (size[0].as_i64().unwrap() as i32, size[1].as_i64().unwrap() as i32);
        }
        if let Some(v) = step.get("look") {
            screen.looked(match v.as_str() {
                Some("closed") => Err(Trouble::Closed),
                Some("missing") => Err(Trouble::Missing),
                Some(_) => Err(Trouble::Broken),
                None => Ok(view(v)),
            });
        }
        let mut flow = Flow::GoOn;
        if let Some(k) = step.get("key") {
            flow = screen.press(key(k), h, w);
        }
        let mut sent = vec![];
        for task in std::mem::take(&mut screen.tasks) {
            if let Task::Act(ask, command) = task {
                sent.push(command);
                screen.acted(*ask, step["well"].as_bool().unwrap_or(true));
            }
        }
        let mut canvas = Canvas::new(h, w);
        screen.draw(&mut canvas);
        let rows: Vec<String> = (0..h).map(|y| canvas.grid.text(y)).collect();
        let styles: Vec<String> = (0..h)
            .map(|y| {
                canvas
                    .grid
                    .row(y)
                    .iter()
                    .map(|c| {
                        let s = c.style;
                        char::from(b'0' + s.color as u8 + 8 * (s.bold as u8) + 16 * (s.lit as u8) + 32 * (s.underline as u8))
                    })
                    .collect()
            })
            .collect();
        serde_json::to_writer(&mut out, &serde_json::json!({"rows": rows, "styles": styles, "sent": sent, "quit": flow != Flow::GoOn}))
            .unwrap();
        out.write_all(b"\n").unwrap();
        out.flush().unwrap();
    }
}
