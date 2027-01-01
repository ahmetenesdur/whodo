//! What a session is doing now, from the end of its log. omp.rs, claude.rs and codex.rs know the three kinds of logs; what
//! opencode.rs knows comes from a server.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::sync::LazyLock;
use std::time::SystemTime;

use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{LINE_LIMIT, Reader, TAIL, claude, codex, omp, tail_start};
use crate::clock;
use crate::docker::{Named, named};
use crate::json::{self, list, str_of};
use crate::lang::tx;
use crate::model::{Provider, Step};
use crate::text::{first, joined};
use crate::words::discreet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Omp,
    Claude,
    Codex,
    OpenCode,
}

impl Kind {
    /// The program's name, as it is started.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Omp => "omp",
            Kind::Claude => "claude",
            Kind::Codex => "codex",
            Kind::OpenCode => "opencode",
        }
    }
}

/// A whole shell command, and when it was called.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command {
    pub text: String,
    /// What else omp was told, in lines below it: its question leaves that out.
    pub more: String,
    /// All of the call, as JSON, where that can be sent back with an answer.
    pub input: String,
    pub at: Option<String>,
}

#[derive(Debug, Default)]
pub struct Session {
    pub kind: Kind,
    /// The user's first words, and the latest.
    pub task: String,
    pub asked: String,
    /// The agent's latest words.
    pub note: String,
    /// The question that it has ended with, and when it asked that: then it may have gone on by itself, and nobody has answered.
    pub asks: String,
    pub asks_at: Option<String>,
    /// The same, also while it goes on.
    pub(super) open: Option<(String, Option<String>)>,
    pub title: String,
    pub cwd: String,
    /// Codex: another session started this one, and which.
    pub child: bool,
    pub parent: String,
    pub model: String,
    /// Who runs the model, if the log tells: a subscription or something else.
    pub provider: String,
    pub thinking: String,
    /// When something was written last.
    pub when: Option<String>,
    pub context: i64,
    pub steps: VecDeque<Step>,
    failed: VecDeque<bool>,
    /// Tool calls without a result yet.
    pub running: IndexMap<String, Step>,
    pub turn_over: bool,
    /// It was broken off, not ended by the agent.
    pub stopped: bool,
    /// When it was over. What is written later, like a new title, is no work.
    pub ended: Option<String>,
    /// The shell commands among them, complete.
    pub commands: IndexMap<String, Command>,
    /// omp: the questions among them.
    pub questions: IndexMap<String, String>,
    /// Tool calls that wait for the user's permission.
    pub approvals: IndexSet<String>,
    /// Codex: calls that do nothing but ask the user for one and then run. Its log does not tell when it was given.
    pub escalated: IndexSet<String>,
    /// Codex: calls of other tools that the user may have to allow first.
    pub gated: IndexSet<String>,
    /// (done, all, the one in work) of its to-do list, and what of that is not done.
    pub plan: Option<(i64, i64, String)>,
    pub undone: Vec<String>,
    /// Whether it has done something about that list since the user wrote to it last. What was left before that is no news.
    pub on_list: bool,
    /// When that was.
    pub wrote: Option<String>,
    /// omp: its own jobs in the background, and whether it goes on by itself once they end: not with a server that it has started.
    pub jobs: IndexMap<String, bool>,
    /// Claude Code: when the folder with that list was changed.
    pub(super) listed: Option<SystemTime>,
    /// Codex: tool call -> the plan that it brings, if that is accepted.
    pub(super) planning: IndexMap<String, Value>,
    /// File -> when it was changed; tool call -> the files it is about to change.
    pub edits: IndexMap<String, Option<String>>,
    pub(super) touching: IndexMap<String, Vec<String>>,
    /// Where the log itself tells them.
    pub usd: Option<f64>,
    pub limits: Vec<Provider>,
    pub limits_at: Option<String>,
    /// omp: it shows a plan and waits for what the user says to it.
    pub planned: bool,
    /// Why the model's last answer failed.
    pub error: String,
    /// Codex: this log lists what was done as items.
    pub(super) itemized: bool,
    /// Codex: this turn is known to ask the user for permissions, not a model.
    pub(super) asks_user: bool,
    /// Codex: this turn runs everything without a permission.
    pub never_asks: bool,
    /// Whether it may stop to ask for a permission, if the log tells its mode.
    pub may_ask: Option<bool>,
    /// omp: its user has left it.
    pub closed: bool,
    /// What its commands and edits name in /tmp, the latest last.
    pub in_tmp: IndexSet<String>,
    /// The names that it gave to containers of Docker, the latest last, and those in commands that still run: call -> names
    /// with their images, and when it began.
    pub containers: VecDeque<Named>,
    pub(super) naming: IndexMap<String, (Vec<(String, String)>, f64)>,
    tail: Option<u64>,
}

