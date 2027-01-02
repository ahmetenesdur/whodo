//! What whodo is asked to do on the command line.

use crate::lang::tx;
use crate::tf;

#[derive(Debug, PartialEq)]
pub enum Errand<'a> {
    /// The screen, or a list where there is no terminal. `popup`: it lies over the user's work.
    Screen {
        popup: bool,
    },
    Demo {
        popup: bool,
        machines: bool,
    },
    Json {
        demo: bool,
    },
    /// The status line of tmux, and what to add to its configuration.
    Line {
        demo: bool,
    },
    Tmux,
    Watch,
    /// Without an address the names that ssh knows are offered.
    Offer,
    /// An address, and a name or nothing.
    Add(&'a str, &'a str),
    Remove(&'a str),
    Machines,
    Example,
    /// The other end of a connection, and the terminal of an agent there.
    Far,
    Visit(&'a str, &'a str),
    Help,
    Version,
}

const OPTIONS: [&str; 12] = [
    "--add-machine",
    "--demo",
    "--help",
    "--init-config",
    "--json",
    "--line",
    "--machines",
    "--popup",
    "--remove-machine",
    "--tmux",
    "--version",
    "--watch",
];

/// Those with a computer behind them, its address or its name.
const ABOUT_ONE: [&str; 2] = ["--add-machine", "--remove-machine"];

/// What these words ask for, or what is wrong with them. Nothing that looks like an option is ever a name or an address, unless it
/// stands behind `--`, and nothing that stands before the option it would belong to: a slip of the finger must not change anything.
pub fn errand<'a>(args: &[&'a str]) -> Result<Errand<'a>, String> {
    match args[..] {
        ["--far"] => return Ok(Errand::Far),
        ["--visit", pid, outer] => return Ok(Errand::Visit(pid, outer)),
        ["help"] => return Ok(Errand::Help),
        ["version"] => return Ok(Errand::Version),
        _ => {}
    }
    let end = args.iter().position(|arg| *arg == "--").unwrap_or(args.len());
    let (mut options, mut words, mut early) = (vec![], vec![], None);
    let mut is_clear = end < args.len(); // which word is which
    for arg in &args[..end] {
        let (option, word) = match arg.split_once('=') {
            Some((option, word)) if ABOUT_ONE.contains(&option) => (option, Some(word)),
            _ => (*arg, None),
        };
        if option.len() < 2 || !option.starts_with('-') {
            words.push(option);
            continue;
        }
        if ABOUT_ONE.contains(&option) {
            early = early.or(words.first().copied());
        }
        options.push(match option {
            "-h" => "--help",
            "-V" => "--version",
            option => option,
        });
        is_clear |= word.is_some();
        words.extend(word);
    }
    words.extend(args[end..].iter().skip(1));
    // Whoever asks for help wants nothing else to happen, whatever stands beside it.
    if options.contains(&"--help") {
        return Ok(Errand::Help);
    }
    if let Some(unknown) = options.iter().find(|option| !OPTIONS.contains(option)) {
        let meant = nearest(unknown).map_or(String::new(), |known| tf!(". Did you mean %s?", known));
        return Err(tf!("unknown option: %s", *unknown) + &meant);
    }
    let count = options.iter().filter(|option| ABOUT_ONE.contains(option)).count();
    options.sort_unstable();
    options.dedup();
    let fits = match options[..] {
        [] | [_] | ["--demo", "--json" | "--line" | "--machines" | "--popup"] => true,
        _ => options == ["--demo", "--machines", "--popup"],
    };
    if !fits {
        return Err(tf!("these do not go together: %s", options.join(" ")));
    }
    if count > 1 {
        return Err(tx("one computer at a time").into());
    }
    if let Some(word) = early {
        return Err(tf!("unknown argument: %s", word));
    }
    Ok(match (&options[..], &words[..]) {
        ([], []) => Errand::Screen { popup: false },
        (["--popup"], []) => Errand::Screen { popup: true },
        (["--demo"], []) => Errand::Demo { popup: false, machines: false },
        (["--demo", "--popup"], []) => Errand::Demo { popup: true, machines: false },
        (["--demo", "--machines"], []) => Errand::Demo { popup: false, machines: true },
        (["--demo", "--machines", "--popup"], []) => Errand::Demo { popup: true, machines: true },
        (["--json"], []) => Errand::Json { demo: false },
        (["--demo", "--json"], []) => Errand::Json { demo: true },
        (["--line"], []) => Errand::Line { demo: false },
        (["--demo", "--line"], []) => Errand::Line { demo: true },
        (["--tmux"], []) => Errand::Tmux,
        (["--watch"], []) => Errand::Watch,
        (["--machines"], []) => Errand::Machines,
        (["--init-config"], []) => Errand::Example,
        (["--version"], []) => Errand::Version,
        (["--add-machine"], []) => Errand::Offer,
        (["--add-machine"], ["", ..]) => {
            return Err(tx("the address is missing, as in: whodo --add-machine me@server").into());
        }
        (["--add-machine"], [first, second]) if !is_clear && is_address(second) && !first.contains('@') => {
            return Err(tx("the address comes first, as in: whodo --add-machine me@server NAME").into());
        }
        (["--add-machine"], [address]) => Errand::Add(address, ""),
        (["--add-machine"], [address, name]) => Errand::Add(address, name),
        (["--remove-machine"], [] | [""]) => {
            return Err(tx("the name is missing, as in: whodo --remove-machine server").into());
        }
        (["--remove-machine"], [name]) => Errand::Remove(name),
        (_, [.., word]) => return Err(tf!("unknown argument: %s", *word)),
        _ => return Err(tf!("unknown argument: %s", args.join(" "))),
    })
}

