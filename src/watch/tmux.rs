//! `whodo --line`: who needs the user, in the status line of tmux. tmux runs this for each terminal that is attached and shows
//! its last line, so it prints one whenever something else is to be said. Only what the user has to act on is lit, the rest
//! has the colors of the line around it. An empty place would look like a whodo that does not run, so the cat is always there.

use std::collections::{HashMap, HashSet};
use std::io::IsTerminal;

use super::{Line, One, id, line, machine};
use crate::far::{CALMLY, find_programs, say};
use crate::model::{Agent, MachineLook, View};
use crate::screen::EVERY;
use crate::text::{cells, shorten};
use crate::{clock, config, demo, lang::tx, out, run, sys, tf};

/// In letters that every font has: nobody needs the user, somebody does, and not everybody can be seen.
const CALM: &str = "=^.^=";
const AWAKE: &str = "=o.o=";
const BLIND: &str = "=-.-=";

/// A terminal of so many columns has room for so many columns of words; a narrower one only for the face and a number.
const WIDE: (usize, usize) = (120, 44);
const NARROW: (usize, usize) = (80, 28);

/// What the user sees for himself, and needs nobody to tell.
#[derive(Default)]
struct Sight {
    /// Since when each agent is in sight.
    came: HashMap<String, i64>,
    /// How each of them was when he saw it last: its state, and since when.
    seen: HashMap<String, (&'static str, i64)>,
}

impl Sight {
    /// Seconds to answer what is asked before the user's eyes; then he may be away, and the light goes on there too.
    const PATIENCE: i64 = 30;

    /// Whether the terminal of a process is on somebody's screen now: in a pane that is neither behind a zoomed one nor
    /// scrolled back.
    fn of_tmux() -> impl Fn(i32) -> bool {
        const PANE: &str = "#{&&:#{session_attached},#{&&:#{window_active},#{&&:#{==:#{pane_in_mode},0},\
            #{||:#{pane_active},#{!=:#{window_zoomed_flag},1}}}}}#{pane_tty}";
        let panes = run::output("tmux", &["list-panes", "-a", "-F", PANE]);
        let shown: HashSet<String> = panes.lines().filter_map(|pane| pane.strip_prefix("1/dev/")).map(Into::into).collect();
        move |pid| sys::terminal(pid).is_some_and(|name| shown.contains(&name))
    }

    /// Without what he sees.
    fn leave(&mut self, mut line: Line, view: &View, now: i64, is_shown: impl Fn(i32) -> bool) -> Line {
        let agents: HashMap<String, &Agent> = view.now.agents.iter().map(|a| (id(a), a)).collect();
        // Which of its sessions a window of OpenCode shows, only that knows. Like Paseo it tells what has been opened.
        let is_before_him = |a: &&Agent| machine(a).is_empty() && !a.takes_orders() && a.process().is_some_and(&is_shown);
        for one in line.all() {
            let how = (one.state, one.since);
            if agents.get(&one.id).is_some_and(is_before_him) {
                self.came.entry(one.id.clone()).or_insert(now);
                self.seen.insert(one.id.clone(), how);
            } else {
                self.came.remove(&one.id);
                if self.seen.get(&one.id).is_some_and(|seen| *seen != how) {
                    self.seen.remove(&one.id); // something has happened since then
                }
            }
        }
        let has_time = |one: &One| self.came.get(&one.id).is_some_and(|came| now - one.since.max(*came) < Self::PATIENCE);
        // Paseo shows itself who has finished there. With many agents that is a new number every minute.
        let is_told = |one: &One, a: &Agent| one.state == "done" && (!a.is_unseen() || !a.alone && one.left == 0);
        // Who waits for an answer goes on with that. All else has happened, and he knows it.
        let waits = |one: &One| one.asked == 0;
        line.needs.retain(|one| !has_time(one));
        line.maybe.retain(|one| if waits(one) { !has_time(one) } else { !self.seen.contains_key(&one.id) });
        line.rest.retain(|one| !self.seen.contains_key(&one.id) && !agents.get(&one.id).is_some_and(|a| is_told(one, a)));
        line
    }
}

/// What there is to say.
#[derive(Debug, Default, PartialEq)]
struct Says {
    face: &'static str,
    /// For a wide terminal, a narrow one, and one without room for words.
    texts: [String; 3],
}

impl Says {
    /// `names`: whom it is about. `one`: the words for one of them; `all`: for so many.
    fn new(face: &'static str, names: &[&str], one: impl Fn(&str) -> String, all: impl Fn(usize) -> String) -> Says {
        let text = |text: String| text.trim_end_matches('.').to_owned();
        let all = text(all(names.len()));
        let (wide, narrow) = match names {
            [name] => {
                let whole = text(one(name));
                let wide = text(one(&shorten(name, WIDE.1 - cells(&text(one(""))))));
                (wide, if cells(&whole) <= NARROW.1 { whole } else { all })
            }
            _ => (all.clone(), all),
        };
        Says { face, texts: [wide, narrow, String::new()] }
    }

