//! Plain words for what happens: what an agent does, what a process is, and what deserves the user's attention.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::config::{rule_for, rules};
use crate::lang::{Lang, ago, capital, lang, lasted, money, percent, span, tx};
use crate::limits::together;
use crate::logs::{Kind, Session};
use crate::model::{Agent, Group, Job, MachineLook, Off, Problem, View};
use crate::paths::base_name;
use crate::sys::{MAC, Proc, Procs, cores, tree};
use crate::text::{cells, clip, first, fold, titled, visible};
use crate::{clock, paths, tf};

macro_rules! pattern {
    ($regex:expr) => {{
        static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new($regex).unwrap());
        &*PATTERN
    }};
}

/// Text without what looks like a password or a key: the screen and its lists get shared. Never used on what the user
/// allows.
pub fn discreet(text: &str) -> Cow<'_, str> {
    macro_rules! named {
        ($what:literal) => {
            concat!("(?:", $what, r#")["'`]?(?:\*\*)?\s*[=:](?:\*\*)?\s*"#)
        };
    }
    // What a secret is called; variables of the environment go by their ends.
    macro_rules! secret {
        () => {
            named!(
                "token|secret|passw(?:or)?d|passphrase|(?:api|access|private|secret)[_-]?key|(?-i:[A-Z0-9]_(?:KEY|PASS|PWD))|authorization"
            )
        };
    }
    macro_rules! option {
        () => {
            r"--(?:[\w-]+-)?(?:token|password|passphrase|secret|(?:api|access|auth|private|secret)-key)\s+"
        };
    }
    macro_rules! token {
        () => {
            r#"[^\s"'`$][^\s"']{5,}"#
        };
    }
    // One word, or all between quotes.
    macro_rules! value {
        () => {
            r#"(?:"[^"\n]*"?|'[^'\n]*'?|[^\s'"]+)"#
        };
    }
    // What kind of key it is may be read, if that is known or too short for one. Else either word may be the key.
    macro_rules! kind {
        () => {
            r"(?:bearer|basic|digest|splunk|negotiate|oauth|(?:(?:access|api|app|auth|bot|genie|service|session)[_-]?)?(?:token|key)|[\w-]{1,5})\s+"
        };
    }
    let words = pattern!(concat!(
        "(?i)(",
        named!("authorization"),
        r#"["'`]?"#,
        kind!(),
        ")",
        token!(),
        r#"|(authorization["'`]?(?:\*\*)?\s*:(?:\*\*)?\s*["'`]?)"#,
        token!(),
        r"[ \t]+",
        token!(),
        "|(",
        secret!(),
        r#"["'`]?(?:bearer\s+|basic\s+)?|"#,
        option!(),
        r"|\bbearer\s+)",
        token!(),
        r"|(\b\w+://[^\s/:@]*:)[^\s/@]+(@)|(\s(?:-u|--user)[ =]?[^\s:'\x22\d-][^\s:]*:)[^\s'\x22]+",
        r#"|(\s(?:-u|--user)[ =]?"[^\s:"\d-][^\s:"]*:)[^"\n]+|(\s(?:-u|--user)[ =]?'[^\s:'\d-][^\s:']*:)[^'\n]+"#,
        // A token in the place of a user's name, and the option for a password that these programs have, not the one for a port.
        r"|(\b\w+://)[^\s/:@]{16,}(@)|(\b(?:mysql\w*|mariadb[\w-]*)\s(?:[^\n|;&]*?\s)??(?-i:-p))",
        value!(),
        r"|(\b(?:sshpass|(?:docker|podman|helm)\s(?:[^\n|;&]*?\s)?login)\s(?:[^\n|;&]*?\s)??(?-i:-p)\s*)",
        value!(),
        // Between quotes both words belong to it.
        r#"|(["'][^"'\n]*?"#,
        named!("authorization"),
        "(?:",
        kind!(),
        ")?)",
        token!(),
        r"(?:[ \t]+",
        token!(),
        ")?",
        r"|\b(?:sk-|[sr]k_(?:live|test)_|gh[pousr]_|github_pat_|glpat-|xox[abprs]-|npm_|hf_|AKIA|AIza|eyJ)[\w.-]{12,}"
    ))
    .replace_all(text, "${1}${2}${3}${4}${6}${7}${8}${9}${11}${12}${13}•••${5}${10}");
    // Then all that is left between quotes there. This can only hide more. A quote after `token=` may also be the end of one.
    let quoted = pattern!(concat!(
        r"(?i)(",
        secret!(),
        "|",
        named!("authorization"),
        r"(?:•••|[\w-]+)\s+|",
        option!(),
        r"|\bbearer\s+)",
        r#"(?:(")[^"$\s,.;:)][^"\n]{5,}|(')[^'$\s,.;:)][^'\n]{5,}|(`)[^`$\s,.;:)•][^`\n]{5,})"#
    ));
    match words {
        Cow::Borrowed(words) => quoted.replace_all(words, "${1}${2}${3}${4}•••"),
        Cow::Owned(words) => quoted.replace_all(&words, "${1}${2}${3}${4}•••").into_owned().into(),
    }
}

/// `Shop · Fix the cart` in project `shop` -> (`Shop`, `Fix the cart`). A project may be told as a path; where it is, is
/// nobody's business.
pub fn title(name: &str, project: &str) -> (String, String) {
    let last = |path: &str| path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
    let project = last(project);
    let project = pattern!("^project-|-app$").replace_all(&project, "");
    if let Some((head, rest)) = name.split_once(" · ")
        && let head = pattern!("^project-|-app$").replace_all(&last(head), "").into_owned()
        && fold(&head) == fold(&project)
    {
        return (head, rest.into());
    }
    let mut letters = project.chars();
    let project = letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
    // Paseo cuts an unnamed session's first message at 60 characters and uses it as the name.
    let name = if name.chars().count() >= 58 { tx("Untitled session") } else { name };
    (project, name.into())
}

/// Processes that only carry others: shells, waits, omp's own workers, interpreters with nothing to run. Or that have ended
/// (`<defunct>`), which nobody has taken note of.
pub fn helper(args: &str) -> bool {
    pattern!(concat!(
        r"^(?:omp\b|(?:\S*/)?(?:claude|codex|opencode(?:2|-cli|-pty|-native)?(?:\.exe)?|(?:ba|z)?sh|sleep|tail|tee|lockf|flock|caffeinate|uv|npm|pnpm)(?:\s|$)|-\w*sh\b|(?:\[.*\] )?<defunct>|",
        r"\S*esbuild|npm exec|\S*[Pp]ython[\d.]*(?:\s*$|.*/runner-\w+\.py)|\S*python\S* -c from multiprocessing)"
    ))
    .is_match(args)
}

/// The heaviest real work among these processes.
pub fn jobs(pids: &[i32], procs: &Procs) -> Vec<Job> {
    let mut real: Vec<&Proc> = pids.iter().filter_map(|pid| procs.get(pid)).filter(|p| !helper(&p.args)).collect();
    real.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.total_cmp(&a.mem)));
    real.iter().take(6).map(|p| (job_name(&p.args), p.cpu / cores(), p.mem, p.age)).collect()
}