impl Session {
    pub fn new(kind: Kind) -> Session {
        Session { kind, ..Session::default() }
    }

    #[cfg(test)]
    pub fn with_tail(kind: Kind, tail: u64) -> Session {
        Session { kind, tail: Some(tail), ..Session::default() }
    }

    /// Whether most of its latest attempts failed.
    pub fn failing(&self) -> bool {
        self.failed.iter().filter(|failed| **failed).count() >= 3
    }

    /// Keep a path if it is in /tmp and can be one.
    pub(super) fn keep_path(&mut self, path: &str) {
        const LONGEST: usize = 1024;
        if path.len() > LONGEST || !["/tmp/", "/private/tmp/"].iter().any(|tmp| path.starts_with(tmp)) {
            return;
        }
        self.in_tmp.shift_remove(path);
        self.in_tmp.insert(path.to_owned());
        if self.in_tmp.len() > 40 {
            self.in_tmp.shift_remove_index(0);
        }
    }

    /// The same for each path in a command. A step tells less than the whole command.
    pub(super) fn keep_paths(&mut self, command: &str) {
        static PATH: LazyLock<Regex> = LazyLock::new(|| {
            // Between quotes stands a path with spaces, or what a shell is to run.
            let shell = r"(\b(?:ba|da|fi|k|z)?sh\s+(?:-\S+\s+)*-[a-z]*c\s+)?";
            let quoted = r#"(?:'(/[^'\n]* [^'\n]*)'|"(/[^"\n]* [^"\n]*)")"#;
            Regex::new(&format!(r#"{shell}{quoted}|(?:^|[\s=:'"(])((?:/private)?/tmp/(?:[\w.@+/-]|\\ )+)"#)).unwrap()
        });
        for found in PATH.captures_iter(command) {
            match found.get(2).or(found.get(3)) {
                Some(script) if found.get(1).is_some() => self.keep_paths(script.as_str()),
                Some(path) => self.keep_path(path.as_str()),
                None => self.keep_path(&found[4].replace("\\ ", " ")),
            }
        }
    }

    pub(super) fn step(&mut self, step: Step) {
        if self.steps.len() == 60 {
            self.steps.pop_front();
        }
        self.steps.push_back(step);
    }

    pub(super) fn attempt(&mut self, failed: bool) {
        if self.failed.len() == 5 {
            self.failed.pop_front();
        }
        self.failed.push_back(failed);
    }

    /// A step as it is shown: on one line, not too long, without passwords.
    pub(super) fn step_of(at: Option<String>, tool: &str, detail: &str) -> Step {
        (at, tool.into(), discreet(first(&joined(detail), 400)).into_owned())
    }

    pub(super) fn hear(&mut self, d: &Value) {
        match self.kind {
            Kind::Omp => omp::add(self, d),
            Kind::Claude => claude::add(self, d),
            Kind::Codex => codex::add(self, d),
            Kind::OpenCode => {}
        }
    }

    /// A shell command begins; it may give names to containers.
    pub(super) fn begins(&mut self, call: &str, command: &str) {
        let names = named(command);
        if !names.is_empty() {
            if self.naming.len() == 100 {
                self.naming.shift_remove_index(0);
            }
            self.naming.insert(call.into(), (names, self.now()));
        }
    }

    /// It has ended, or goes on in the background. Even if it failed, that may have been after it had started them.
    pub(super) fn ran(&mut self, call: &str, goes_on: bool) {
        if let Some((names, from)) = self.naming.shift_remove(call) {
            self.gave(names, from, goes_on);
        }
    }

    /// `from`: when the command began, in Unix seconds.
    pub(super) fn gave(&mut self, names: Vec<(String, String)>, from: f64, goes_on: bool) {
        let until = self.now() + if goes_on { BACKGROUND } else { 0.0 };
        for (name, image) in names {
            if self.containers.len() == 500 {
                self.containers.pop_front();
            }
            self.containers.push_back(Named { name, image, from, until });
        }
    }

    /// The time of the latest record, in Unix seconds.
    pub(super) fn now(&self) -> f64 {
        self.when.as_deref().map_or(0.0, |at| clock::moment(at) as f64)
    }

    /// A tool call went well: the files it was about are changed now.
    pub(super) fn changed(&mut self, call: &str) {
        for path in self.touching.shift_remove(call).unwrap_or_default() {
            self.edited(&path);
        }
    }

    pub(super) fn edited(&mut self, path: &str) {
        let path = match path.strip_prefix("~/") {
            Some(rest) => crate::paths::HOME.join(rest),
            None => Path::new(&self.cwd).join(path),
        };
        let path = path.to_string_lossy().into_owned();
        self.keep_path(&path);
        self.edits.insert(path, self.when.clone());
    }

    /// Its to-do list is this one now. What was given up does not count, and `blocked` is what omp once called a task that waits.
    pub(super) fn plans<'a>(&mut self, tasks: impl IntoIterator<Item = &'a Value>) {
        let (mut done, mut now) = (0, "");
        self.on_list = true;
        self.undone.clear();
        for task in tasks {
            let status = str_of(task, "status");
            match status {
                "completed" | "done" => done += 1,
                "in_progress" | "pending" | "blocked" => {
                    let name = ["content", "step", "subject"].map(|key| str_of(task, key)).into_iter().find(|name| !name.is_empty());
                    let name = name.unwrap_or_default();
                    now = if now.is_empty() && status == "in_progress" { name } else { now };
                    self.undone.push(name.into());
                }
                _ => {}
            }
        }
        let all = done + self.undone.len() as i64;
        self.plan = (all > 0).then(|| (done, all, now.into()));
    }

    /// The latest record ends the turn, or goes on with it.
    pub(super) fn turn(&mut self, over: bool) {
        (self.turn_over, self.stopped) = (over, false);
        self.ended = self.when.clone().filter(|_| over);
        (self.asks, self.asks_at) = Default::default();
    }

    /// Its program is gone: what was going on has ended in the middle.
    pub fn cut_off(&mut self) {
        self.running.clear();
        self.approvals.clear();
        self.escalated.clear();
        self.gated.clear();
        self.turn(true);
        self.error = tx("Its program ended in the middle of the work").into();
    }

    /// If that is so, its program goes on with it by itself.
    pub fn goes_on(&mut self) {
        if self.error == tx("Its program ended in the middle of the work") {
            self.turn(false);
            self.error.clear();
        }
    }

    /// Its reply ends the turn, with this question or with none: then the last one is still open.
    pub(super) fn ends_with(&mut self, question: String) {
        if !question.is_empty() {
            self.open = Some((question, self.when.clone()));
        }
        (self.asks, self.asks_at) = self.open.clone().unwrap_or_default();
    }

    /// The user has broken it off, so he was there and knows what it has asked.
    pub(super) fn broken_off(&mut self) {
        (self.stopped, self.open) = (true, None);
    }

    /// This call of a tool is over, `well` or not. Whoever has answered a question there knows what was asked before.
    pub(super) fn is_over(&mut self, call: &str, well: bool) {
        if self.running.shift_remove(call).is_some_and(|(_, tool, _)| tool == "ask" && well) {
            self.open = None;
        }
    }

    /// This was written to it, `by_user` or by another agent or program.
    pub(super) fn told(&mut self, text: String, by_user: bool) {
        if by_user {
            (self.on_list, self.wrote) = (false, self.when.clone());
        }
        if by_user || !text.is_empty() {
            self.open = None; // a picture is an answer, too
        }
        if !text.is_empty() {
            self.asked = text;
            self.failed.clear(); // whoever writes knows about these
        }
        if self.task.is_empty() {
            self.task.clone_from(&self.asked); // whodo may have known the session before its first message
        }
    }

    fn opening(&mut self, line: &[u8]) -> Option<String> {
        match self.kind {
            Kind::Omp => omp::opening(self, line),
            Kind::Claude => claude::opening(self, line),
            Kind::Codex => codex::opening(self, line),
            Kind::OpenCode => None,
        }
    }
}

impl Reader for Session {
    fn reset(&mut self, path: &Path, size: u64) -> io::Result<u64> {
        *self = Session { kind: self.kind, tail: self.tail, ..Session::default() };
        let mut file = BufReader::new(File::open(path)?);
        let (mut line, mut read) = (vec![], 0);
        // The user's first words, and until then what the log says about the session itself.
        while self.task.is_empty() {
            line.clear();
            read += file.by_ref().take(LINE_LIMIT).read_until(b'\n', &mut line)? as u64;
            if line.is_empty() || read > LINE_LIMIT {
                break;
            }
            self.task = self.opening(&line).unwrap_or_default();
        }
        tail_start(&mut file.into_inner(), size, self.tail.unwrap_or(TAIL))
    }

