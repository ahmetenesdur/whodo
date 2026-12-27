//! The top of the screen: the computer, or one line for each, and the subscriptions.

use super::{EVERY, Group, Hit, Key, PHONE, Screen, TALL, mark};
use crate::canvas::{Canvas, Color, Parts, Style, alarm, bar, bold, curve, heading, part, trail, wide};
use crate::lang::{lasted, money, percent, span, tx};
use crate::limits::together;
use crate::model::{MachineLook, Off, Provider, Snapshot, Trouble, View, sum};
use crate::text::{clip, shorten, titled};
use crate::{clock, tf};

/// How busy a computer is, in a word.
fn busy(cpu: f64) -> (&'static str, Color) {
    match cpu {
        c if c >= 85.0 => (tx("very busy"), Color::Bad),
        c if c >= 60.0 => (tx("busy"), Color::Wait),
        _ => (tx("calm"), Color::Ok),
    }
}

fn memory_color(used: i64, fine: Color) -> Color {
    alarm(used as f64, 70.5, 85.5, fine)
}

/// Today's cost, as far as it can be known.
fn today(s: &Snapshot, counting: &str) -> String {
    match s.today {
        _ if !s.omp => "–".into(),
        None if !counting.is_empty() => counting.into(),
        today => money(today),
    }
}

impl Screen {
    /// Draw the top of the screen; returns the line after it.
    pub(super) fn header(&mut self, c: &mut Canvas, view: &View, w: i32, tall: bool) -> i32 {
        let s = &view.now;
        let (stale, phone, closed) = (self.stale(), w < PHONE, self.error == Some(Trouble::Closed));
        let machines = !view.machines.is_empty();
        // The agents are still listed, but nobody knows how they are now.
        let broken = format!("! {}", tx("Paseo is not responding"));
        let old = s.off == Off::Broken;
        if old && phone && !stale {
            c.put(0, 2, &broken, Color::Bad);
        } else if stale && phone {
            // No room for a title beside it.
            let text = if closed { tf!("Paseo is off. Data: %s", &s.time) } else { tf!("! No response. Data: %s", &s.time) };
            c.put(0, 2, &text, if closed { Color::Wait } else { Color::Bad });
        } else {
            c.put_bold(0, 2, tx("MY AGENTS"), Color::Head);
            if stale && closed {
                c.put_right(0, w - 2, &tf!("Paseo is not running. Data from %s", &s.time), Color::Wait);
            } else if stale {
                c.put_right(0, w - 2, &tf!("! Paseo is not responding. Data from %s", &s.time), Color::Bad);
            } else {
                let (text, color) = if old { (broken.as_str(), Color::Bad) } else { (s.time.as_str(), Color::Dim) };
                c.put_right(0, w - 2, text, color);
                self.counts(c, view, w - wide(text));
            }
        }
        let low = c.grid.h < TALL;
        if machines {
            return if low { self.machine_strip(c, view, w) } else { self.machine_lines(c, view, w) };
        }
        match (phone, low) {
            (true, true) => 1, // the figures stand below the list
            (true, false) => {
                c.parts(1, &figures(s, 2, w));
                2
            }
            (false, true) => {
                let parts = figures(s, 2, w);
                c.parts(1, &parts);
                self.limits_strip(c, view, 1, parts.last().map_or(2, |last| last.x + wide(&last.text) + 3), w);
                2
            }
            _ if tall => tall_header(c, s, w),
            _ => low_header(c, s, w),
        }
    }