    fn short(mut self, text: String) -> Says {
        self.texts[2] = text;
        self
    }
}

fn says(line: &Line) -> Says {
    fn names<'a>(ones: impl Iterator<Item = &'a One>) -> Vec<&'a str> {
        ones.map(|one| one.name.as_str()).collect()
    }
    let rest = |is: fn(&&One) -> bool| names(line.rest.iter().filter(is));
    let (needs, maybe) = (names(line.needs.iter()), names(line.maybe.iter()));
    let unseen: Vec<_> = line.unseen.iter().map(String::as_str).collect();
    let (stuck, unfinished) = (rest(|one| one.state == "stuck"), rest(|one| one.fresh && one.left > 0));
    let finished = rest(|one| one.fresh && one.left == 0);
    match () {
        () if !needs.is_empty() => Says::new(
            AWAKE,
            &needs,
            |name| tf!("%s needs you.", name),
            |n| if n == 1 { tx("1 agent needs you").into() } else { tf!("%d agents need you.", n) },
        )
        .short(needs.len().to_string()),
        () if !maybe.is_empty() => Says::new(
            CALM,
            &maybe,
            |name| if line.maybe[0].kind == "question" { tf!("%s has a question for you.", name) } else { tf!("%s may need you.", name) },
            |n| if n == 1 { tx("1 agent may need you").into() } else { tf!("%d agents may need you.", n) },
        )
        .short(format!("{}?", maybe.len())),
        () if !unseen.is_empty() => Says::new(BLIND, &unseen, |name| tf!("cannot see %s", name), |_| tx("cannot see everyone").into()),
        () if !stuck.is_empty() => Says::new(
            CALM,
            &stuck,
            |name| tf!("%s may be stuck", name),
            |n| if n == 1 { tx("1 agent may be stuck").into() } else { tf!("%d agents may be stuck", n) },
        ),
        () if !unfinished.is_empty() => Says::new(
            CALM,
            &unfinished,
            |name| tf!("%s left work unfinished", name),
            |n| if n == 1 { tx("1 agent left work unfinished").into() } else { tf!("%d agents left work unfinished", n) },
        ),
        () if !finished.is_empty() => Says::new(
            CALM,
            &finished,
            |name| tf!("%s has finished", name),
            |n| if n == 1 { tx("1 agent has finished").into() } else { tf!("%d agents have finished", n) },
        ),
        () => Says { face: CALM, ..Says::default() },
    }
}

/// What a program prints is a format to tmux, and a name must not be taken for a part of it.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if matches!(c, '#' | ',' | '}') {
            out.push('#');
        }
        out.push(c);
    }
    out
}

