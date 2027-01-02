use std::io::IsTerminal;
use std::os::unix::process::CommandExt;
use std::process::exit;

use whodo::app::{self, Computers, End, World};
use whodo::collector::Collector;
use whodo::errand::{Errand, errand};
use whodo::lang::{self, Lang, tx};
use whodo::model::{Trouble, View};
use whodo::out::{self, note, say};
use whodo::screen::{Flow, PHONE, Screen};
use whodo::term::{self, Colors, Term};
use whodo::{act, config, demo, far, machine, run, state, tf, watch, words};

fn main() {
    // Nothing else may happen then: what it is asked may be the words of a server, and what it prints is the answer.
    if std::env::var_os(machine::ASKED).is_some() {
        exit(machine::refuse(&std::env::args_os().nth(1).unwrap_or_default().to_string_lossy()));
    }
    let args: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    exit(out::ended(match errand(&args) {
        Ok(errand) => carry_out(errand),
        Err(why) => {
            note(format!("whodo: {why}\n{}", tx("For help: whodo --help")));
            2
        }
    }))
}

fn carry_out(errand: Errand) -> i32 {
    match errand {
        Errand::Screen { popup } => configured(|| match popup || has_screen() {
            true => show(Computers::default(), state::load(), popup, "whodo"),
            false => print(false),
        }),
        Errand::Demo { popup, machines } if popup || has_screen() => {
            let list = if machines { "whodo --demo --machines" } else { "whodo --demo" };
            show(demo::Demo::new(machines), demo::state(), popup, list)
        }
        Errand::Demo { machines, .. } => {
            say(words::plain(&demo::view(machines, &Default::default())));
            0
        }
        Errand::Json { demo } => {
            lang::set(Lang::En); // scripts need words that do not change with the user
            if demo {
                end_with_reader();
                say(whodo::json::snapshot(&demo::view(false, &Default::default()).now));
                return 0;
            }
            configured(|| print(true))
        }
        Errand::Watch => {
            lang::set(Lang::En);
            configured_for(true, || watch::serve())
        }
        Errand::Line { demo: false } => watch::tmux::serve(),
        Errand::Line { demo: true } => watch::tmux::demo(),
        Errand::Tmux => watch::tmux::settings(),
        Errand::Offer => configured(machine::setup::offer),
        Errand::Add(address, name) => configured(|| machine::setup::add(address, name)),
        Errand::Remove(name) => configured(|| machine::setup::remove(name)),
        Errand::Machines => configured(machine::setup::list),
        Errand::Example => config::write_example(),
        Errand::Far => far::serve(),
        Errand::Visit(pid, outer) => far::visit(pid, outer),
        Errand::Help => {
            say(include_str!("help.txt").trim_end());
            0
        }
        Errand::Version => {
            say(concat!("whodo ", env!("CARGO_PKG_VERSION")));
            0
        }
    }
}

/// Whether somebody sits in front of a terminal that can show the screen. For anybody else there is the plain list.
fn has_screen() -> bool {
    std::io::stdout().is_terminal() && std::io::stdin().is_terminal() && Term::problem().is_none()
}

/// Go on with the user's configuration, unless there is a mistake in it.
fn configured(run: impl FnOnce() -> i32) -> i32 {
    configured_for(false, run)
}

fn configured_for(frugal: bool, run: impl FnOnce() -> i32) -> i32 {
    match config::load(frugal) {
        Ok(()) => run(),
        Err(why) => {
            note(format!("whodo: {}\n{why}", tf!("Problem in %s", config::FILE.display().to_string())));
            2
        }
    }
}

/// A reader that goes away, like `head`, ends this quietly. Never so with the screen or ssh, where a lost connection must not
/// end the program.
fn end_with_reader() {
    // SAFETY: puts back the default for one signal before any thread is there.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
}