    /// The computers in one line, or two on a phone: how busy each is, those with a problem first.
    fn machine_strip(&mut self, c: &mut Canvas, view: &View, w: i32) -> i32 {
        let ill = |m: &MachineLook| {
            !m.problem.is_empty() && m.problem != tx("connecting…") || m.look.as_ref().is_some_and(|s| s.off == Off::Broken)
        };
        let mut machines: Vec<_> = view.machines.iter().collect();
        machines.sort_by_key(|m| !ill(m));
        let (mut x, mut y, last) = (2, 1, if w < PHONE { 2 } else { 1 });
        for (i, m) in machines.iter().enumerate() {
            let (sign, value, color) = match &m.look {
                _ if ill(m) => ("! ", tx("problem").to_owned(), Color::Wait), // the overview says which
                Some(s) => ("", percent(s.cpu), busy(s.cpu).1),
                None => ("", "…".into(), Color::Dim),
            };
            // Room for this one and, unless it is the last, for the number of those left out.
            let rest = tf!("+%d", machines.len() - i);
            let more = if i + 1 < machines.len() { 3 + wide(&rest) } else { 0 };
            let name = shorten(&m.name, (w - 4 - wide(sign) - wide(&value) - more).clamp(3, 16) as usize);
            let width = wide(sign) + wide(&name) + 1 + wide(&value);
            if x + width + if y == last { more } else { 0 } > w - 1 && x > 2 {
                if y == last {
                    c.put(y, x, &rest, if ill(m) { Color::Wait } else { Color::Dim });
                    return y + 1;
                }
                (x, y) = (2, y + 1);
            }
            c.put_bold(y, x, sign, color);
            c.put(y, x + wide(sign), &name, Color::Plain);
            c.put_bold(y, x + wide(sign) + wide(&name) + 1, &value, color);
            x += width + 3;
        }
        if w >= PHONE {
            self.limits_strip(c, view, y, x, w);
        }
        y + 1
    }

    /// The subscriptions behind the figures of a low window, as far as there is room.
    fn limits_strip(&mut self, c: &mut Canvas, view: &View, y: i32, mut x: i32, w: i32) {
        for p in &view.now.limits {
            let parts = shares(p, x, 1);
            let end = parts.last().map_or(0, |last| last.x + wide(&last.text));
            if parts.len() > 1 && end < w - 1 {
                c.parts(y, &parts);
                self.zones.push((y, x, end, Hit::Key(Key::Char('o'))));
                x = end + 3;
            }
        }
    }

    /// How many agents are in which state, as far as there is room.
    fn counts(&self, c: &mut Canvas, view: &View, w: i32) {
        let agents = &view.now.agents;
        let count = |group| agents.iter().filter(|a| a.group == group).count();
        let needs = count(Group::Needs);
        let (mut x, end, phone) = (5 + wide(tx("MY AGENTS")), w - 4, c.grid.w < PHONE);
        let stuck = Self::stuck(view).len();
        for (n, sign, text, color) in [
            (needs, mark(Group::Needs), if needs == 1 { tf!("%d needs you", needs) } else { tf!("%d need you", needs) }, Color::Bad),
            (
                agents.iter().filter(|a| Self::may_need(a)).count(),
                "?",
                tf!("%d may need you", agents.iter().filter(|a| Self::may_need(a)).count()),
                Color::Wait,
            ),
            (stuck, "!", tf!("%d may be stuck", stuck), Color::Wait),
            (count(Group::Working), mark(Group::Working), tf!("%d working", count(Group::Working)), Color::Ok),
            (count(Group::Waiting), mark(Group::Waiting), tf!("%d waiting", count(Group::Waiting)), Color::Plain),
            (count(Group::Idle), mark(Group::Idle), tf!("%d idle", count(Group::Idle)), Color::Dim),
        ] {
            if n == 0 {
                continue;
            }
            let text = if phone { format!("{sign}{n}") } else { text };
            if x + wide(&text) > end {
                break;
            }
            let strong = matches!(color, Color::Bad | Color::Wait);
            c.draw(0, x, &text, Style { color, bold: strong, ..Style::default() }, None);
            x += wide(&text) + if phone { 2 } else { 3 };
        }
        if self.kept.alerts && x + wide(tx("notifications on")) <= end {
            c.put_right(0, end, tx("notifications on"), Color::Dim);
        }
    }