    fn add(&mut self, line: &[u8]) {
        if let Some(d) = json::parse(line).filter(Value::is_object) {
            self.hear(&d);
        }
    }
}

/// Seconds that a command in the background may take to start its container, for the image may have to be fetched first.
pub const BACKGROUND: f64 = 300.0;

/// Take over a text unless it is empty.
pub(super) fn keep(to: &mut String, text: impl Into<String>) {
    let text = text.into();
    if !text.is_empty() {
        *to = text;
    }
}

/// The last text of a message's content, on one line.
pub(super) fn words_of(content: &Value) -> String {
    said_in(content).map(|(_, words)| words).unwrap_or_default()
}

/// The same as it was written, and on one line.
fn said_in(content: &Value) -> Option<(&str, String)> {
    match content {
        Value::String(text) => Some((text, plain(text))),
        content => {
            let texts = list(content).filter(|c| c["type"] == "text").map(|c| str_of(c, "text"));
            texts.map(|text| (text, plain(text))).rfind(|(_, words)| !words.is_empty())
        }
    }
}

/// The question that the text of a message ends with.
pub(super) fn asked_in(content: &Value) -> String {
    said_in(content).map(|(text, _)| last_question(text)).unwrap_or_default()
}

/// The question that a reply leaves to the user, or nothing; of several the last one. It stands in the last lines, or right
/// before the list of choices at the end, or anywhere if its words turn to the user, as in `Shall I push it?` The agent asks
/// it itself: code, headings, tables and what it quotes ask nobody, nor does what it goes on to answer, as in
/// `Why? Because …` or `Did it help? Yes, …`.
pub(super) fn last_question(reply: &str) -> String {
    const LAST: usize = 280; // characters
    static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[-*+•]|\d+[.)])\s+").unwrap());
    static SENTENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:[^\d\s][.!…]|[?。！？؟])["”»’)*_]*\s+|[。！？]"#).unwrap());
    static SHORT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s(])(?:vs|e\.g|i\.e|cf|no|mr|mrs|ms|dr|st|örn|bkz)\.\s+$").unwrap());
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:and |but |so )?(?:what|why|how|when|where|who)\b").unwrap());
    static OURS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:i|me|my|we|us|our|you|your|should|shall)\b").unwrap());
    static ANSWER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:yes|yep|no|nope|not really|evet|hayır)(?:[,.:;!]|\s*[–—]|\s+-\s)").unwrap());
    // `Can you …?`, but not `What can you …?`; an offer of its own in any case. In the languages of whodo itself.
    static TO_USER: LazyLock<Regex> = LazyLock::new(|| {
        let english =
            r"(?:^|[:,;(–—][*_]* ?)(?:and |or |but |so |also |then )?(?:can|could|do|did|are|have|will|would|may|should) (?:i|we|you)\b";
        let offers = r"\b(?:should|shall) i\b|\bshall we\b|\bwant me\b|\byou (?:like|want|prefer)\b";
        let turkish = r"(?:[ae]y[ıi]m|[ae]l[ıi]m|s[ıiuü]n) m[ıiuü]\b|\bm[ıiuü](?:s[ıiuü]n(?:[ıiuü]z)?|y[ıiuü][mz])\b";
        Regex::new(&format!("(?i){english}|{offers}|{turkish}")).unwrap()
    });
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]*)\]\([^)\s]*\)").unwrap());
    // Paragraphs and items, each on one line, and whether it is an item.
    let mut blocks: Vec<(bool, String)> = vec![];
    let (mut code, mut goes_on) = (false, false);
    for line in reply.lines().map(str::trim) {
        let fence = ["```", "~~~"].into_iter().find(|fence| line.starts_with(fence));
        code ^= fence.is_some_and(|fence| !line[fence.len()..].contains(fence));
        let heading = line.starts_with('#') && line.trim_start_matches('#').starts_with(' ');
        if fence.is_some() || code || heading || line.is_empty() || line.starts_with(['|', '>']) {
            goes_on = false;
            continue;
        }
        let item = ITEM.find(line).map_or(0, |mark| mark.end());
        match blocks.last_mut().filter(|_| goes_on && item == 0) {
            Some((_, block)) => *block = format!("{block} {line}"),
            None => blocks.push((item > 0, line[item..].into())),
        }
        goes_on = true;
    }
    let (mut left, mut only_items) = (LAST, true);
    for (i, (item, block)) in blocks.iter().enumerate().rev() {
        let near = if left == 0 { block.len() } else { block.char_indices().rev().nth(left - 1).map_or(0, |(i, _)| i) };
        for (at, sign) in block.rmatch_indices(['?', '？', '؟']) {
            let (before, rest) = (&block[..at], &block[at + sign.len()..]);
            let rest = rest.trim_start_matches(['*', '_', ')', '?', '!']);
            let count = |sign: char| before.matches(sign).count();
            let quoted = count('`') % 2 == 1
                || count('"') % 2 == 1
                || count('“') > count('”') + count('„')
                || count('«') > count('»')
                || count('「') > count('」')
                || rest.starts_with(['"', '”', '“', '»', '\'', '’', '」', '』']);
            // `Press ? for help`, but not `Voulez-vous continuer ?`
            let key = before.ends_with(char::is_whitespace) && rest.trim_start().starts_with(char::is_lowercase);
            // Within a word or an address; a tag may follow.
            let within = sign != "？" && rest.starts_with(|c: char| c.is_ascii() && !c.is_ascii_whitespace() && c != '<');
            if quoted || key || within {
                continue;
            }
            let is_end = |end: &regex::Match| {
                let (sentence, next) = (&before[..end.end()], &before[end.end()..]);
                !sentence.trim_end().ends_with('.') || !next.starts_with(char::is_lowercase) && !SHORT.is_match(sentence)
            };
            let begin = SENTENCE.find_iter(before).filter(is_end).last().map_or(0, |end| end.end());
            let question = &block[begin..at + sign.len()];
            let question = question.trim_start_matches(|c| matches!(c, '*' | '_') || c == '(' && !question.contains(')'));
            let (rest, ends) = (rest.trim_start(), rest.trim().is_empty());
            let after = if ends { blocks.get(i + 1).filter(|(item, _)| !item).map_or("", |(_, block)| block) } else { rest };
            let one = question.split_whitespace().nth(1).is_none() && question.chars().all(|c| c < '\u{2e80}');
            let leads = one && !rest.starts_with(['(', '[']) || LEAD.is_match(question) && !OURS.is_match(question);
            if ANSWER.is_match(after) || leads && (!ends || i + 1 < blocks.len()) {
                continue;
            }
            if at >= near || ends && only_items && !item || TO_USER.is_match(question) {
                return plain(&LINK.replace_all(question, "$1"));
            }
        }
        only_items &= item;
        left = left.saturating_sub(block.chars().count() + 1);
    }
    String::new()
}