/// The same for tmux, which chooses by the width of the terminal whenever it draws.
fn for_tmux(says: &Says, in_color: bool) -> String {
    let gap = |text: &String| if text.is_empty() { String::new() } else { "  ".to_owned() + &escaped(text) };
    let [wide, narrow, short] = says.texts.each_ref().map(gap);
    let from = |least: usize, yes: &str, no: &str| format!("#{{?#{{e|>=|:#{{client_width}},{least}}},{yes},{no}}}");
    let text = from(WIDE.0, &wide, &from(NARROW.0, &narrow, &short));
    let (on, off) = match says.face {
        // The colors of a window with a light in it, on the screen of whodo.
        AWAKE if in_color => ("#[push-default]#[bg=#ffc45a,fg=#0d1330,bold] ", " #[default]#[pop-default]"),
        AWAKE => ("#[push-default]#[reverse,bold] ", " #[default]#[pop-default]"),
        _ => ("", ""),
    };
    format!("{on}{}{text}{off}", says.face)
}

fn print(says: &Says) {
    say(for_tmux(says, std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())));
}

/// `whodo --tmux`: what the user adds to his settings, so that tmux does all this.
pub fn settings() -> i32 {
    out::say(include_str!("tmux.conf").trim_end());
    if std::io::stdout().is_terminal() {
        out::note(format!("\n{}", tx("Add these lines to the end of ~/.tmux.conf, then run: tmux source ~/.tmux.conf")));
    }
    0
}

/// Until nobody listens any more.
pub fn serve() -> i32 {
    if config::load(true).is_err() {
        print(&Says::new(BLIND, &["config.ini"], |file| tf!("Problem in %s", file), |_| tf!("Problem in %s", "config.ini")));
        return 2; // tmux asks again after a while
    }
    if std::env::var_os(run::AGAIN).is_none() {
        say(String::new()); // else tmux says itself that there is nothing yet
    }
    find_programs();
    let (mut sight, mut told, mut at) = (Sight::default(), Says::default(), 0.0);
    super::follow("--line", |view, line| {
        let (now, says) = (clock::mono(), says(&sight.leave(line, view, clock::now() as i64, Sight::of_tmux())));
        let is_connecting = || view.machines.iter().any(MachineLook::is_connecting);
        if says.face == BLIND && told == Says::default() && now < 10.0 && is_connecting() {
            return EVERY; // nothing is wrong yet
        }
        // The light is to go out soon after the user's answer.
        let least = if says.face == AWAKE { EVERY } else { CALMLY };
        // tmux gives up whoever has said nothing for an hour.
        if says != told || now - at > 600.0 {
            print(&says);
            (told, at) = (says, now);
        }
        least
    })
}