/// A command line without folders and options: `python report.py weekly`.
fn job_name(args: &str) -> String {
    if let Some(app) = pattern!(r"^/Applications/([^/]+)\.app/").captures(args) {
        return app[1].into();
    }
    let args = discreet(first(args, 2000)); // before the options go: they tell what is a password
    let hidden = |word: &str| word.trim_matches(['"', '\'', '`']) == "•••";
    let kept: Vec<&str> =
        args.split_whitespace().filter(|w| !w.starts_with('-') && !hidden(w)).map(|w| base_name(w.trim_end_matches('/'))).collect();
    let name = kept.join(" ");
    first(if name.is_empty() { &args } else { &name }, 200).into()
}

/// The kind of a tool that an agent runs, for its details.
pub fn tool_name(args: &str) -> Option<&'static str> {
    static KINDS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"qemu-system", tx("Android emulator")),
            (r"typescript/bin/tsc|/tsc ", tx("Type check")),
            (r"--test\b|--test-|\bvitest|\bjest", tx("Tests")),
            (r"expo start", tx("App server")),
            (r"^(\S*/)?git ", "Git"),
            (r"^(\S*/)?gh ", "GitHub"),
            (r"xcodebuild($|[^m]|m$|m[^c]|mc$|mc[^p])", tx("iOS build")), // not xcodebuildmcp
            (r"^(\S*/)?(cargo|rustc)\b", tx("Rust build")),
            (r"^\S*python", "Python"),
            (r"^(\S*/)?node\b", "Node"),
        ]
        .into_iter()
        .map(|(sign, name)| (Regex::new(&format!("(?i){sign}")).unwrap(), name))
        .collect()
    });
    if helper(args) { None } else { KINDS.iter().find(|(sign, _)| sign.is_match(args)).map(|(_, name)| *name) }
}

/// (name, seconds) of a configured wait while nothing but shells runs under it.
pub fn queued(own: &[i32], procs: &Procs, kids: &HashMap<i32, Vec<i32>>) -> Option<(String, i64)> {
    let waits = &rules().wait;
    if waits.is_empty() {
        return None;
    }
    let turns: Vec<i32> = own.iter().copied().filter(|pid| rule_for(waits, &procs[pid].args).is_some()).collect();
    let oldest = &procs[turns.iter().max_by(|a, b| procs[*a].age.total_cmp(&procs[*b].age))?];
    let shells = pattern!(r"^(?:(\S*/)?(bash|sh|sleep|lockf|flock|grep|ps)\b|omp __omp)");
    let quiet = turns.iter().flat_map(|pid| tree(*pid, kids)).filter_map(|pid| procs.get(&pid)).all(|p| shells.is_match(&p.args));
    quiet.then(|| (rule_for(waits, &oldest.args).map(|rule| rule.name.clone()).unwrap_or_default(), oldest.age as i64))
}

/// A command without the folder change in front and with the home folder as ~.
pub fn tidy(command: &str) -> String {
    let home = paths::HOME.to_string_lossy();
    let command = pattern!(r"^cd \S+\s*(&&|;)\s*").replace(command, "");
    if home.len() > 1 { command.replace(&*home, "~") } else { command.into_owned() }
}

/// What a shell command does.
fn purpose(command: &str) -> &'static str {
    // The first match wins.
    static PURPOSES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"\badb\b|\bsimctl\b", tx("Using a phone or simulator")),
            (r"\b(vitest|jest|pytest|unittest)\b|--test\b|\b(pnpm|npm|yarn|bun|cargo)( run)? (test|check)\b", tx("Running tests")),
            (r"\bxcodebuild\b|\bgradlew\b|\btsc\b|\b(pnpm|npm|yarn|bun|cargo)( run)? build\b", tx("Building")),
            (r"\b(eslint|prettier|biome|ruff|mypy|clippy)\b", tx("Checking code")),
            (r"\bgit (\S+ )?(commit|push|rebase|merge|cherry-pick|tag|add)\b", tx("Saving its changes")),
            (r"\bpaseo (send|run)\b", tx("Talking to other agents")),
            (r"(^|[;&|(\n]\s*)docker(-compose| (compose|buildx|image))?( -[^\s;&|]+( [^\s;&|-][^\s;&|]*)?)*? build(\s|$)", tx("Building")),
            (r"(^|[;&|(\n]\s*)docker(-compose)?\s|\bopen [^;&|]*-g?a Docker\b", tx("Using Docker")),
            (r"\bcat >|\btee \S|\bsed -i|\bperl -\S*i|^(mkdir|cp|mv|rm) ", tx("Preparing files")),
            (r"\b(curl|wget|yt-dlp)\b", tx("Fetching from the web")),
            (r"(^|[;&|] *)gh ", tx("Working on GitHub")),
        ]
        .into_iter()
        .map(|(sign, text)| (Regex::new(sign).unwrap(), text))
        .collect()
    });
    const READERS: &str = " sed grep rg cat head tail ls wc jq awk find fd stat diff less nl tree du cut sort uniq file cd echo date \
                           printf test true git pwd which type tr column xargs ";
    let command = tidy(command);
    let command = command.split("<<").next().unwrap_or("").trim();
    if let Some((_, text)) = PURPOSES.iter().find(|(sign, _)| sign.is_match(command)) {
        return text;
    }
    let programs: Vec<&str> = command
        .split([';', '|', '&'])
        .filter_map(|part| {
            let bare = pattern!(r"^\s*(export\s+)?(\w+=\S*(\s+|$))+").replace(part, "");
            let word = part[part.len() - bare.len()..].split_whitespace().next()?;
            Some(base_name(word))
        })
        .collect();
    let script = pattern!(r"^(?:(python[\d.]*|node|uvx?|deno|bun|ruby|bash|sh|perl)$|.*\.(sh|py|mjs|js)$)");
    if programs.iter().any(|p| script.is_match(p)) {
        return tx("Running a script");
    }
    match programs.first() {
        Some(p) if READERS.contains(&format!(" {p} ")) => tx("Reading code and logs"),
        _ => tx("Running a command"),
    }
}

/// A program's name as people write it.
pub fn program(name: &str) -> String {
    match name {
        "" | "omp" => name.into(),
        "claude" => "Claude Code".into(),
        "opencode" => "OpenCode".into(),
        name => titled(&name.replace('-', " ")),
    }
}

/// The same with the app that an agent is a chat of. Without one it runs in a terminal, where it is answered too.
pub fn program_of(a: &Agent) -> String {
    let (program, app) = (program(&a.tool), if a.alone { a.app.as_str() } else { "Paseo" });
    if program.is_empty() || app.is_empty() || app == program { program } else { crate::tf!("%s in %s", program, app) }
}