/// Whether the user has written this: Paseo marks what it sends for another agent, a schedule or a pull request.
pub fn is_from_user(content: &Value) -> bool {
    let others = |text: &str| text.rsplit_once("<paseo-message kind=\"").is_some_and(|(_, kind)| !kind.starts_with("user-message\""));
    !content.as_str().into_iter().chain(list(content).map(|part| str_of(part, "text"))).any(others)
}

/// Without what only the agent should read, like `<paseo-message …/>`, and the marks of Markdown.
pub fn plain(text: &str) -> String {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)</?[a-z]+-[a-z-]+[^>]*>|\*\*|`|^#+ ").unwrap());
    first(&joined(&MARKS.replace_all(text, "")), 900).to_owned()
}

/// A line without the data of the pictures in it, which may be longer than all that is said.
fn without_data(line: &str) -> std::borrow::Cow<'_, str> {
    let (mut out, mut rest) = (String::new(), line);
    while let Some((before, data)) = rest.split_once("(data:") {
        out.push_str(before);
        // `image/png;base64,…`, and not code like `decode(data: Bytes)`.
        let kind = data.bytes().take(40).find(|byte| !byte.is_ascii_alphanumeric());
        if kind == Some(b'/') {
            out.push_str("()");
            rest = data.split_once(')').map_or("", |(_, after)| after);
        } else {
            out.push_str("(data:");
            rest = data;
        }
    }
    out.push_str(rest);
    out.into()
}

/// A line of Markdown without its marks. Code keeps what is in it, and a link its words.
fn unmarked(line: &str) -> std::borrow::Cow<'_, str> {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| {
        // Tags, pictures, one of which may have been cut, links, and the signs that omp shows a picture for.
        let tags = r"</?(?:[a-z]+-[a-z-]+|a|b|br|details|div|i|iframe|img|kbd|p|small|span|strong|sub|summary|sup)(?:\s[^>]*)?/?>";
        let more = r"!\[[^\]]*\]\([^)\s]*(?:\)|$)|\[([^\]]+)\]\([^)\s]*\)|\s?\(?\$\$[A-Z]+\d+\$\$\)?|\*\*|`";
        Regex::new(&format!(r"`([^`]+)`|{tags}|{more}")).unwrap()
    });
    MARKS.replace_all(line, |found: &regex::Captures| match (found.get(1), found.get(2)) {
        (Some(code), _) => code.as_str().to_owned(),
        (_, Some(words)) => unmarked(words.as_str()).into_owned(),
        _ => String::new(),
    })
}