    /// One line per machine; returns the line after them.
    fn machine_lines(&self, c: &mut Canvas, view: &View, w: i32) -> i32 {
        let room = (c.grid.h / 4).max(2) as usize;
        let silent = |m: &MachineLook| m.look.as_ref().is_some_and(|s| s.off == Off::Broken);
        let ill = |m: &MachineLook| !m.problem.is_empty() || silent(m);
        let mut machines: Vec<_> = view.machines.iter().collect();
        let mut hidden = 0; // of those with a problem
        if machines.len() > room {
            machines.sort_by_key(|m| !ill(m)); // those with a problem first
            hidden = machines.split_off(room - 1).into_iter().filter(|m| ill(m)).count();
        }
        let phone = w < PHONE;
        let name_w = machines.iter().map(|m| wide(&m.name)).max().unwrap_or(0).min(if phone { 12 } else { 20 });
        let mut y = if phone { 1 } else { 2 };
        for m in &machines {
            c.put_bold(y, 2, &shorten(&m.name, name_w as usize), Color::Plain);
            let mut x = 4 + name_w;
            match &m.look {
                _ if !m.problem.is_empty() => {
                    let short = phone && m.problem == tx("Paseo is not responding.");
                    let problem = if short { tx("no response") } else { &m.problem };
                    c.put(y, x, problem, if m.problem == tx("connecting…") { Color::Dim } else { Color::Wait });
                }
                Some(_) if silent(m) => {
                    c.put(y, x, if phone { tx("no response") } else { tx("Paseo is not responding") }, Color::Wait);
                }
                Some(s) if phone => c.parts(y, &figures(s, x, w)),
                Some(s) => {
                    let (word, color) = busy(s.cpu);
                    c.put(y, x, tx("CPU"), Color::Dim);
                    x += wide(tx("CPU")) + 5;
                    c.put_right_bold(y, x, &percent(s.cpu), color);
                    c.put(y, x + 1, word, color);
                    x += 13;
                    if w >= 112 {
                        c.put(y, x, &trail(&s.history, 100.0), color);
                        x += 13;
                    }
                    let used = s.mem_free.map(|free| 100 - free);
                    for (label, value, width, color) in [
                        (
                            tx("Memory"),
                            used.map_or("?".into(), |used| tf!("%d%% used", used)),
                            20,
                            used.map_or(Color::Plain, |used| memory_color(used, Color::Plain)),
                        ),
                        (tx("Today "), today(s, tx("counting")), 18, Color::Plain),
                        ("Disk", tf!("%.0f GB free", s.disk_free), 19, Color::Plain),
                    ] {
                        if x + width <= w - 2 {
                            c.put(y, x, label, Color::Dim);
                            c.put_right_bold(y, x + width, &value, color);
                        }
                        x += width + 3;
                    }
                }
                None => {}
            }
            y += 1;
        }
        if machines.len() < view.machines.len() {
            let rest = view.machines.len() - machines.len();
            if hidden > 0 {
                c.put(y, 2, &tf!("not shown: %d, problems: %d", rest, hidden), Color::Wait);
            } else {
                c.put(y, 2, &tf!("machines not shown: %d", rest), Color::Dim);
            }
            y += 1;
        }
        y
    }