/// What a tool call does.
pub fn action(tool: &str, detail: &str) -> String {
    match tool {
        "edit" | "write" | "ast_edit" => tx("Editing files"),
        "read" | "grep" | "glob" | "lsp" => tx("Reading code"),
        "eval" => tx("Running code"),
        "web_search" => tx("Searching the web"),
        "wait" => tx("Waiting"),
        "ask" => tx("Asking you a question"),
        "todo" => tx("Updating its to-do list"),
        t if t == "task" || t.contains("agent") => tx("Talking to other agents"),
        t if t.contains("terminal") => tx("Using a terminal"),
        t if t.contains("heartbeat") || t.contains("schedule") => tx("Setting a reminder"),
        "bash" => purpose(detail),
        "" => tx("Working"),
        t => return tx("Using a tool: ").to_owned() + t.rsplit("__").next().unwrap_or(t),
    }
    .into()
}

/// What a program says about one of its sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Working,
    /// Between two steps of work that goes on by itself.
    Between,
    Permission,
    Question,
    /// It waits for the user, and does not say for what.
    Blocked,
    /// A menu is open there, most likely by the user's own hand.
    Menu,
    Idle,
    Failed,
    Unknown,
}

/// What is known about an agent when its state is put into words.
pub struct Facts<'a> {
    /// What its own program says; then nothing is guessed from the log.
    pub told: Option<State>,
    /// Its log cannot tell a command that runs from one that waits for a permission, and nothing runs.
    pub silent: bool,
    pub status: &'a str,
    pub attention: Option<&'a str>,
    pub session: Option<&'a Session>,
    /// What its running call may have started, or if there is none, everything.
    pub tools: &'a [&'static str],
    /// Percent of the whole computer, over the last rounds.
    pub cpu: f64,
    pub quiet: i64,
    pub queue: Option<(String, i64)>,
    /// How many agents and jobs it has started and waits for, if Paseo tells that.
    pub awaits: i64,
    /// How many of its subagents are at work.
    pub subagents: usize,
    /// A process it started is still at work.
    pub busy: bool,
    /// It has a job whose end its program tells it: then it goes on by itself.
    pub resumes: bool,
    /// How much of its own to-do list is not done, if that is the user's concern.
    pub left: usize,
}

/// What kind of answer an agent waits for, in the words of the Program Status Protocol.
pub fn call(a: &Agent) -> &'static str {
    match a {
        a if !a.requests.is_empty() => "permission",
        // Paseo names a question like a permission, but there is no request to answer with yes or no.
        a if !a.alone && !a.question.is_empty() => "question",
        a if a.doing == tx("Needs your permission") => "permission",
        a if !a.question.is_empty() || a.doing == tx("Asking you a question") => "question",
        _ => "",
    }
}

/// Whether one that is done has left a job at work.
pub fn job_goes_on(a: &Agent) -> bool {
    let unfinished = || tf!("%d left, a job is still running", a.left());
    a.group == Group::Idle && (a.doing == tx("Done, but a job is still running") || a.doing == unfinished())
}

/// What an agent asks for first, without how many more there are.
pub fn first_asked(question: &str) -> &str {
    let more = |rest: &str| rest.strip_suffix(')').is_some_and(|n| n.parse::<usize>().is_ok());
    question.rsplit_once(" (+").filter(|(_, rest)| more(rest)).map_or(question, |(first, _)| first)
}

/// (group, plain sentence, looks stuck) for one agent.
pub fn doing(f: &Facts) -> (Group, String, bool) {
    let told = |group, text: &str| (group, text.to_owned(), false);
    match f.told {
        Some(State::Permission) => return told(Group::Needs, tx("Needs your permission")),
        Some(State::Question) => return told(Group::Needs, tx("Asking you a question")),
        Some(State::Blocked) => return told(Group::Needs, tx("Waiting for you")),
        Some(State::Failed) => return told(Group::Needs, tx("Failed and stopped")),
        // A script that it has left in the background.
        Some(State::Between) if f.subagents == 0 && f.session.is_some_and(|s| s.kind == Kind::OpenCode) => {
            return told(Group::Working, tx("Its background job is running"));
        }
        Some(State::Between) if f.subagents == 0 => return told(Group::Waiting, tx("Between two steps")),
        Some(State::Unknown) => return told(Group::Waiting, tx("State unknown")),
        Some(State::Working | State::Between | State::Idle | State::Menu) | None => {}
    }
    if f.attention == Some("permission") {
        return told(Group::Needs, tx("Needs your permission"));
    }
    if f.attention == Some("error") || f.status == "error" {
        return told(Group::Needs, tx("Failed and stopped"));
    }
    let loaded = f.cpu * cores() >= 20.0;
    // Its turn is over, but whatever ends starts it again.
    let awaits = || match f.awaits {
        1 => told(Group::Waiting, tx("Waiting for 1 agent or job")),
        many => (Group::Waiting, tf!("Waiting for %d agents or jobs", many), false),
    };
    if f.status == "idle" && f.awaits > 0 {
        return awaits();
    }
    if f.status == "idle" && f.resumes {
        return match loaded {
            true => told(Group::Working, tx("Its background job is running")),
            false => told(Group::Waiting, tx("Waiting for its background job")),
        };
    }
    if f.status == "idle" {
        let since = ago(f.quiet);
        return match f.attention {
            // That may be what it waits for, however quiet it is.
            _ if (loaded || f.busy) && f.left > 0 => (Group::Idle, tf!("%d left, a job is still running", f.left), false),
            _ if loaded => told(Group::Idle, tx("Done, but a job is still running")),
            _ if f.left > 0 => (Group::Idle, tf!("%d left to do (%s)", f.left, since), false),
            Some("finished") => (Group::Idle, tf!("Done, not viewed (%s)", since), false),
            Some("reply") => (Group::Idle, tf!("Done, your turn (%s)", since), false),
            _ => (Group::Idle, tf!("Idle (%s)", since), false),
        };
    }
    if !matches!(f.status, "running" | "initializing") {
        return (Group::Waiting, tx("Status: ").to_owned() + f.status, false);
    }
    if f.session.is_some_and(|s| !s.approvals.is_empty()) {
        return told(Group::Needs, tx("Needs your permission"));
    }
    // A question that was answered may stay open in the log for a moment; the program knows better.
    let running = || f.session.into_iter().flat_map(|s| s.running.values()).filter(|(_, tool, _)| f.told.is_none() || tool != "ask");
    if running().any(|(_, tool, _)| tool == "ask") {
        return told(Group::Needs, tx("Asking you a question"));
    }
    if f.silent {
        return told(Group::Waiting, tx("May be waiting for your answer"));
    }
    if let Some((name, since)) = &f.queue {
        return (Group::Waiting, format!("{name} ({})", lasted(*since)), false);
    }
    let kinds = [
        (tx("Tests"), tx("Running tests")),
        (tx("Type check"), tx("Checking code for errors")),
        (tx("iOS build"), tx("Building the iOS app")),
    ];
    let job = kinds.into_iter().find(|(tool, _)| f.tools.contains(tool)).map(|(_, text)| text);
    if let Some((since, tool, detail)) = running().find(|(_, tool, _)| tool != "wait") {
        let age = clock::seconds_since(since.as_deref());
        let long = if age >= 120 { format!(" ({})", lasted(age)) } else { String::new() };
        let text = job.filter(|_| tool == "bash").map_or_else(|| action(tool, detail), str::to_owned);
        return (Group::Working, text + &long, false);
    }
    let waits = running().next().is_some();
    if waits || f.told == Some(State::Between) || f.told.is_none() && f.session.is_some_and(|s| s.turn_over) {
        return if f.subagents == 1 {
            told(Group::Working, tx("Its subagent is working"))
        } else if f.subagents > 1 {
            (Group::Working, tf!("Its %d subagents are working", f.subagents), false)
        } else if loaded {
            told(Group::Working, job.unwrap_or(tx("Its background job is running")))
        } else if f.busy || f.resumes {
            told(Group::Waiting, tx("Waiting for its background job"))
        } else if waits {
            (Group::Waiting, tf!("Waiting for an update (%s)", lasted(f.quiet)), f.quiet > 1800)
        } else if f.awaits > 0 {
            awaits()
        } else {
            (Group::Waiting, tf!("Stopped, no jobs running (%s)", lasted(f.quiet)), f.quiet > 300)
        };
    }
    if f.quiet > 600 {
        return (Group::Waiting, tf!("No response from the model (%s)", lasted(f.quiet)), true);
    }
    // Without a readable log the state is all Paseo tells; say so instead of guessing.
    let unknown = || job.unwrap_or(tx("Working, details unavailable"));
    told(Group::Working, if f.session.is_some_and(|s| s.when.is_some()) { tx("Thinking") } else { unknown() })
}