/// The last text of a message's content as it is read: each paragraph, item and row of a table on a line of its own.
pub(super) fn reply_in(content: &Value) -> String {
    said_in(content).map(|(text, _)| outline(text)).unwrap_or_default()
}

/// The same for a text in Markdown. Its marks, drawings, and the titles of columns are left out: what stands in a row is told
/// as `· one: two, three`.
pub(super) fn outline(text: &str) -> String {
    const MOST: usize = 2000; // characters
    const LONGEST: usize = 16_000; // of a line: finding the marks in a much longer one could take very long
    static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[-*+•]|(\d+[.)]))\s+(?:\[[ xX]\]\s+)?").unwrap());
    static RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\s|:*_-]*(?:--|\*\*\*|___)[\s|:*_-]*$").unwrap());
    let clean = |text: &str| joined(&unmarked(text));
    let ended = |text: &str| text.ends_with(['.', ':', '?', '!', '…', ',', ';']);
    let mut lines: Vec<String> = vec![];
    let (mut fence, mut drawing, mut goes_on) = (None, false, false);
    let mut source = text.lines().map(str::trim).peekable();
    let (mut whole, mut length) = (0, 0); // how many lines are complete, and how long these are
    while let Some(line) = source.next() {
        let line = if line.len() > LONGEST { without_data(line) } else { line.into() };
        let line = first(&line, LONGEST);
        while whole + 1 < lines.len() {
            (whole, length) = (whole + 1, length + lines[whole].len());
        }
        if length + lines.last().map_or(0, String::len) > 4 * MOST {
            break; // a reply may be as long as a book
        }
        if let Some(mark) = ["```", "~~~", ":::"].into_iter().find(|mark| line.starts_with(mark)) {
            let about = line.trim_start_matches([':', '`', '~']);
            goes_on = false;
            match fence {
                _ if mark == ":::" => {
                    // A box with a name: `:::note The name`.
                    let title = clean(about.split_once(' ').map_or("", |(_, title)| title));
                    lines.extend(Some(title).filter(|title| !title.is_empty()));
                }
                Some(open) if open == mark => (fence, drawing) = (None, false),
                Some(_) => {}
                None if about.contains(mark) => lines.push(clean(line)), // all of it in one line
                None => (fence, drawing) = (Some(mark), ["html", "mermaid", "svg"].contains(&about.trim())),
            }
            continue;
        }
        if drawing || line.is_empty() || fence.is_none() && RULE.is_match(line) {
            goes_on = false;
            continue;
        }
        if fence.is_some() {
            lines.push(joined(line));
            continue;
        }
        let title = line.trim_start_matches('#');
        if title.len() < line.len() && title.starts_with(' ') {
            let title = clean(title);
            let end = if ended(&title) || title.is_empty() { "" } else { ":" };
            lines.push(title + end);
            goes_on = false;
        } else if line.starts_with('|') {
            if source.peek().is_some_and(|next| next.starts_with('|') && RULE.is_match(next)) {
                continue; // the titles of the columns
            }
            const PIPE: &str = "\u{1}"; // one that is part of a cell
            let row = line.replace("\\|", PIPE);
            let cells: Vec<String> =
                row.trim_matches('|').split('|').map(|cell| clean(&cell.replace(PIPE, "|"))).filter(|cell| !cell.is_empty()).collect();
            if let Some((name, rest)) = cells.split_first() {
                let end = if rest.is_empty() || ended(name) { "" } else { ":" };
                lines.push(format!("· {name}{end} {}", rest.join(", ")).trim_end().to_owned());
            }
            goes_on = false;
        } else {
            let line = line.trim_start_matches('>').trim_start();
            let item = ITEM.captures(line).map(|found| (found[0].len(), found.get(1).map_or("·", |number| number.as_str()).to_owned()));
            match (item, lines.last_mut().filter(|_| goes_on)) {
                (Some((start, sign)), _) => lines.push(format!("{sign} {}", clean(&line[start..]))),
                (None, Some(last)) => {
                    last.push(' ');
                    last.push_str(&clean(line));
                }
                (None, None) => lines.push(clean(line)),
            }
            goes_on = true;
        }
    }
    lines.retain(|line| !line.is_empty());
    // One that is nothing but a drawing is told as it is.
    if lines.is_empty() { plain(text) } else { first(&lines.join("\n"), MOST).to_owned() }
}