/// Whether it can hardly be anything else. A name may have an `@` in it, too.
fn is_address(word: &str) -> bool {
    word.contains('@') && !word.contains(char::is_whitespace)
}

/// The option that somebody has most likely meant, if there is a single one.
fn nearest(word: &str) -> Option<&'static str> {
    let mut near: Vec<(usize, &str)> = OPTIONS.iter().map(|known| (distance(word, known), *known)).filter(|(far, _)| *far <= 2).collect();
    near.sort();
    match near[..] {
        [(_, known)] => Some(known),
        [(first, known), (second, _), ..] if first < second => Some(known),
        _ => None,
    }
}

/// How many letters have to be added, left out or changed to make one word of the other.
fn distance(one: &str, other: &str) -> usize {
    let other: Vec<char> = other.chars().collect();
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (i, a) in one.chars().enumerate() {
        let mut before = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in other.iter().enumerate() {
            let changed = before + usize::from(a != *b);
            before = row[j + 1];
            row[j + 1] = changed.min(before + 1).min(row[j] + 1);
        }
    }
    row[other.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{self, Lang};

    fn of(line: &str) -> Result<Errand<'_>, String> {
        lang::set(Lang::En);
        errand(&line.split_whitespace().collect::<Vec<_>>())
    }

    #[test]
    fn help_is_harmless_wherever_it_stands() {
        for line in ["--help", "-h", "help", "--remove-machine --help", "--add-machine me@box -h", "--json --help", "--nonsense --help"] {
            assert_eq!(of(line), Ok(Errand::Help), "{line}");
        }
        assert_eq!([of("version"), of("-V"), of("--version")], [(); 3].map(|()| Ok(Errand::Version)));
    }

    #[test]
    fn an_option_is_no_name() {
        for line in ["--remove-machine --dry-run", "--add-machine me@box --dry-run", "--add-machine --yes"] {
            assert!(of(line).unwrap_err().starts_with("unknown option: --"), "{line}");
        }
        // One that is really called that can still be taken out.
        assert_eq!(of("--remove-machine -- --help"), Ok(Errand::Remove("--help")));
        assert_eq!(of("--add-machine=me@box box"), Ok(Errand::Add("me@box", "box")));
        assert!(of("--add-machine box me@box").unwrap_err().contains("address comes first"));
        assert!(of("--remove-machine").unwrap_err().contains("the name is missing"));
        assert!(of("--remove-machine a b").unwrap_err().contains("unknown argument: b"));
    }

    #[test]
    fn what_stands_elsewhere_is_no_computer() {
        for (line, why) in [
            ("help --remove-machine", "unknown argument: help"),
            ("version --remove-machine", "unknown argument: version"),
            ("spare --add-machine=box", "unknown argument: spare"),
            ("--remove-machine box --remove-machine", "one computer at a time"),
            ("--remove-machine=box --remove-machine=other", "one computer at a time"),
            ("--add-machine=box --add-machine=other", "one computer at a time"),
            ("--add-machine box --remove-machine box", "these do not go together: --add-machine --remove-machine"),
            ("--json --remove-machine box", "these do not go together: --json --remove-machine"),
            ("--add-machine=box --json", "these do not go together: --add-machine --json"),
            ("--add-machine=", "the address is missing"),
            ("--add-machine= box", "the address is missing"),
            ("--remove-machine=", "the name is missing"),
        ] {
            let said = of(line).unwrap_err();
            assert!(said.contains(why), "{line}: {said}");
        }
        // A name can hold what an address has, where it is clear which is which.
        for line in ["--add-machine me@box Lab@work", "--add-machine=me@box Lab@work", "--add-machine -- me@box Lab@work"] {
            assert_eq!(of(line), Ok(Errand::Add("me@box", "Lab@work")), "{line}");
        }
        assert_eq!(of("--add-machine=box Lab@work"), Ok(Errand::Add("box", "Lab@work")));
        assert_eq!(errand(&["--add-machine", "box", "Lab @ Work"]), Ok(Errand::Add("box", "Lab @ Work")));
        // Saying twice what is only on or off is no mistake.
        assert_eq!(of("--demo --json --demo"), Ok(Errand::Json { demo: true }));
    }

    #[test]
    fn the_order_does_not_matter() {
        assert_eq!(of(""), Ok(Errand::Screen { popup: false }));
        assert_eq!(of("--machines --demo"), Ok(Errand::Demo { popup: false, machines: true }));
        assert_eq!(of("--popup --demo"), Ok(Errand::Demo { popup: true, machines: false }));
        assert_eq!(of("--json --demo"), Ok(Errand::Json { demo: true }));
        assert!(of("--json --machines").unwrap_err().contains("do not go together: --json --machines"));
    }

    #[test]
    fn a_slip_is_named() {
        for (wrong, meant) in [("--jsno", "--json"), ("--mashines", "--machines"), ("--hepl", "--help"), ("--add-machin", "--add-machine")]
        {
            assert_eq!(of(wrong), Err(format!("unknown option: {wrong}. Did you mean {meant}?")));
        }
        for wrong in ["--verbose", "-x", "--no-color"] {
            assert_eq!(of(wrong), Err(format!("unknown option: {wrong}")));
        }
        assert_eq!(of("list"), Err("unknown argument: list".into()));
        // What tmux and another computer hand over is taken as it is.
        assert_eq!(errand(&["--visit", "7", "--help"]), Ok(Errand::Visit("7", "--help")));
    }
}