    /// How much of the subscriptions is used, on line y if there are any; returns the line after it.
    pub(super) fn limits_line(&mut self, c: &mut Canvas, view: &View, mut y: i32, w: i32, x: i32) -> i32 {
        if view.now.limits.is_empty() || c.grid.h < TALL {
            return y; // a low window is for the agents
        }
        let phone = w < PHONE;
        if !phone {
            c.put(y, 2, tx("Limits"), Color::Dim);
        }
        let start = if phone { 2 } else { x.max(4 + wide(tx("Limits"))) };
        let gap = if phone { 1 } else { 2 };
        let open = |y| (y, 0, w, Hit::Key(Key::Char('o')));
        let mut x = start;
        for p in &view.now.limits {
            let width = shares(p, 0, gap).last().map_or(0, |last| last.x + wide(&last.text));
            if width <= wide(&p.name) {
                continue;
            }
            if x > start && x + width > w - 1 {
                self.zones.push(open(y));
                (y, x) = (y + 1, start);
            }
            let mut parts = shares(p, x, gap);
            parts[0].color = if phone { Color::Dim } else { Color::Plain };
            c.parts(y, &parts);
            x += width + if phone { 2 } else { 5 };
        }
        if !phone {
            c.put(y, x - 2, tx("used"), Color::Dim);
        }
        self.zones.push(open(y));
        y + 1
    }
}

fn tall_header(c: &mut Canvas, s: &Snapshot, w: i32) -> i32 {
    let (word, color) = busy(s.cpu);
    let number = percent(s.cpu);
    c.put(2, 2, tx("CPU"), Color::Dim);
    c.put_bold(2, 11, &number, color);
    c.put(2, 12 + wide(&number), word, color);
    c.put(3, 11, &agents_share(s), Color::Dim);
    let width = (w - 58).min(120);
    for (i, parts) in curve(&s.history, 100.0, w - 30 - width, width as usize, 3, color).iter().enumerate() {
        c.parts(2 + i as i32, parts);
    }
    let seconds = s.history.len().min(2 * width as usize) as f64 * EVERY;
    c.put(4, 11, &tf!("last %s", lasted(seconds as i64)), Color::Dim);
    let used = s.mem_free.map(|free| 100 - free);
    for (i, (label, value, color)) in [
        (
            tx("Memory"),
            used.map_or("?".into(), |used| tf!("%d%% used", used)),
            used.map_or(Color::Plain, |used| memory_color(used, Color::Plain)),
        ),
        (tx("Today "), today(s, tx("counting")), Color::Plain),
        ("Disk", tf!("%.0f GB free", s.disk_free), Color::Plain),
    ]
    .into_iter()
    .enumerate()
    {
        c.put(2 + i as i32, w - 26, label, Color::Dim);
        c.put_right_bold(2 + i as i32, w - 2, &value, color);
    }
    5
}

fn low_header(c: &mut Canvas, s: &Snapshot, w: i32) -> i32 {
    let gauges = w >= 104;
    let (word, color) = busy(s.cpu);
    let mut x = 2;
    c.put(2, x, tx("CPU"), Color::Dim);
    x += wide(tx("CPU")) + 1;
    if gauges {
        c.parts(2, &bar(x, s.cpu, color));
        x += 11;
    }
    let now = tf!("%.0f%% %s", s.cpu, word);
    c.put_bold(2, x, &now, color);
    let share = agents_share(s);
    c.put(2, x + wide(&now) + 2, &share, Color::Dim);
    x += wide(&now) + wide(&share) + 5;
    if let Some(free) = s.mem_free {
        let used = 100 - free;
        let color = memory_color(used, Color::Ok);
        c.put(2, x, tx("Memory"), Color::Dim);
        x += wide(tx("Memory")) + 1;
        if gauges {
            c.parts(2, &bar(x, used as f64, color));
            x += 11;
        }
        let text = tf!("%d%% used", used);
        c.put_bold(2, x, &text, color);
        x += wide(&text) + 3;
    }
    for (label, value) in [(tx("Today "), today(s, tx("counting"))), ("Disk ", tf!("%.0f GB free", s.disk_free))] {
        if x + wide(label) + wide(&value) <= w - 2 {
            c.put(2, x, label, Color::Dim);
            c.put_bold(2, x + wide(label), &value, Color::Plain);
            x += wide(label) + wide(&value) + 3;
        }
    }
    3
}

fn agents_share(s: &Snapshot) -> String {
    tf!("agents %.0f%%", sum(s.agents.iter().map(|a| a.cpu)))
}

