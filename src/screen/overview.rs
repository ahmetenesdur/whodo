//! The overview, the help, and the question before anything is sent.

use super::{Ask, Field, Kind, PHONE, Screen, Section, beside, colored, header, left_of, text_lines, told, whole, wrapped, wrapped_in};
use crate::canvas::{Canvas, Color, Part, Parts, bold, columns, heading, part, wide};
use crate::lang::{lasted, money, tx};
use crate::model::{Agent, View};
use crate::text::{clip, shorten};
use crate::words::{alarms, whole_story};
use crate::{clock, tf};

/// What stopping an agent means.
pub(super) fn stopping(a: &Agent) -> String {
    let what = tx("This interrupts its current work. The agent is not deleted; a message resumes it.");
    let subagents = match if a.alone { a.subagents.len() } else { 0 } {
        0 => String::new(),
        1 => tx(" Its subagent stops, too.").into(),
        many => tf!(" Its %d subagents stop, too.", many),
    };
    let containers = if a.containers.is_empty() { "" } else { tx(" Its containers may keep running.") };
    what.to_owned() + &subagents + containers
}

impl Ask {
    fn title(&self) -> (&'static str, Color) {
        match self.kind {
            Kind::Stop => (tx("STOP: "), Color::Bad),
            Kind::Permit => (tx("PERMISSION: "), Color::Wait),
            Kind::Message => (tx("MESSAGE: "), Color::Head),
        }
    }

    fn question(&self) -> &'static str {
        match self.kind {
            Kind::Stop => tx("Stop this agent?"),
            Kind::Message => tx("Send this message?"),
            Kind::Permit if self.request.as_ref().is_none_or(|r| r.complete) => tx("Allow this?"),
            Kind::Permit => self.unsure(),
        }
    }

    /// The message in the lines of a window of `w` columns, spaces and all, as far as there is `room` for them; where the cursor is in
    /// these while it is written, and how many lines do not fit.
    pub(super) fn message(&mut self, room: i32, w: i32) -> (Vec<String>, Option<(i32, i32)>, i32) {
        let width = (w.min(150) - 4).max(10) as usize;
        let (lines, (y, x)) = match () {
            () if self.sure => Field::from(self.text.trim()).lines(width),
            () if self.text.is_empty() => (Field::from(self.words()).lines(width).0, (0, 0)),
            () => self.text.lines(width),
        };
        let hidden = (lines.len() as i32 - room).max(0);
        // While it is written the cursor is in sight; before it is sent, all of it can be read.
        let top = if self.sure { self.top } else { self.top.max(y - room + 1).min(y) };
        (self.room, self.top) = (room, top.clamp(0, hidden));
        let cursor = (!self.sure).then_some((y - self.top, x));
        (lines.into_iter().skip(self.top as usize).take(room as usize).collect(), cursor, hidden)
    }

    /// Which machine it is must never be cut: without room behind the name, it gets lines of its own.
    fn own_lines(&self, w: i32) -> Vec<String> {
        let own = self.agent.machine.as_ref().filter(|_| wide(self.title().0) + wide(&self.agent.at_machine()) + 14 > w);
        own.map_or(vec![], |name| crate::text::broken(name, (w - 4).max(1) as usize))
    }
}

impl Screen {
    /// Who needs the user, what it cost, and who finished since then.
    pub(super) fn summary_view(&mut self, c: &mut Canvas, view: &View, since: f64) {
        let (h, full) = (c.grid.h, c.grid.w.min(240));
        let two = beside(full).filter(|(_, right)| header::width_of_limits(view) <= *right);
        let w = if two.is_some() { full } else { full.min(150) };
        // The replies get the lines that nothing else needs.
        let most = if w < PHONE { 2 } else { 8 };
        let fits = |news: &News| news.lines.len() as i32 <= h - 2;
        let news = (2..=most).rev().map(|said| self.summary_of(view, since, w, two, said)).find(fits);
        let news = news.unwrap_or_else(|| self.summary_of(view, since, w, two, 2));
        let seen = self.page(c, news.lines, &news.links, self.page_keys(), w);
        self.saw(seen, news.asked);
    }