/// The files an edit is about, from the arguments of its tool.
pub(super) fn files_of(args: &Value) -> Vec<String> {
    let mut found = edited_in(str_of(args, "input"));
    found.extend(["path", "file_path", "notebook_path"].iter().map(|key| str_of(args, key)).filter(|p| !p.is_empty()).map(str::to_owned));
    found.retain(|path| !path.contains("://"));
    found
}

/// What a command was called with besides these, in brackets on a line below it; nothing if that is all.
pub(super) fn besides(args: &Value, known: &[&str]) -> String {
    let more = args.as_object().into_iter().flatten().filter(|(key, value)| !known.contains(&key.as_str()) && **value != "");
    let text = |value: &Value| Some(json::text(value)).filter(|text| !text.contains('\n')).unwrap_or_else(|| value.to_string());
    let more: Vec<String> = more.map(|(key, value)| format!("{key}: {}", text(value))).collect();
    if more.is_empty() { String::new() } else { format!("\n({})", more.join(", ")) }
}

/// The files named in a patch.
pub(super) fn edited_in(patch: &str) -> Vec<String> {
    static EDITED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(?:@@\W*:open|\*\*\* (?:Update|Add) File:) (.+)$").unwrap());
    EDITED.captures_iter(patch).map(|m| m[1].trim().to_owned()).collect()
}