/// The same with made-up agents.
pub fn demo() -> i32 {
    let now = clock::now() as i64;
    let line = line(&demo::view(false, &Default::default()), now, &mut Default::default(), &Default::default(), |_, _| None);
    print(&says(&line.since(now)));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{self, Lang};
    use crate::model::Group;

    fn some(names: &[&str], state: &'static str, left: usize) -> Vec<One> {
        let one = |name: &&str| {
            let mut line = line(&demo::view(false, &Default::default()), 0, &mut Default::default(), &Default::default(), |_, _| None);
            One { name: name.to_string(), state, left, fresh: state == "done", kind: "", ..line.needs.remove(0) }
        };
        names.iter().map(one).collect()
    }

    #[test]
    fn what_matters_most_is_said_and_only_that() {
        let rest =
            [some(&["Maps"], "stuck", 0), some(&["Pay", "Cart"], "done", 2), some(&["Docs"], "done", 0), some(&["Shop"], "working", 0)];
        let mut line = Line { rest: rest.into_iter().flatten().collect(), unseen: vec!["dev-01".into()], ..Line::default() };
        (line.needs, line.maybe) = (some(&["Login"], "needs", 0), some(&["Taxes"], "maybe", 0));
        let said = |line: &Line| {
            let Says { face, texts: [wide, narrow, short] } = says(line);
            format!("{face} {wide} | {narrow} | {short}")
        };
        assert_eq!(said(&line), "=o.o= Login needs you | Login needs you | 1");
        line.needs.extend(some(&["Search"], "needs", 0));
        assert_eq!(said(&line), "=o.o= 2 agents need you | 2 agents need you | 2");
        line.needs.clear();
        assert_eq!(said(&line), "=^.^= Taxes may need you | Taxes may need you | 1?");
        line.maybe[0].kind = "question";
        assert_eq!(said(&line), "=^.^= Taxes has a question for you | Taxes has a question for you | 1?");
        line.maybe.clear();
        assert_eq!(said(&line), "=-.-= cannot see dev-01 | cannot see dev-01 | ");
        line.unseen.push("Paseo".into());
        assert_eq!(said(&line), "=-.-= cannot see everyone | cannot see everyone | ");
        line.unseen.clear();
        assert_eq!(said(&line), "=^.^= Maps may be stuck | Maps may be stuck | ");
        line.rest.remove(0);
        assert_eq!(said(&line), "=^.^= 2 agents left work unfinished | 2 agents left work unfinished | ");
        line.rest.drain(..2);
        assert_eq!(said(&line), "=^.^= Docs has finished | Docs has finished | ");
        line.rest[0].fresh = false; // the user has looked at whodo since then
        assert_eq!(said(&line), "=^.^=  |  | ");
    }

    /// The agent that `some` tells about, in a terminal of its own: process 7.
    fn in_terminal(change: impl Fn(&mut Agent)) -> View {
        let mut view = demo::view(false, &Default::default());
        let a = view.now.agents.iter_mut().find(|a| a.group == Group::Needs).unwrap();
        (a.alone, a.pid) = (true, Some(7));
        change(a);
        view
    }

    #[test]
    fn what_happens_before_the_users_eyes_is_no_news() {
        let view = in_terminal(|_| ());
        let asks = |since| Line { needs: vec![One { since, ..some(&["Login"], "needs", 0).remove(0) }], ..Line::default() };
        let (mut sight, mut told) = (Sight::default(), vec![]);
        // He goes there ten seconds after it has asked, looks away for a moment, and answers after a while.
        for (now, is_shown) in [(100, false), (110, true), (139, true), (140, true), (145, false), (150, true), (179, true), (180, true)] {
            told.push(sight.leave(asks(100), &view, now, |pid| is_shown && pid == 7).needs.len());
        }
        assert_eq!(told, [1, 0, 0, 1, 1, 0, 0, 1]);

        // How one has ended there is known, also once he is elsewhere; and it can end again.
        let ends = |since, asked| {
            let one = |state| One { since, asked, ..some(&["Docs"], state, 0).remove(0) };
            let (maybe, rest) = if asked > 0 { (vec![one("maybe")], vec![]) } else { (vec![], vec![one("done")]) };
            Line { maybe, rest, ..Line::default() }
        };
        for asked in [0, 7] {
            let mut sight = Sight::default();
            let mut told = |since, is_shown| {
                let line = sight.leave(ends(since, asked), &view, 900, |_| is_shown);
                line.maybe.len() + line.rest.len()
            };
            assert_eq!([told(200, false), told(200, true), told(200, false), told(300, false)], [1, 0, 0, 1]);
        }

        // One that seems stuck is known too, until it has gone on.
        let mut told = |state, is_shown| {
            let line = sight.leave(Line { rest: some(&["Maps"], state, 0), ..Line::default() }, &view, 900, |_| is_shown);
            line.rest.iter().filter(|one| one.state == "stuck").count()
        };
        let looks = [("stuck", false), ("stuck", true), ("stuck", false), ("working", false), ("stuck", false)];
        assert_eq!(looks.map(|(state, is_shown)| told(state, is_shown)), [1, 0, 0, 0, 1]);
    }

    #[test]
    fn only_what_he_surely_sees_counts() {
        let told = |view: &View| {
            let line = Line { needs: some(&["Login"], "needs", 0), rest: some(&["Login"], "done", 0), ..Line::default() };
            let line = Sight::default().leave(line, view, 100, |_| true);
            (line.needs.len(), line.rest.len())
        };
        assert_eq!(told(&in_terminal(|_| ())), (0, 0));
        // One of several windows is open, and it may be in another; or its window shows another session of it.
        assert_eq!(told(&in_terminal(|a| (a.pid, a.near) = (None, vec![7, 8]))), (1, 1));
        assert_eq!(told(&in_terminal(|a| (a.tool, a.new) = ("opencode".into(), true))), (1, 1));
        assert_eq!(told(&in_terminal(|a| (a.tool, a.blind, a.pid, a.near) = ("opencode".into(), true, None, vec![7]))), (1, 1));
        assert_eq!(told(&in_terminal(|a| a.machine = Some("dev-01".into()))), (1, 1));
    }

    #[test]
    fn who_has_finished_in_paseo_is_shown_there() {
        let told = |left, new| {
            let line = Line { rest: some(&["Docs"], "done", left), ..Line::default() };
            let view = in_terminal(|a| (a.alone, a.group, a.new) = (false, Group::Idle, new));
            Sight::default().leave(line, &view, 100, |_| false).rest.len()
        };
        assert_eq!((told(0, true), told(0, false)), (0, 0));
        // But not that something is left on its list, until he has opened it there.
        assert_eq!((told(2, true), told(2, false)), (1, 0));
    }

    #[test]
    fn a_long_name_leaves_room_for_the_rest_of_the_line() {
        let long = "Move the settings of the account page to the new design";
        let [wide, narrow, _] = says(&Line { needs: some(&[long], "needs", 0), ..Line::default() }).texts;
        assert_eq!((wide.as_str(), narrow.as_str()), ("Move the settings of… new design needs you", "1 agent needs you"));
        assert!(cells(&wide) <= WIDE.1);
        // Also in the longest words, in both languages, and whatever takes two columns.
        for language in [Lang::En, Lang::Tr] {
            lang::set(language);
            for (state, left) in [("stuck", 0), ("done", 1), ("done", 0), ("maybe", 0), ("question", 0)] {
                let mut line = Line::default();
                match state {
                    "maybe" | "question" => line.maybe = some(&["名".repeat(70).as_str()], state, left),
                    _ => line.rest = some(&["名".repeat(70).as_str()], state, left),
                }
                line.maybe.iter_mut().for_each(|one| one.kind = one.state);
                let [wide, narrow, _] = says(&line).texts;
                assert!((30..=WIDE.1).contains(&cells(&wide)) && cells(&narrow) <= 32, "{wide} | {narrow}");
            }
        }
    }

    #[test]
    fn tmux_takes_a_name_as_it_is() {
        let says = Says::new(AWAKE, &["a,b}c #(rm) #{pane_id} #[fg=red]"], |name| name.into(), |_| "1 agent".into()).short("1".into());
        let name = "a#,b#}c ##(rm) ##{pane_id#} ##[fg=red]";
        let choice = format!("#{{?#{{e|>=|:#{{client_width}},120}},  {name},#{{?#{{e|>=|:#{{client_width}},80}},  1 agent,  1}}}}");
        let (on, off) = ("#[push-default]#[bg=#ffc45a,fg=#0d1330,bold]", "#[default]#[pop-default]");
        assert_eq!(for_tmux(&says, true), format!("{on} =o.o={choice} {off}"));
        assert!(for_tmux(&says, false).contains("#[reverse,bold]"));
        // Who does not need the user is as quiet as the rest of the line.
        assert_eq!(for_tmux(&Says { face: CALM, ..says }, true), format!("=^.^={choice}"));
    }
}