    /// The overview in `w` columns, or in `two` beside each other. `said`: how many lines a reply may have.
    fn summary_of(&self, view: &View, since: f64, w: i32, two: Option<(i32, i32)>, said: usize) -> News {
        // With two columns the agents are on the left, and on the right is what they cost.
        let left = two.map_or(w, |(left, _)| left);
        let of = |section| -> Vec<&Agent> { view.now.agents.iter().filter(|a| self.section(a) == section).collect() };
        let (needs, maybe) = (of(Section::Needs), of(Section::Maybe));
        let (unfinished, ended, stuck) = (self.unfinished(view, since), self.ended(view, since), self.stuck(view));
        let title = tx("OVERVIEW");
        let from = clock::hour_minute(since as i64);
        let time = tf!("since %s (%s)", &from, lasted((clock::now() - since) as i64));
        let time = if 4 + wide(title) + wide(&time) <= w - 2 { time } else { tf!("since %s", &from) };
        let mut news =
            News { lines: vec![vec![bold(2, title, Color::Head), part(4 + wide(title), time, Color::Dim)]], links: vec![], asked: vec![] };
        let tell = |lines: &mut Vec<Parts>, mark: &str, text: String, color| {
            lines.push(vec![]);
            let text = wrapped(4, &text, 4, left).into_iter().enumerate();
            lines.extend(text.map(|(i, line)| vec![bold(2, if i == 0 { mark } else { "" }, color), part(4, line, color)]));
        };
        for note in alarms(view) {
            tell(&mut news.lines, "!", format!("{}: {}", note.what, note.text), if note.urgent { Color::Bad } else { Color::Wait });
        }
        for m in view.machines.iter().filter(|m| m.problem.is_some() && !m.is_connecting()) {
            let (mark, color) = if m.is_ill() { ("!", Color::Wait) } else { ("○", Color::Dim) };
            tell(&mut news.lines, mark, format!("{}: {}", m.name, whole_story(m)), color);
        }
        let nothing = [&maybe, &needs, &stuck, &unfinished, &ended].iter().all(|some| some.is_empty());
        let wants = |a: &Agent| if a.question.is_empty() { a.doing.clone() } else { a.question.clone() };
        let odd = |a: &Agent| if a.failing { tx("Failing repeatedly").into() } else { a.doing.clone() };
        let last_words = |a: &Agent| if a.note.is_empty() { tx("No final message").into() } else { a.note.clone() };
        let maybe_wants = |a: &Agent| if self.asks(a) { a.asks.clone() } else { wants(a) };
        news.agents(&Section::Needs.title(), Section::Needs.color(), &needs, &wants, 2, left);
        news.agents(&Section::Maybe.title(), Section::Maybe.color(), &maybe, &maybe_wants, 2, left);
        news.agents(tx("! MAY BE STUCK"), Color::Wait, &stuck, &odd, 2, left);
        news.agents(&Section::Unfinished.title(), Section::Unfinished.color(), &unfinished, &last_words, 1, left);
        news.agents(tx("○ FINISHED"), Color::Ok, &ended, &last_words, said, left);
        if nothing {
            let is_all = Self::away(view).next().is_none();
            let text = if is_all { tx("No agent has finished, and none seems stuck.") } else { tx("Nothing new where whodo can look.") };
            news.lines.extend([vec![], vec![part(2, text, Color::Plain)]]);
        }
        if w < PHONE && view.machines.is_empty() {
            news.lines.extend([vec![], header::figures_line(&view.now, 2, w)]);
        }
        let costs = |w| cost_lines(view, w).into_iter().chain(header::limit_lines(view, w));
        if two.is_none() {
            news.lines.extend(costs(w));
        }
        if let Some((_, right)) = two {
            let costs: Vec<Parts> = costs(right).collect();
            news.lines.resize(news.lines.len().max(1 + costs.len()), vec![]);
            for (line, more) in news.lines[1..].iter_mut().zip(costs) {
                line.extend(more.into_iter().map(|p| Part { x: p.x + w - right, ..p }));
            }
        }
        news
    }