/// `Claude 40%/5h 58%/7d` from column x: how much of a provider's subscriptions is used.
fn shares(p: &Provider, x: i32, gap: i32) -> Parts {
    let window = |key: i64| if key >= 86400 { tf!("%dd", key / 86400) } else { tf!("%dh", key / 3600) };
    let mut parts = vec![part(x, p.name.as_str(), Color::Dim)];
    let mut at = x + wide(&p.name) + 1;
    for t in together(p).iter().filter(|t| t.tier.is_empty()) {
        let (number, window) = (percent(t.used), format!("/{}", window(t.key)));
        parts.push(bold(at, number.as_str(), alarm(t.used, 70.0, 90.0, Color::Plain)));
        parts.push(part(at + wide(&number), window.as_str(), Color::Dim));
        at += wide(&number) + wide(&window) + gap;
    }
    parts
}

/// The state of one computer from column x, in as many words as fit.
pub(super) fn figures(s: &Snapshot, mut x: i32, w: i32) -> Parts {
    let used = s.mem_free.map(|free| 100 - free);
    let mut parts = vec![];
    for (label, value, color) in [
        (tx("CPU"), percent(s.cpu), busy(s.cpu).1),
        (
            tx("Memory"),
            used.map_or("?".into(), |used| percent(used as f64)),
            used.map_or(Color::Plain, |used| memory_color(used, Color::Plain)),
        ),
        (tx("Today "), today(s, ""), Color::Plain),
    ] {
        let label = label.trim();
        if x + wide(label) + 1 + wide(&value) > w - 1 {
            break;
        }
        parts.extend([part(x, label, Color::Dim), bold(x + wide(label) + 1, value.as_str(), color)]);
        x += wide(label) + wide(&value) + 3;
    }
    parts
}

/// The overview's table of subscriptions: one line per account.
pub(super) fn limit_lines(view: &View, w: i32) -> Vec<Parts> {
    let phone = w < PHONE;
    let (first, column) = if phone { (9, 13) } else { (26, 18) };
    let mut lines = vec![];
    for p in &view.now.limits {
        let kinds = together(p);
        let many = p.accounts.len() > 1;
        let mut title = vec![bold(2, p.name.as_str(), Color::Plain)];
        if many && !phone {
            title.push(part(4 + wide(&p.name), tf!("%d accounts", p.accounts.len()), Color::Dim));
        }
        for (i, t) in kinds.iter().enumerate() {
            let tier = if t.tier.is_empty() { String::new() } else { format!(" {}", titled(&t.tier)) };
            title.push(part(first + i as i32 * column, span(t.key) + &tier, Color::Dim));
        }
        lines.push(title);
        for a in &p.accounts {
            let name = if a.name.is_empty() { "–" } else { &a.name };
            let mut parts = vec![part(4, clip(name, first as usize - 5), if many { Color::Plain } else { Color::Dim })];
            if !phone && !a.plan.is_empty() {
                let room = (first - 6 - wide(name)).max(0) as usize;
                parts.push(part(5 + wide(name), clip(&a.plan, room), Color::Dim));
            }
            for (i, t) in kinds.iter().enumerate() {
                let Some(v) = a.windows.iter().rfind(|v| v.key == t.key && v.tier == t.tier) else { continue };
                let x = first + i as i32 * column;
                let number = percent(v.used);
                parts.push(bold(x + 4 - wide(&number), number, alarm(v.used, 70.0, 90.0, Color::Plain)));
                if v.resets != 0.0 && v.used != 0.0 {
                    parts.push(part(x + 6, lasted(((v.resets - clock::now()) as i64).max(60)), Color::Dim));
                }
            }
            lines.push(parts);
        }
    }
    if lines.is_empty() {
        return lines;
    }
    let more = if phone { tx("used, resets in") } else { tx("used, and time until the reset") };
    [vec![], heading(tx("LIMITS"), Color::Head, more, w)].into_iter().chain(lines).collect()
}