/// The program of a command line, without its folder.
pub fn program_name(args: &str) -> &str {
    base_name(args.split(' ').next().unwrap_or(""))
}

/// What a process that belongs to no agent is called.
pub fn other_name(p: &Proc, procs: &Procs) -> String {
    // The program itself: what it was given may be private.
    if let Some(app) = pattern!(r"^(?:/Users/[^/]+)?/Applications/([^/]+)\.app/").captures(&p.args) {
        return app[1].to_owned() + tx(" (app)");
    }
    // On Linux what runs in a container is a process like any other, below one of Docker's.
    let is_docker = |p: &Proc| program_name(&p.args).starts_with("containerd-shim") && p.args.contains(" -namespace moby ");
    let mut above = (!MAC || !rules().load.is_empty()).then_some(p);
    let (mut left, mut in_docker) = (64, false);
    while let Some(p) = above.filter(|_| left > 0) {
        if let Some(rule) = rule_for(&rules().load, &p.args) {
            return rule.name.clone();
        }
        in_docker |= is_docker(p);
        above = procs.get(&p.ppid);
        left -= 1;
    }
    if p.args.contains("/CoreSimulator/") {
        return tx("iPhone simulator").into();
    }
    if let Some(machine) = crate::docker::machine_in(&p.args) {
        return machine.into();
    }
    if p.args.contains("qemu-system") {
        return tx("Android emulator").into();
    }
    // `(name)` has just ended; `nginx: worker`
    let base = base_name(p.args.split_whitespace().next().unwrap_or("")).trim_matches(['(', ')', ':']);
    if base.starts_with("mds") || base.starts_with("mdworker") {
        return tx("macOS file indexing (Spotlight)").into();
    }
    if MAC && (p.args.starts_with("/System/") || p.args.starts_with("/usr/")) {
        return "macOS".into();
    }
    if p.args.starts_with('[') && p.args.ends_with(']') {
        return tx("Linux kernel").into(); // no command line; the name may hold a slash: [kworker/0:1]
    }
    match base {
        _ if in_docker => "Docker".into(),
        "dockerd" | "docker-proxy" => "Docker".into(),
        "omp" => tx("omp (other sessions)").into(),
        "node" => tx("Other Node processes").into(),
        "codex" if p.args.contains(" app-server") => tx("Codex (all sessions)").into(),
        "opencode" | "opencode.exe" if p.args.contains(" serve") => tx("OpenCode (all sessions)").into(), // npm calls it that everywhere
        base => base.into(),
    }
}

/// A sentence explaining a row of OTHER LOAD, or nothing.
pub fn about(name: &str) -> &'static str {
    let known = [
        (
            tx("macOS file indexing (Spotlight)"),
            tx("macOS is making new files searchable. The load rises when agents write many files, and drops on its own."),
        ),
        ("macOS", tx("The system's own work.")),
        (tx("Kernel and small jobs"), tx("Everything too small to list separately, and the kernel's own work.")),
        (tx("omp (other sessions)"), tx("omp sessions opened in a terminal, outside Paseo.")),
    ];
    let known = known.into_iter().find(|(known, _)| *known == name).map(|(_, text)| text);
    known.or_else(|| rules().load.iter().find(|rule| discreet(&rule.name) == name).map(|rule| rule.about.as_str())).unwrap_or("")
}

/// `Waiting for its turn (52 min)` -> (`Waiting for its turn`, `52 min`).
pub fn split_time(text: &str) -> (&str, &str) {
    text.split_once(" (").map_or((text, ""), |(main, rest)| (main, rest.trim_end_matches(')')))
}

/// The same in a group whose title says already that it waits or works: `Waiting for its background job` -> `background job`.
pub fn briefly(text: &str) -> &str {
    let (before, after) = match lang() {
        Lang::En => (&["Waiting for its ", "Waiting for ", "Its "][..], &[" are working", " is working", " is running"][..]),
        Lang::Tr => (&[][..], &[" bekleniyor", " bekliyor", " çalışıyor", " sürüyor"][..]),
    };
    let text = before.iter().find_map(|sign| text.strip_prefix(sign)).unwrap_or(text);
    after.iter().find_map(|sign| text.strip_suffix(sign)).unwrap_or(text)
}

/// Something the user should know: is it urgent, who or what, and what about it. `brief`: the same where there is less room.
#[derive(Default)]
pub struct Notice {
    pub urgent: bool,
    pub what: String,
    pub text: String,
    pub brief: String,
}

impl Notice {
    /// What about it, in so many columns if it can be said in them.
    pub fn in_columns(&self, room: i32) -> &str {
        if self.brief.is_empty() || cells(&self.text) as i32 <= room { &self.text } else { &self.brief }
    }
}

fn notice(urgent: bool, what: String, text: String) -> Notice {
    Notice { urgent, what, text, ..Notice::default() }
}

/// What the computers are short of: the notice, which computer as `at_machine` names it, and whether it is room on the disk or
/// memory.
pub fn short_of(view: &View) -> Vec<(Notice, String, bool)> {
    let mut out = vec![];
    for (s, place) in view.computers() {
        let mut tell = |disk, what: &str, text| out.push((notice(true, what.to_owned() + &place, text), place.clone(), disk));
        if s.mem_free.is_some_and(|free| free < 15) {
            tell(false, tx("Memory is low"), tx("Close an app or stop an agent").into());
        }
        if s.disk_free < (s.disk_total / 10.0).min(30.0) {
            tell(true, tx("Disk space is low"), tf!("%.0f GB left", s.disk_free));
        }
    }
    out
}