/// The list, or everything as JSON.
fn print(json: bool) -> i32 {
    end_with_reader();
    let mut collector = Collector::default();
    let look = collector.snapshot().and_then(|_| {
        collector.costed = 2;
        collector.wait_for_answers();
        collector.snapshot()
    });
    let text = match look {
        Ok(now) if json => whodo::json::snapshot(&now),
        Ok(now) => words::plain(&View { now, machines: vec![] }),
        Err(why) => {
            let (what, how) = match why {
                Trouble::Closed => (tx("Paseo is not running"), tx("Open the Paseo app or run: paseo start")),
                Trouble::Missing => (
                    tx("Nothing to watch yet: Claude Code, Codex, OpenCode, omp and Paseo were not found here."),
                    tx("Try it with made-up agents: whodo --demo"),
                ),
                Trouble::Broken => (tx("Paseo is not responding."), tx("See what it says: paseo ls")),
            };
            note(format!("{}. {how}", what.trim_end_matches('.')));
            return 1;
        }
    };
    say(text);
    0
}

/// Set where whodo began anew because the user pressed the key for another language, maybe by mistake.
const SPOKE: &str = "WHODO_SPOKE";

/// The screen. `is_popup`: in a window that lies over the user's work until he knows enough, or is where he wants to be. `list`:
/// what prints the same as a list.
fn show(mut world: impl World, kept: state::State, is_popup: bool, list: &str) -> i32 {
    let failed = |why: &str| {
        let term = std::env::var("TERM").unwrap_or_default();
        note(format!("whodo: {}", tf!("Cannot open the screen (TERM=%s): %s. For a plain list: %s | cat", term, why, list)));
        1
    };
    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        return failed(tx("input or output is not a terminal"));
    }
    if let Some(why) = Term::problem() {
        return failed(why);
    }
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        term::restore(); // so that the user can read it
        told(panic);
        std::process::exit(101); // whichever thread it was: the others would go on drawing over it
    }));
    let events = match app::events() {
        Ok(events) => events,
        Err(e) => return failed(&config::reason(&e)),
    };
    let mut term = match Term::new(Colors::of_terminal()) {
        Ok(term) => term,
        Err(e) => return failed(&config::reason(&e)),
    };
    let mut screen = Screen::new(kept, std::env::var_os(run::AGAIN).is_none());
    if std::env::var_os(SPOKE).is_some() {
        screen.spoke(Term::size().1 < PHONE);
    }
    if is_popup {
        act::note_client();
    }
    let end = app::run(&mut term, &mut screen, &mut world, events, is_popup);
    drop(term);
    let unconfirmed = screen.unconfirmed();
    if let Some(names) = &unconfirmed {
        // It goes its way without whodo, and nobody else would tell that its end is not known.
        note(format!("whodo: {}", tf!("No confirmation yet from %s. Look there before you answer or write again", names)));
    }
    world.leave(screen.last(), screen.closed());
    match end {
        Ok(End::Flow(flow @ (Flow::Speak(_) | Flow::Again | Flow::Demo))) => {
            // Every text was chosen at the start, and so were the machines: the program starts itself again.
            let (mut me, args) = (run::again(), std::env::args_os().skip(1));
            match flow {
                Flow::Demo => me.arg("--demo").args(is_popup.then_some("--popup")).env_remove(SPOKE),
                Flow::Speak(lang) => me.args(args).env("WHODO_LANG", lang.code()).env(SPOKE, "1").env_remove(run::AGAIN),
                _ => me.args(args).env(run::AGAIN, "1").env_remove(SPOKE),
            };
            note(format!("whodo: {}", me.exec()));
            1
        }
        // tmux takes the window away at once if all is well, and nobody could read what was told above.
        Ok(End::Flow(_)) => i32::from(is_popup && unconfirmed.is_some()),
        Ok(End::Led(pane)) => {
            pane.iter().for_each(|pane| act::step_aside(pane));
            0
        }
        Ok(End::Signal(signal)) => 128 + signal,
        Err(e) => {
            note(format!("whodo: {}", config::reason(&e)));
            1
        }
    }
}