    /// The lines of a permission request that fit on the screen. A complete one can be allowed once its end was shown.
    pub(super) fn request_page(ask: &mut Ask, room: i32, w: i32) -> Vec<(String, Color)> {
        ask.room = room;
        let Some(request) = &ask.request else { return vec![] };
        if ask.width != w {
            (ask.width, ask.top, ask.read) = (w, 0, false); // the pages are others now, so none of them counts as seen
        }
        let lines = colored(&request.text, &request.tool, w);
        let count = lines.len() as i32;
        ask.top = ask.top.min(count - room).max(0);
        if !ask.read && request.complete && ask.top + room >= count {
            ask.read = true;
            ask.at = ask.at.max(clock::mono() - if ask.top > 0 { 0.0 } else { f64::INFINITY }); // what moved it here is no answer
        }
        lines.into_iter().skip(ask.top as usize).take(room as usize).collect()
    }

    /// How many lines the question at the bottom of the screen takes, with its keys.
    pub(super) fn ask_lines(&self, h: i32, w: i32) -> i32 {
        let Some(ask) = &self.ask else { return 0 };
        let text = match ask.kind {
            Kind::Stop => wrapped(2, &stopping(&ask.agent), 3, w).len(),
            Kind::Permit => ask.request.as_ref().map_or(0, |r| whole(&r.text, w).len()),
            Kind::Message => ask.clone().message(i32::MAX, w).0.len(),
        };
        let text = (text as i32).min((h - 10).max(1));
        (ask.own_lines(w).len() + wrapped(2, ask.question(), 5, w).len()) as i32 + text + 4
    }