/// The notices that are about no single agent, so no row of the list tells them.
pub fn alarms(view: &View) -> Vec<Notice> {
    let mut out: Vec<Notice> = short_of(view).into_iter().map(|(notice, ..)| notice).collect();
    for p in &view.now.limits {
        for t in together(p).iter().filter(|t| t.used >= 90.0) {
            let tier = if t.tier.is_empty() { String::new() } else { format!(" {}", titled(&t.tier)) };
            let left = if t.resets != 0.0 { lasted(((t.resets - clock::now()) as i64).max(60)) } else { "?".into() };
            out.push(notice(
                true,
                tf!("%s limit nearly reached", format!("{}{tier} {}", p.name, span(t.key))),
                tf!("%s used, next reset in %s", percent(t.used), left),
            ));
        }
    }
    for (s, place) in view.computers() {
        if let Some((path, names)) = s.shared.first() {
            // Each agent's details have all of its own.
            let more = if s.shared.len() > 1 { tf!(", +%d more", s.shared.len() - 1) } else { String::new() };
            let text = tf!("%s, changed by %s", base_name(path), names.join(tx(" and "))) + &more;
            let brief = tf!("%s, by %d agents", base_name(path), names.len()) + &more;
            out.push(Notice { brief, ..notice(false, tx("Same file").to_owned() + &place, text) });
        }
        for name in &s.mute {
            let help = match name.as_str() {
                "Paseo" => tx("Its paseo command is not on your PATH"),
                "Claude Code" => tx("Is claude on your PATH? If so, updating it may help"),
                "OpenCode" => tx("whodo needs version 2 and its shared server"),
                "macOS" | "Linux" => tx("whodo cannot see which programs run here"),
                _ => tx("Updating it may help"),
            };
            out.push(notice(false, tf!("%s does not tell its state", name) + &place, help.into()));
        }
        match s.off {
            Off::No => {}
            Off::Broken => {
                out.push(notice(false, tx("Paseo is not responding").to_owned() + &place, tx("This list may be out of date").into()))
            }
            _ => out.push(notice(false, tx("Paseo is not running").to_owned() + &place, tx("Only agents outside Paseo are listed").into())),
        }
    }
    out
}

/// Everything worth a word, most urgent first.
fn notices(view: &View) -> Vec<Notice> {
    let agents = || view.now.agents.iter();
    let tell = |urgent, a: &crate::model::Agent, text| notice(urgent, a.name.clone() + &a.at_machine(), text);
    let mut out: Vec<Notice> = agents()
        .filter(|a| a.group == Group::Needs)
        .map(|a| tell(true, a, if a.question.is_empty() { a.doing.clone() } else { format!("{}: {}", a.doing, a.question) }))
        .collect();
    out.extend(agents().filter(|a| a.failing).map(|a| tell(true, a, tx("Failing repeatedly").into())));
    let asks = |a: &crate::model::Agent| match (a.asks.as_str(), a.question.as_str()) {
        ("", "") => tx("May need you").to_owned(),
        ("", what) => format!("{}: {what}", tx("May need you")), // nobody knows whether it waits for that
        (question, _) => format!("{}: {question}", tx("Has a question")),
    };
    out.extend(agents().filter(|a| may_need(a)).map(|a| tell(false, a, asks(a))));
    out.extend(alarms(view));
    let loads = agents().map(|a| (a.cpu, a.name.clone() + &a.at_machine()));
    let loads = loads.chain(view.now.others.iter().map(|o| (o.cpu, o.name.clone() + &o.at_machine())));
    // The first of equals, so that two looks do not name two.
    if let Some((cpu, what)) = loads.reduce(|top, next| if next.0 > top.0 { next } else { top })
        && cpu >= 20.0
    {
        out.push(notice(false, what, tf!("Highest load: %.0f%%", cpu)));
    }
    out.extend(agents().filter(|a| a.stuck).map(|a| tell(false, a, tf!("Silent for %s, may be stuck", lasted(a.quiet)))));
    out
}

/// Why a computer cannot be seen, and until when it was: `not reachable, last seen 14:32`.
pub fn out_of_sight(m: &MachineLook) -> String {
    let brief = m.problem.as_ref().map_or(tx("Paseo is not responding"), Problem::brief);
    [Some(brief.to_owned()), last_seen(m)].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The same with what helps, and how many were there, in whole sentences.
pub fn whole_story(m: &MachineLook) -> String {
    let (more, goes_on) = match &m.problem {
        Some(Problem::Barred(_, help)) => (format!("{help} ({})", tx("r tries again")), None),
        Some(Problem::Gone(_, why)) => (why.clone(), Some(tx("whodo goes on trying").to_owned())),
        _ => (String::new(), None),
    };
    let there = was_there(m).map(|(_, text)| capital(&text));
    let all = [Some(out_of_sight(m)), there, goes_on, Some(more).filter(|more| !more.is_empty())];
    all.into_iter().flatten().collect::<Vec<_>>().join(". ")
}

/// Until when a computer was seen that cannot be seen now.
pub fn last_seen(m: &MachineLook) -> Option<String> {
    let seen = m.seen.filter(|_| m.is_unseen())?;
    let is_today = clock::midnight(clock::now() as i64) as f64 <= seen;
    Some(if is_today { tf!("last seen %s", clock::hour_minute(seen as i64)) } else { tf!("seen %s", ago((clock::now() - seen) as i64)) })
}

/// Who was there when it was seen last: whether one needed the user, and how many needed him or else were at work.
pub fn was_there(m: &MachineLook) -> Option<(bool, String)> {
    let agents = || m.then.iter().flat_map(|then| &then.agents);
    let needs = agents().filter(|a| a.group == Group::Needs && !a.closed).count();
    let works = agents().filter(|a| matches!(a.group, Group::Working | Group::Waiting)).count();
    match (needs, works) {
        (0, 0) => None,
        (0, works) => Some((false, tf!("%d at work then", works))),
        (1, _) => Some((true, tf!("%d needed you then", 1))),
        (needs, _) => Some((true, tf!("%d needed you then", needs))),
    }
}

/// What a notification is about: the machine, who or what there, and what about it.
pub type Matter = (String, String, String);

/// A name for where no screen of whodo's shows it, such as a notification: nothing hidden in it, and no longer than a name.
pub fn plainly(name: &str) -> String {
    clip(&visible(&crate::text::steady(name)).replace('\n', " "), 80).into_owned()
}

/// What a notification says: who or what it is about, and what about it.
pub type Notification = (String, String);

/// All that deserves a notification, whoever needs the user first. It says who and why, but not the command an agent asks for: a
/// locked screen may show it. The first part stays the same while the matter does, so it is told once.
pub fn news(view: &View) -> Vec<(Matter, Notification)> {
    let agents = || view.now.agents.iter();
    let name = |a: &crate::model::Agent| plainly(a.title()) + &a.at_machine();
    let matter = |a: &crate::model::Agent, what: &str| (a.machine.clone().unwrap_or_default(), a.full.clone(), what.to_owned());
    let needs = agents().filter(|a| a.group == Group::Needs && !a.closed); // that was told before
    let doing = |a: &crate::model::Agent| visible(&a.doing).replace('\n', " ");
    let mut out: Vec<_> = needs.map(|a| (matter(a, &a.doing), (name(a), doing(a)))).collect();
    let failing = agents().filter(|a| a.failing);
    out.extend(failing.map(|a| (matter(a, "failing"), (name(a), tx("Failing repeatedly").into()))));
    out.extend(alarms(view).into_iter().filter(|n| n.urgent).map(|n| {
        let there = view.machines.iter().map(|m| &m.name).filter(|name| n.what.ends_with(&format!(" · {name}")));
        ((there.max_by_key(|name| name.len()).cloned().unwrap_or_default(), n.what.clone(), String::new()), (n.what, n.text))
    }));
    out
}

/// Before the first agent.
pub fn no_agents() -> &'static str {
    tx(
        "No agents yet. Start Claude Code, Codex, OpenCode or omp in any terminal, or an agent in Paseo. They show up here after their first message.",
    )
}

