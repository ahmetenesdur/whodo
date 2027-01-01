use std::io::IsTerminal;
use std::os::unix::process::CommandExt;
use std::process::exit;

use whodo::app::{self, Computers, End, World};
use whodo::collector::Collector;
use whodo::lang::{self, Lang, tx};
use whodo::model::{Trouble, View};
use whodo::screen::{Flow, Screen};
use whodo::term::{self, Colors, Term};
use whodo::{act, config, demo, far, machine, run, state, tf, watch, words};

fn main() {
    // Nothing else may happen then: what it is asked may be the words of a server, and what it prints is the answer.
    if std::env::var_os(machine::ASKED).is_some() {
        exit(machine::refuse(&std::env::args_os().nth(1).unwrap_or_default().to_string_lossy()));
    }
    let args: Vec<String> = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    exit(match args[..] {
        [] => configured(|| if on_terminal() { show(Computers::default(), state::load(), false) } else { print(false) }),
        ["--popup"] => configured(|| show(Computers::default(), state::load(), true)),
        ["--json"] => {
            lang::set(Lang::En); // scripts need words that do not change with the user
            configured(|| print(true))
        }
        ["--watch"] => {
            lang::set(Lang::En);
            configured_for(true, || watch::serve())
        }
        ["--line"] => watch::tmux::serve(),
        ["--tmux"] => watch::tmux::settings(),
        ["--add-machine"] => configured(machine::setup::offer),
        ["--add-machine", ssh] => configured(|| machine::setup::add(ssh, "")),
        ["--add-machine", ssh, name] => configured(|| machine::setup::add(ssh, name)),
        ["--machines"] => configured(machine::setup::list),
        ["--remove-machine", name] => configured(|| machine::setup::remove(name)),
        ["--init-config"] => config::write_example(),
        ["--demo"] => show(demo::Demo::new(false), demo::state(), false),
        ["--demo", "--popup"] => show(demo::Demo::new(false), demo::state(), true),
        ["--demo", "--machines"] => show(demo::Demo::new(true), demo::state(), false),
        ["--demo", "--json"] | ["--json", "--demo"] => {
            lang::set(Lang::En);
            end_with_reader();
            println!("{}", whodo::json::printed(&demo::view(false, &Default::default()).now, true));
            0
        }
        ["--demo", "--line"] | ["--line", "--demo"] => watch::tmux::demo(),
        ["--far"] => far::serve(),
        ["--visit", pid, outer] => far::visit(pid, outer),
        ["--version" | "-V"] => {
            println!("whodo {}", env!("CARGO_PKG_VERSION"));
            0
        }
        ref words if words.iter().any(|arg| ["--help", "-h"].contains(arg)) => {
            print!("{}", include_str!("help.txt"));
            0
        }
        ["--remove-machine"] => {
            eprintln!("whodo: {}", tx("the name is missing, as in: whodo --remove-machine server"));
            2
        }
        _ => {
            eprintln!("whodo: unknown arguments: {}\nTry: whodo --help", args.join(" "));
            2
        }
    })
}

fn on_terminal() -> bool {
    std::io::stdout().is_terminal() && std::io::stdin().is_terminal()
}

/// Go on with the user's configuration, unless there is a mistake in it.
fn configured(run: impl FnOnce() -> i32) -> i32 {
    configured_for(false, run)
}

fn configured_for(frugal: bool, run: impl FnOnce() -> i32) -> i32 {
    match config::load(frugal) {
        Ok(()) => run(),
        Err(why) => {
            eprintln!("whodo: {}\n{why}", tf!("Problem in %s", config::FILE.display().to_string()));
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
        Ok(now) if json => whodo::json::printed(&now, true),
        Ok(now) => words::plain(&View { now, machines: vec![] }),
        Err(why) => {
            let (what, how) = match why {
                Trouble::Closed => (tx("Paseo is not running"), tx("Open the Paseo app or run: paseo start")),
                Trouble::Missing => (
                    tx("Nothing to watch yet: Claude Code, Codex, OpenCode, omp and Paseo were not found here."),
                    tx("Try it with made-up agents: whodo --demo"),
                ),
                Trouble::Broken => (tx("Paseo is not responding."), ""),
            };
            eprintln!("{}", format!("{}. {how}", what.trim_end_matches('.')).trim_end());
            return 1;
        }
    };
    println!("{text}");
    0
}

/// Set where whodo began anew because the user pressed the key for another language, maybe by mistake.
const SPOKE: &str = "WHODO_SPOKE";

/// The screen. `is_popup`: in a window that lies over the user's work until he knows enough, or is where he wants to be.
fn show(mut world: impl World, kept: state::State, is_popup: bool) -> i32 {
    let failed = |why: &str| {
        let term = std::env::var("TERM").unwrap_or_default();
        eprintln!("whodo: {}", tf!("Cannot open the screen (TERM=%s): %s. For a plain list: whodo | cat", term, why));
        1
    };
    if !on_terminal() {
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
        screen.spoke();
    }
    if is_popup {
        act::note_client();
    }
    let end = app::run(&mut term, &mut screen, &mut world, events, is_popup);
    drop(term);
    world.leave(screen.last(), screen.closed());
    match end {
        Ok(End::Flow(flow @ (Flow::Speak(_) | Flow::Again))) => {
            // Every text was chosen at the start, and so were the machines: the program starts itself again.
            let mut me = run::again();
            me.args(std::env::args_os().skip(1));
            match flow {
                Flow::Speak(lang) => me.env("WHODO_LANG", lang.code()).env(SPOKE, "1").env_remove(run::AGAIN),
                _ => me.env(run::AGAIN, "1").env_remove(SPOKE),
            };
            eprintln!("whodo: {}", me.exec());
            1
        }
        Ok(End::Flow(_)) => 0,
        Ok(End::Led(pane)) => {
            pane.iter().for_each(|pane| act::step_aside(pane));
            0
        }
        Ok(End::Signal(signal)) => 128 + signal,
        Err(e) => {
            eprintln!("whodo: {}", config::reason(&e));
            1
        }
    }
}
