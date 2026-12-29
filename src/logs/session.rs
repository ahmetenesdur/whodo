//! What a session is doing now, from the end of its log. omp.rs, claude.rs and codex.rs know the three kinds of logs.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::sync::LazyLock;

use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde_json::Value;

use super::{LINE_LIMIT, Reader, TAIL, claude, codex, omp, tail_start};
use crate::json::{self, is_some, list, str_of};
use crate::model::{Provider, Step};
use crate::text::{first, joined};
use crate::words::discreet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Omp,
    Claude,
    Codex,
}

impl Kind {
    /// The program's name, as it is started.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Omp => "omp",
            Kind::Claude => "claude",
            Kind::Codex => "codex",
        }
    }
}

/// A whole shell command, and when it was called.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub text: String,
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
    /// The question that its last reply ended with, until somebody writes to it.
    pub asks: String,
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
    /// (done, all, the one in work) of its to-do list.
    pub plan: Option<(i64, i64, String)>,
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
        self.edits.insert(path.to_string_lossy().into_owned(), self.when.clone());
    }

    /// The latest record ends the turn, or goes on with it.
    pub(super) fn turn(&mut self, over: bool) {
        self.turn_over = over;
        self.ended = self.when.clone().filter(|_| over);
        self.asks.clear();
    }

    /// The user wrote this.
    pub(super) fn told(&mut self, text: String) {
        if !text.is_empty() {
            self.asked = text;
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
        let Some(d) = json::parse(line).filter(Value::is_object) else { return };
        match self.kind {
            Kind::Omp => omp::add(self, &d),
            Kind::Claude => claude::add(self, &d),
            Kind::Codex => codex::add(self, &d),
        }
    }
}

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

/// Without what only the agent should read, like `<paseo-message …/>`, and the marks of Markdown.
pub fn plain(text: &str) -> String {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)</?[a-z]+-[a-z-]+[^>]*>|\*\*|`|^#+ ").unwrap());
    first(&joined(&MARKS.replace_all(text, "")), 900).to_owned()
}

/// The files an edit is about, from the arguments of its tool.
pub(super) fn files_of(args: &Value) -> Vec<String> {
    let mut found = edited_in(str_of(args, "input"));
    found.extend(["path", "file_path", "notebook_path"].iter().map(|key| str_of(args, key)).filter(|p| !p.is_empty()).map(str::to_owned));
    found.retain(|path| !path.contains("://"));
    found
}

/// The files named in a patch.
pub(super) fn edited_in(patch: &str) -> Vec<String> {
    static EDITED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(?:@@\W*:open|\*\*\* (?:Update|Add) File:) (.+)$").unwrap());
    EDITED.captures_iter(patch).map(|m| m[1].trim().to_owned()).collect()
}

/// (done, all, the one in work) of a to-do list; what was given up does not count.
pub(super) fn plan_of<'a>(tasks: impl Iterator<Item = &'a Value>) -> Option<(i64, i64, String)> {
    let (mut done, mut all, mut now) = (0, 0, None);
    for task in tasks {
        match str_of(task, "status") {
            "completed" | "done" => done += 1,
            "in_progress" if now.is_none() => now = Some(if is_some(&task["content"]) { &task["content"] } else { &task["step"] }),
            "in_progress" | "pending" => {}
            _ => continue,
        }
        all += 1;
    }
    (all > 0).then(|| (done, all, now.map(json::text).unwrap_or_default()))
}