    /// The message, stop or permission being prepared, over the bottom of the screen.
    pub(super) fn ask_view(&mut self, c: &mut Canvas) {
        let (h, w) = (c.grid.h, c.grid.w);
        let top = h - self.ask_lines(h, w);
        let Some(mut ask) = self.ask.take() else { return };
        let complete = ask.request.as_ref().is_none_or(|r| r.complete);
        let question = wrapped(2, ask.question(), 5, w);
        let (title, color) = ask.title();
        let mut more = 0; // lines of a message that do not fit
        let mut cursor = None;
        // What is only offered is not typed yet.
        let shade = if ask.kind == Kind::Message && ask.text.is_empty() { Color::Dim } else { Color::Plain };
        let plain = |lines: Vec<String>| lines.into_iter().map(|line| (line, shade)).collect();
        let (text, hint): (Vec<(String, Color)>, String) = match ask.kind {
            Kind::Stop => (plain(wrapped(2, &stopping(&ask.agent), 3, w)), String::new()),
            Kind::Permit => {
                let page = Self::request_page(&mut ask, (h - 10).max(1), w);
                (page, ask.request.as_ref().map(|r| r.tool.clone()).unwrap_or_default() + &ask.place)
            }
            Kind::Message => {
                let (text, at, hidden) = ask.message((h - 10).max(1), w);
                (cursor, more) = (at, if ask.sure { hidden } else { 0 });
                (plain(text), ask.arrives().into())
            }
        };
        let own = ask.own_lines(w);
        let place = if own.is_empty() { ask.agent.at_machine() } else { String::new() };
        self.zones.clear(); // what is under the question does not react
        for y in top.max(0)..c.grid.h {
            c.grid.clear_row(y);
        }
        // A short hint, like the tool and `1 / 2`, keeps its room.
        let kept = if wide(&hint) <= 16 { wide(&hint) + 1 } else { 0 };
        let room = (w - 6 - wide(title) - wide(&place) - kept).max(8) as usize;
        // Two agents may have the same name in two projects.
        let project = format!(" · {}", ask.agent.project);
        let fits = !ask.agent.project.is_empty() && wide(&ask.agent.name) + wide(&project) <= room as i32;
        let project = if fits { project.as_str() } else { "" };
        let title = format!("{title}{}{project}{place}", shorten(&ask.agent.name, room));
        c.parts(top + 1, &heading(&title, color, &hint, w.min(150)));
        for (i, line) in own.iter().enumerate() {
            c.put_bold(top + 2 + i as i32, 2, line, color);
        }
        let start = top + 2 + own.len() as i32;
        for (i, (line, color)) in text.iter().enumerate() {
            c.put(start + i as i32, 2, line, *color);
        }
        if let Some((y, x)) = cursor {
            c.cursor(start + y, 2 + x);
        }
        if more > 0 {
            c.put_right(start + text.len() as i32, w - 2, &super::below(more - ask.top), Color::Dim);
        }
        if ask.sure {
            c.grid.focus = Some((h - 1 - question.len() as i32, 2));
            for (i, line) in question.iter().enumerate() {
                c.put_bold(h - 1 - question.len() as i32 + i as i32, 2, line, color);
            }
        }
        let mut keys: Vec<(&'static str, String)> = vec![];
        // Neither answer counts before the question could be seen.
        let settled = ask.settles().is_none();
        let answer = |key, ready: bool, text: &str| if ready { (key, text.into()) } else { ("", format!(" {text}")) };
        match ask.kind {
            Kind::Permit => {
                // What allows keeps its place, so that a second tap on what reads on, or on the no, never hits it.
                keys.push(answer(tx("y"), settled && complete && ask.read, tx("yes, allow")));
                keys.extend([answer(tx("n"), settled, tx("no, deny")), ("Esc", tx("decide later").into())]);
                if complete && !ask.read {
                    keys.push(("↓", tx("read the rest first").into()));
                }
            }
            _ if ask.sure => {
                let yes = if ask.kind == Kind::Stop { tx("yes, stop") } else { tx("yes, send") };
                keys.extend([answer(tx("y"), settled, yes), ("Esc", tx("cancel").into())]);
            }
            _ if ask.text.is_empty() && ask.offer.is_some() => {
                keys.extend([("Enter", tx("use this").into()), ("→", tx("change it").into()), ("Esc", tx("cancel").into())]);
                keys.push(("", tx("or type your own").into()));
            }
            _ if ask.text.trim().is_empty() => keys.extend([("", tx("Type your message").into()), ("Esc", tx("cancel").into())]),
            _ => keys.extend([("Enter", tx("continue").into()), ("Esc", tx("cancel, keep my text").into())]),
        }
        self.ask = Some(ask);
        self.footer(c, keys);
    }

    pub(super) fn help_view(&mut self, c: &mut Canvas) {
        let window = c.grid.w;
        let two = window >= 150; // the keys on the left, the words on the right
        let w = if two { window / 2 } else { window }.min(100);
        let (mut left, mut right): (Vec<Parts>, Vec<Parts>) = (vec![], vec![]);
        let mut lines = &mut left;
        // The explanations stand right of the longest word, which may have a mark.
        let help = help(self.phone && !self.by_keys);
        let x = 6 + help.iter().filter(|(_, text)| !text.is_empty()).map(|(key, _)| wide(key)).max().unwrap_or(0);
        for (key, text) in help {
            if two && key == tx("WINDOWS") {
                lines = &mut right;
            }
            if text.is_empty() {
                lines.push(if key.is_empty() { vec![] } else { heading(key, Color::Head, "", w) });
                continue;
            }
            let words = [tx("Needs you"), tx("May need you"), tx("Working"), tx("Waiting"), tx("Left unfinished"), tx("Idle")];
            let section = Section::ALL.into_iter().zip(words).find(|(_, word)| *word == key).map(|(section, _)| section);
            let word = section.map_or(key.to_owned(), |section| format!("{} {key}", section.mark()));
            let color = if key == "▀" { Color::Head } else { section.map_or(Color::Plain, Section::color) };
            if w < PHONE {
                // The explanation goes below its word.
                lines.push(vec![bold(2, word, color)]);
                lines.extend(text_lines(4, wrapped_in(4, text, 9, w), Color::Plain));
                continue;
            }
            for (i, line) in wrapped_in(x, text, 4, w).into_iter().enumerate() {
                lines.push(vec![bold(2, if i == 0 { word.as_str() } else { "" }, color), part(x, line, Color::Plain)]);
            }
        }
        left.resize(left.len().max(right.len()), vec![]);
        for (line, more) in left.iter_mut().zip(right) {
            line.extend(more.into_iter().map(|p| crate::canvas::Part { x: p.x + w, ..p }));
        }
        self.page(c, left, &[], vec![("Esc", tx("back").into())], if two { 2 * w } else { w });
    }
}

/// The lines of the overview, which of them lead to an agent, and which question stands in which.
struct News {
    lines: Vec<Parts>,
    links: Vec<(usize, String)>,
    asked: Vec<(std::ops::Range<usize>, u64)>,
}

impl News {
    /// Add a part about some agents, with what each of them `says` in `most` lines.
    fn agents(&mut self, title: &str, color: Color, agents: &[&Agent], says: &dyn Fn(&Agent) -> String, most: usize, w: i32) {
        if agents.is_empty() {
            return;
        }
        let lines = &mut self.lines;
        lines.extend([vec![], heading(title, color, &agents.len().to_string(), w)]);
        for a in agents {
            let says = says(a);
            let whole = !a.asks.is_empty() && says == a.asks;
            let earlier = if whole { a.went_on } else { 0 };
            let is_old = a.quiet + earlier >= 86_400; // then the hour alone would look like one of today
            let hour = |at: &String| clock::hour_minute(clock::moment(at) - earlier);
            let at = a.ended.as_ref().map(|at| if is_old { lasted(a.quiet + earlier) } else { hour(at) });
            let at = at.unwrap_or_default();
            let first = lines.len();
            // A long name leaves room for the computer, and in a wide window for the project.
            let (room, machine) = (w - 11, a.at_machine());
            let kept = wide(&machine) + if w < PHONE { 0 } else { wide(&a.project).min(24) + 2 };
            let name = shorten(&a.name, (room - kept).max(8) as usize);
            let left = room - wide(&name) - 2 - wide(&machine);
            let project = if left < 4 { "".into() } else { clip(&a.project, left as usize) };
            let from = format!("{project}{machine}");
            let from = part(11 + wide(&name), from.strip_prefix(" · ").unwrap_or(&from), Color::Dim);
            lines.push(vec![part(2, at, Color::Dim), bold(9, name, Color::Plain), from]);
            if title == Section::Unfinished.title() {
                lines.extend(text_lines(9, wrapped(9, &left_of(a), 2, w), Color::Dim));
                self.asked.extend(a.rest_id().map(|rest| (first..first + 2, rest)));
            }
            // A question is shown whole, for then it counts as read.
            lines.extend(text_lines(9, told(9, &says, if whole { usize::MAX } else { most }, w), Color::Dim));
            if whole {
                self.asked.extend(a.question_id().map(|question| (first..lines.len(), question)));
            }
            if w < PHONE {
                lines.push(vec![]); // room for a finger
            }
            self.links.extend((first..lines.len()).map(|line| (line, a.id.clone())));
        }
        lines.pop_if(|last| last.is_empty()); // what follows brings its own
    }
}

/// Today's cost by the hour.
fn cost_lines(view: &View, w: i32) -> Vec<Parts> {
    let hourly = &view.now.hourly;
    let most = hourly.iter().copied().fold(0.0, f64::max);
    if most <= 0.0 {
        return vec![];
    }
    if w < 80 {
        // No room for the hours. On a phone the sum stands with the other figures, unless there are several computers or no room for it.
        let told = || header::figures_line(&view.now, 2, w).iter().any(|p| p.text == tx("omp today"));
        if w < PHONE && view.machines.is_empty() && told() {
            return vec![];
        }
        let label = tx("omp today");
        return vec![vec![], vec![part(2, label, Color::Dim), bold(3 + wide(label), money(view.now.today), Color::Plain)]];
    }
    let now = clock::local(clock::now() as i64).hour as usize;
    let title = format!("{}  {}", money(view.now.today), tx("in omp, by hour"));
    let mut lines = vec![vec![], heading(tx("COST TODAY"), Color::Head, &title, w)];
    let bars = columns(hourly, 3);
    for line in &bars {
        let at = line.char_indices().nth(3 * now).map_or(line.len(), |(i, _)| i);
        lines.push(vec![part(2, &line[..at], Color::Head), bold(2 + 3 * now as i32, &line[at..], Color::Head)]);
    }
    if let (Some(last), Some(bars)) = (lines.last_mut(), bars.last()) {
        let empty = bars.chars().step_by(3).enumerate().filter(|(_, c)| *c == ' ');
        last.extend(empty.map(|(i, _)| part(2 + 3 * i as i32, "▁▁", Color::Line)));
    }
    let mut hours: Parts = (0..24).step_by(3).map(|i| part(2 + 3 * i, format!("{i:02}"), Color::Dim)).collect();
    if w >= 106 {
        let at = hourly.iter().position(|usd| *usd == most).unwrap_or(0);
        hours.push(part(77, tf!("peak: %s at %02d:00", money(Some(most)), at), Color::Dim));
    }
    lines.push(hours);
    lines
}

/// (key or word, what it does); a word alone is a title. The keys come first: whoever asks for help wants to go on. `taps`: on a
/// phone that passes them on they come last.
fn help(taps: bool) -> Vec<(&'static str, &'static str)> {
    let touch = [
        (tx("TAPS"), ""),
        (tx("An agent"), tx("Opens its details, with a button for what you can do")),
        (tx("A group"), tx("Shows everyone in it")),
        (tx("The cat"), tx("Tells you who it is")),
    ];
    let keys = [
        (tx("NAVIGATION"), ""),
        ("↑ ↓", tx("Select a row (PgUp / PgDn to go faster)")),
        ("Enter", tx("Open or close the selected row's details")),
        ("Esc", tx("Go back or clear the search")),
        ("q", tx("Go back, or quit from the main screen. Agents keep working.")),
        ("/", tx("Search by name, project, machine, activity or tool")),
        (
            "o",
            tx(
                "Overview: who finished while you were away or in the last hour, who stopped with work left, who may be stuck, today's cost and your limits",
            ),
        ),
        ("w", tx("Before you go: who would stop once you walk away, close the lid, quit an app or restart, and why")),
        ("s", tx("Sort by project and name, by load, by cost or, with several, by machine")),
        (tx("i"), tx("Show all idle agents, or hide older ones")),
        ("← →", tx("In a narrow window: the previous or the next page")),
        ("Tab", tx("In a narrow window: the next button. Enter presses it.")),
        ("", ""),
        (tx("AGENT ACTIONS"), ""),
        (
            "a",
            tx(
                "Review what an agent asks for: the selected one, or else the first that asks. Then deny it, or allow it if whodo can show all of it.",
            ),
        ),
        ("m", tx("Message the selected agent without interrupting it. You confirm before it is sent.")),
        ("x", tx("Stop the selected agent, after you confirm. It is not deleted; a message resumes it.")),
        (
            "p",
            tx(
                "Open the selected agent in Paseo, or go to its terminal, also in tmux on a server, to read everything or answer its question",
            ),
        ),
        ("a m x", tx("Only for OpenCode and agents in Paseo. The others are answered in their terminals or apps; p takes you there.")),
        ("", ""),
        (tx("PROGRAM"), ""),
        ("n", tx("Turn notifications on or off: agents that need you, and urgent warnings")),
        ("r", tx("Look again now, also at a server that has refused you")),
        ("l", tx("Switch to Turkish / Türkçe")),
        ("c", tx("Rename the cat, or leave it without a name. At first it is Nochka.")),
        ("Ctrl+Z", tx("Back to the shell for a while; fg brings whodo back")),
        ("Ctrl+C", tx("Quit from anywhere")),
    ];
    let words = [
        (tx("WINDOWS"), ""),
        (tx("Lit"), tx("This agent needs you. The cat sits in its window.")),
        ("?", tx("A faint light: this agent may need you")),
        (tx("Dark"), tx("whodo knows of nothing that this agent needs from you")),
        (
            tx("Eyes"),
            tx(
                "The cat looks out where a look is worth it. If nobody needs you, it watches the yarn or just looks out. Its eyes are narrow while it cannot see everyone.",
            ),
        ),
        (tx("Ball of yarn"), tx("This agent has stopped with something left on its own to-do list")),
        (tx("Blinds"), tx("This agent was at work when its computer was seen last. Now whodo cannot look there.")),
        ("▀", tx("The window with this roof is that of the selected agent. There are as many windows as fit.")),
        ("", ""),
        (tx("GROUPS"), ""),
        (tx("Needs you"), tx("Asks for permission, cannot go on without your answer, or failed and stopped. Look here first.")),
        (
            tx("May need you"),
            tx("Ended with a question that you have not read yet, or whodo cannot tell for sure whether it waits for you"),
        ),
        (tx("Working"), tx("Doing something right now")),
        (tx("Waiting"), tx("Has a task, but is waiting for its turn, an update or another job")),
        (
            tx("Left unfinished"),
            tx(
                "Stopped with something left on its own to-do list. It asks nothing, but usually goes on only after a message. Once you have looked at it, it counts as idle.",
            ),
        ),
        (
            tx("Idle"),
            tx(
                "Finished. 'Not viewed': you have not opened its result in Paseo or OpenCode yet. 'Your turn': it waits for your next message.",
            ),
        ),
        (
            tx("Other load"),
            tx("Everything else that keeps the computer busy. Press Enter to see its processes, or what runs in Docker and for whom."),
        ),
        (tx("Machines"), tx("Other computers whose agents are listed here. Add one with: whodo --add-machine me@server")),
        ("", ""),
        (tx("MARKS"), ""),
        ("↳", tx("In a request: the line above goes on here")),
        ("!", tx("May be stuck, or fails repeatedly")),
        ("✓", tx("Has just finished")),
        ("3/5", tx("How much of its own to-do list is done")),
        ("–", tx("Not known")),
        ("", ""),
        (tx("COLUMNS"), ""),
        (
            tx("Load"),
            tx(
                "Share of its computer's total CPU. The small graph shows the last 30 seconds. It is amber or red only where the computer is busy: that is who makes it slow.",
            ),
        ),
        (tx("Memory"), tx("RAM in use")),
        (
            tx("Cost"),
            tx("Estimated cost since the session began, including subagents, at API prices. Subscriptions are billed differently."),
        ),
        (tx("omp today"), tx("Estimated cost of all omp sessions on a computer since midnight, including archived and closed ones")),
        (
            tx("Limits"),
            tx(
                "How much of your subscription limits you have used, averaged over each provider's accounts. The overview (o) lists every account.",
            ),
        ),
    ];
    let gap = [("", "")];
    if taps {
        return touch.into_iter().chain(gap).chain(words).chain(gap).chain(keys).collect();
    }
    keys.into_iter().chain(gap).chain(words).collect()
}