/// Whether one may need the user: it ended with a question that nobody has read, even if a job of its own goes on, or nobody can tell
/// for sure.
fn may_need(a: &Agent) -> bool {
    crate::screen::Screen::may_need(a) || a.group != Group::Needs && !a.asks.is_empty() && a.is_unseen() && a.asked_ago() < 3600
}

/// The list for a pipe, one line per agent.
pub fn plain(view: &View) -> String {
    let mut notes = notices(view);
    // Whose agents are missing here.
    let unseen = view.machines.iter().filter(|m| m.is_unseen());
    notes.extend(unseen.map(|m| notice(false, m.name.clone(), out_of_sight(m))));
    let mut lines: Vec<String> =
        notes.iter().map(|n| format!("{}: {}: {}", if n.urgent { tx("URGENT") } else { tx("Note") }, n.what, n.text)).collect();
    let label_of = |a: &Agent| match a.group {
        Group::Needs => tx("NEEDS YOU"),
        _ if may_need(a) => tx("MAY NEED YOU"),
        Group::Working => tx("WORKING"),
        Group::Waiting => tx("WAITING"),
        Group::Idle => tx("IDLE"),
    };
    let labels = [tx("NEEDS YOU"), tx("MAY NEED YOU"), tx("WORKING"), tx("WAITING"), tx("IDLE")];
    // Columns as wide as what stands in them, in cells: not every sign takes one.
    let filled = |text: &str, width: usize| text.to_owned() + &" ".repeat(width.saturating_sub(cells(text)));
    let everybody = || view.now.agents.iter();
    let name_of = |a: &Agent| visible(&crate::text::steady(&(a.name.clone() + &a.at_machine()))).replace('\n', " ");
    let widest = |of: &dyn Fn(&Agent) -> String, most: usize| everybody().map(|a| cells(&of(a))).max().unwrap_or(0).min(most);
    let label_w = everybody().map(|a| cells(label_of(a))).max().unwrap_or(0);
    let (projects, names) = (widest(&|a| a.project.clone(), 24), widest(&name_of, 48));
    let doing = widest(&|a| a.doing.clone(), 44);
    for label in labels {
        let mut agents: Vec<_> = everybody().filter(|a| label_of(a) == label).collect();
        agents.sort_by_key(|a| (&a.project, &a.name));
        for a in agents {
            // What a number is stands beside it: some hear this, and have no column to look up at.
            let (load, memory) = (format!("{} {:>4}", tx("CPU"), percent(a.cpu)), crate::lang::gigabytes(a.mem));
            let cost = if a.priced { money(a.usd) } else { String::new() };
            let texts = [filled(label, label_w), filled(&a.project, projects), filled(&name_of(a), names), filled(&a.doing, doing)];
            lines.push(format!("{}  {load}  {memory:>7}  {cost}", texts.join("  ")).trim_end().to_owned());
        }
    }
    if view.now.agents.is_empty() {
        lines.push(no_agents().into());
    }
    // Names must not steer the terminal.
    lines.iter().map(|line| visible(&line.replace('\n', " "))).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::Kind;
    use crate::logs::tests::{event, message, read, said, started, task};
    use serde_json::{Value, json};

    /// Names for other programs: a picture that terminals draw in different widths is no secret that has to be spelled out.
    #[test]
    fn names_are_plain() {
        for (name, expected) in
            [("🖥️ Studio", "Studio"), ("🎉 done", "🎉 done"), ("a\u{202e}b\nc", "a\\u202eb c"), ("a\x1b[2J", "a\\x1b[2J")]
        {
            assert_eq!(plainly(name), expected);
        }
    }

    /// Whoever reads the list hears of every question, and of none that is not known to be one.
    #[test]
    fn the_plain_list_names_who_may_need_the_user() {
        crate::lang::set(crate::lang::Lang::En);
        let mut view = crate::demo::view(false, &Default::default());
        let at = view.now.agents.iter().position(|a| !a.asks.is_empty()).unwrap();
        for (group, doing) in
            [(Group::Idle, "Done"), (Group::Waiting, "Waiting for its background job"), (Group::Working, "Its subagent is working")]
        {
            (view.now.agents[at].group, view.now.agents[at].doing) = (group, doing.into());
            let text = plain(&view);
            assert!(
                text.contains("\nNote: Tax rules for 2027: Has a question: Should a split") && text.contains("\nMAY NEED YOU  "),
                "{text}"
            );
        }
        let a = &mut view.now.agents[at];
        a.asks.clear();
        (a.group, a.doing) = (Group::Waiting, tx("State unknown").into());
        let text = plain(&view);
        assert!(text.contains("\nNote: Tax rules for 2027: May need you\n") && !text.contains("Has a question"), "{text}");
        view.now.agents[at].question = "git push".into();
        assert!(plain(&view).contains("\nNote: Tax rules for 2027: May need you: git push\n"));
    }

    fn state(records: &[Value], change: impl FnOnce(&mut Facts)) -> (Group, String, bool) {
        crate::lang::set(crate::lang::Lang::En);
        let s = read(Kind::Omp, records);
        let quiet = clock::seconds_since(s.when.as_deref());
        let mut facts = Facts {
            told: None,
            silent: false,
            status: "running",
            attention: None,
            session: Some(&s),
            tools: &[],
            cpu: 0.0,
            quiet,
            queue: None,
            awaits: 0,
            subagents: 0,
            busy: false,
            resumes: false,
            left: 0,
        };
        change(&mut facts);
        doing(&facts)
    }

    fn is(found: (Group, String, bool), group: Group, text: &str, stuck: bool) {
        assert_eq!(found, (group, text.to_owned(), stuck));
    }

    #[test]
    fn needs_the_user() {
        let mut asks = vec![
            task(),
            said(9, "toolUse", "x"),
            started("a", "bash", 5, json!({"command": "git push"})),
            event("tool_approval_requested", 5, json!({"toolCallId": "a"})),
        ];
        is(state(&asks, |_| {}), Group::Needs, "Needs your permission", false);
        asks.push(event("tool_approval_resolved", 1, json!({"toolCallId": "a"})));
        is(state(&asks, |_| {}), Group::Working, "Saving its changes", false);
        is(
            state(&[task(), said(9, "toolUse", "x"), started("a", "ask", 5, json!({}))], |_| {}),
            Group::Needs,
            "Asking you a question",
            false,
        );
        is(state(&[task()], |f| (f.status, f.attention) = ("idle", Some("error"))), Group::Needs, "Failed and stopped", false);
    }

    #[test]
    fn waiting_is_told_from_stuck() {
        let result = |ago| message("toolResult", ago, json!({"toolCallId": "a", "isError": false}));
        let long = [task(), said(1500, "toolUse", "x"), started("a", "bash", 1500, json!({"command": "make all"}))];
        is(state(&long, |_| {}), Group::Working, "Running a command (25 min)", false);
        let waits = [task(), said(2400, "toolUse", "x"), started("a", "wait", 2400, json!({}))];
        is(state(&waits, |f| f.busy = true), Group::Waiting, "Waiting for its background job", false);
        is(state(&waits, |f| f.subagents = 1), Group::Working, "Its subagent is working", false);
        is(state(&waits, |f| f.subagents = 3), Group::Working, "Its 3 subagents are working", false);
        is(state(&waits, |_| {}), Group::Waiting, "Waiting for an update (40 min)", true);
        is(state(&[task(), said(360, "stop", "x")], |_| {}), Group::Waiting, "Stopped, no jobs running (6 min)", true);
        assert!(!state(&[task(), said(20, "stop", "x")], |_| {}).2);
        // What runs below it tells what a command does, but nothing about the model.
        is(state(&long, |f| f.tools = &["Tests"]), Group::Working, "Running tests (25 min)", false);
        is(state(&[task(), said(9, "toolUse", "x"), result(5)], |f| f.tools = &["Tests"]), Group::Working, "Thinking", false);
        // Paseo knows that it waits for others, whatever its status is.
        is(state(&[task(), said(360, "stop", "x")], |f| f.awaits = 1), Group::Waiting, "Waiting for 1 agent or job", false);
        let finished = |f: &mut Facts| (f.status, f.attention, f.awaits) = ("idle", Some("finished"), 3);
        is(state(&[task(), said(360, "stop", "x")], finished), Group::Waiting, "Waiting for 3 agents or jobs", false);
        let read = |ago| [task(), said(ago + 20, "toolUse", "x"), started("a", "read", ago + 10, json!({})), result(ago)];
        is(state(&read(700), |_| {}), Group::Waiting, "No response from the model (11 min)", true);
        is(state(&read(9), |_| {}), Group::Working, "Thinking", false);
        is(
            state(&[task()], |f| f.queue = Some(("Waiting to run tests".into(), 90))),
            Group::Waiting,
            "Waiting to run tests (1 min)",
            false,
        );
        is(state(&[task()], |f| (f.session, f.quiet) = (None, 0)), Group::Working, "Working, details unavailable", false);
    }

    #[test]
    fn passwords_stay_out() {
        for (command, shown) in [
            ("curl -H 'Authorization: Bearer abc123def456' x", "curl -H 'Authorization: Bearer •••' x"),
            ("API_KEY=abcdef123 run", "API_KEY=••• run"),
            ("gh auth ghp_abcdefghijklmnop123", "gh auth •••"),
            ("psql postgres://admin:pa55@db/shop", "psql postgres://admin:•••@db/shop"),
            ("curl -u me:pa55 https://x.dev", "curl -u me:••• https://x.dev"),
            ("STRIPE=sk_live_abcdef1234567 npm start", "STRIPE=••• npm start"),
            ("send eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.x", "send •••"),
            ("open http://localhost:3000/a@b and git@github.com:me/x", "open http://localhost:3000/a@b and git@github.com:me/x"),
            ("docker run -u 1000:1000 x", "docker run -u 1000:1000 x"),
            ("TOKEN=$TOKEN run", "TOKEN=$TOKEN run"),
            ("npm test tokenizer", "npm test tokenizer"),
            // However it is called.
            (
                "curl -H 'Authorization: ApiKey abcdef123' -H 'authorization: token abcdef123' x",
                "curl -H 'Authorization: ApiKey •••' -H 'authorization: token •••' x",
            ),
            ("AWS_SECRET_KEY=abcdef123 DB_PASS=abcdef123 MYSQL_PWD=abcdef123 run", "AWS_SECRET_KEY=••• DB_PASS=••• MYSQL_PWD=••• run"),
            ("cast send --private-key 0xabcdef123 --db-password abcdef123 x", "cast send --private-key ••• --db-password ••• x"),
            ("mysql -u root -ppa55 shop; sshpass -p pa55 ssh me@db", "mysql -u root -p••• shop; sshpass -p ••• ssh me@db"),
            ("sshpass -p pa55 ssh -p 2222 me@db; mysql -ppa55 -P3307", "sshpass -p ••• ssh -p 2222 me@db; mysql -p••• -P3307"),
            ("sshpass -p 'pa 55' ssh me@db; mysql -p\"pa 55\" shop", "sshpass -p ••• ssh me@db; mysql -p••• shop"),
            ("mysql -u root -p shop; mysql --port 3307 -P 3307 -p", "mysql -u root -p shop; mysql --port 3307 -P 3307 -p"),
            ("curl -u 'me:pa 55' -u \"me:pa55\" https://x.dev", "curl -u 'me:•••' -u \"me:•••\" https://x.dev"),
            ("AUTHORIZATION=abcdef123456 python3 report.py", "AUTHORIZATION=••• python3 report.py"),
            ("HEADERS=\"Authorization=Api-Token abcdef123456\" x", "HEADERS=\"Authorization=Api-Token •••\" x"),
            ("HEADERS=\"Authorization=GenieKey abcdef123456\" x", "HEADERS=\"Authorization=GenieKey •••\" x"),
            ("HEADERS=\"Authorization=SharedKeyLite abcdef123456\" x", "HEADERS=\"Authorization=•••\" x"),
            ("HEADERS='X-One=1,Authorization=SharedKey abcdef123456' x", "HEADERS='X-One=1,Authorization=•••' x"),
            ("AUTHORIZATION=my-secret-token python3 report.py", "AUTHORIZATION=••• python3 report.py"),
            ("AUTHORIZATION=dev-api-key ./deploy.sh", "AUTHORIZATION=••• ./deploy.sh"),
            ("curl -H 'Authorization: abcdef123456' x", "curl -H 'Authorization: •••' x"),
            ("curl -H 'Authorization: SharedKeyLite abcdef123456' x", "curl -H 'Authorization: •••' x"),
            ("docker login -u me -p pa55 && docker run -p 80:80 x", "docker login -u me -p ••• && docker run -p 80:80 x"),
            ("git clone https://abcdef1234567890abcd@git.dev/x", "git clone https://•••@git.dev/x"),
            (
                "PWD=/w/shop SORT_KEYS=created make --key-file a.pem; mkdir -p src/pages",
                "PWD=/w/shop SORT_KEYS=created make --key-file a.pem; mkdir -p src/pages",
            ),
            // As it stands in what agents write.
            ("UPDATE users SET `password` = 'example123'", "UPDATE users SET `password` = '•••'"),
            ("**API_KEY**: abcdef123 and **token:** `abcdef123`", "**API_KEY**: ••• and **token:** `•••"),
            ("the **token** is in the vault", "the **token** is in the vault"),
            ("PASSWORD=\"\" API_KEY=\"abcdef123\" run", "PASSWORD=\"\" API_KEY=\"•••\" run"),
            ("password: `54321` is weak, use `x`", "password: `••• is weak, use `x`"),
            ("Authorization: Bearer `abcdef123` x", "Authorization: ••• `•••` x"),
            ("Authorization: Basic `abcdef123` x", "Authorization: Basic `•••` x"),
            ("a bearer 'abcdef123' and --token `abcdef123` x", "a bearer '•••' and --token `•••` x"),
            ("run --password \"\" --api-key \"abcdef123\" x", "run --password \"\" --api-key \"•••\" x"),
            // Everything between the quotes, also if the end was cut.
            ("run --token 'Bearer abcdef123' x", "run --token '•••' x"),
            ("run --secret \"password: abcdef123\" x", "run --secret \"•••\" x"),
            ("run --password basic --api-key abcdef123 x", "run --password basic --api-key ••• x"),
            ("PASSWORD='correct horse batt", "PASSWORD='•••"),
            ("gpg --passphrase abcdef123 x; PASSPHRASE=abcdef123 x", "gpg --passphrase ••• x; PASSPHRASE=••• x"),
            ("TOKEN=\"$TOKEN\" SECRET='abc' run 'the tests'", "TOKEN=\"$TOKEN\" SECRET='abc' run 'the tests'"),
            // A quote that ends one.
            ("Set `API_KEY=`, then `token:` and run it", "Set `API_KEY=`, then `token:` and run it"),
            ("grep 'TOKEN=' .env || TOKEN='abcdef123' x", "grep 'TOKEN=' .env || TOKEN='•••' x"),
            ("grep 'TOKEN='.env; TOKEN='abcdef123' x", "grep 'TOKEN='.env; TOKEN='•••' x"),
        ] {
            assert_eq!(discreet(command), shown);
        }
        for secret in
            ["--password hunter22", "--token=hunter22", "--password 'hunter22'", "--token 'Bearer hunter22'", "--private-key hunter22"]
        {
            assert_eq!(job_name(&format!("deploy {secret} web")), "deploy web");
        }
    }

    #[test]
    fn shell_commands() {
        for (command, expected) in [
            ("cd /w && pnpm test cart", "Running tests"),
            ("cargo build --release", "Building"),
            ("A=1 B=2 python3 report.py", "Running a script"),
            ("git status | head", "Reading code and logs"),
            ("export X=1; ls", "Reading code and logs"),
            ("cat > a.txt << E\npytest\nE", "Preparing files"),
            ("frobnicate", "Running a command"),
            ("", "Running a command"),
            ("docker compose -f a.yml build web", "Building"),
            ("docker build -t shop .", "Building"),
            ("docker logs -f build-worker", "Using Docker"),
            ("docker ps && echo build", "Using Docker"),
            ("open -g -a Docker; until docker info; do sleep 2; done", "Using Docker"),
            ("docker compose up -d db && pnpm test", "Running tests"), // what it is for
        ] {
            assert_eq!(purpose(command), expected, "{command}");
        }
        assert_eq!(action("mcp__shop__list", ""), "Using a tool: list");
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn what_runs_in_a_container_is_docker_s() {
        let one = |ppid, args: &str| Proc { ppid, args: args.into(), ..Proc::default() };
        let shim = "/usr/bin/containerd-shim-runc-v2 -namespace moby -id 1ca2 -address /run/containerd/containerd.sock";
        let procs: Procs = [
            (1, one(0, "/sbin/init")),
            (2, one(1, shim)),
            (3, one(2, "postgres")),
            (4, one(3, "postgres: writer")),
            (5, one(1, "rg containerd-shim -namespace moby x")),
            (6, one(1, &shim.replace("moby", "k8s.io"))),
            (7, one(6, "nginx")),
        ]
        .into();
        let names: Vec<String> = procs.values().map(|p| other_name(p, &procs)).collect();
        assert_eq!(names, ["init", "Docker", "Docker", "Docker", "rg", "containerd-shim-runc-v2", "nginx"]);
    }

    #[test]
    fn processes_and_names() {
        for (args, is_helper) in [
            ("/bin/bash -c x", true),
            ("[true] <defunct>", true), // on Linux
            ("<defunct>", true),        // on a Mac
            ("omp __omp_worker_daemon", true),
            ("python3", true),
            ("python3 report.py", false),
            ("node server.js", false),
            ("/x/@opencode/cli/bin/opencode.exe serve --service", true), // as npm calls it on every system
            ("opencode-pty daemon", true),
        ] {
            assert_eq!(helper(args), is_helper, "{args}");
        }
        assert_eq!(tool_name("xcodebuildmcp daemon"), None);
        assert_eq!(tool_name("/usr/bin/xcodebuild -scheme A"), Some("iOS build"));
        assert_eq!(tool_name("node --test a.js"), Some("Tests"));
        assert_eq!(title("Shop · Fix the cart", "project-shop"), ("Shop".into(), "Fix the cart".into()));
        assert_eq!(title(&"x".repeat(60), "shop-app"), ("Shop".into(), "Untitled session".into()));
        for path in [
            "/Users/dev/ClientA",
            "/Users/dev/ClientA/",
            "~/private/ClientA",
            "dev/ClientA",
            r"C:\Users\dev\ClientA",
            r"\\box\dev\ClientA",
            "me@box:~/private/ClientA",
        ] {
            assert_eq!(title("Fix it", path), ("ClientA".into(), "Fix it".into()));
            assert_eq!(title(&format!("{path} · Fix it"), path), ("ClientA".into(), "Fix it".into()));
        }
        assert_eq!(split_time("Waiting (52 min)"), ("Waiting", "52 min"));
        let name = |args: &str| other_name(&Proc { args: args.into(), ..Proc::default() }, &Procs::new());
        assert_eq!((name("/Applications/A b.app/x").as_str(), name("nginx: worker").as_str()), ("A b (app)", "nginx"));
        assert_eq!(name("/x/opencode.exe serve --service"), "OpenCode (all sessions)");
        // What a program was given is no name of it.
        assert_eq!(name("open /Applications/token=private123.app/Contents/file"), "open");
        assert_eq!((name("[kworker/0:1]").as_str(), name("(true)").as_str()), ("Linux kernel", "true"));
    }
}
