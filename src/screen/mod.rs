//! The screen: what it shows and what the keys do. It only decides; whatever reaches the world outside is a `Task` for
//! `app` to carry out.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::act::Outcome;
use crate::canvas::{Canvas, Color, Parts, part, wide};
use crate::lang::{Lang, tx};
use crate::model::{Agent, Container, Cut, Group, Job, MachineLook, Off, Other, Request, Snapshot, Trouble, View, sum};
use crate::state::State;
use crate::text::{fold, shorten, wrap};
use crate::{clock, tf, words};

mod details;
mod header;
mod keys;
mod leave;
mod list;
mod overview;
mod phone;
mod street;

#[cfg(test)]
mod tests;

/// Columns under which the screens are those for a phone.
pub const PHONE: i32 = 76;
/// Columns from which the selected row's details stand beside the list.
const SPLIT: i32 = 140;
/// Lines under which the agents get the room, and what is above them half of it.
const TALL: i32 = 36;
/// Seconds without a key after which the user counts as away.
const AWAY: f64 = 600.0;
/// Seconds between two times that the user's last look is written down.
const NOTE: f64 = 20.0;
/// Seconds that a question has to be there before a key can answer it.
const SETTLED: f64 = 0.5;
/// Seconds between two looks.
pub const EVERY: f64 = 3.0;

/// A part of the list. Whoever may need the user stands right below those who do, whatever else it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Needs,
    Maybe,
    Working,
    Waiting,
    Idle,
}

impl Section {
    const ALL: [Section; 5] = [Section::Needs, Section::Maybe, Section::Working, Section::Waiting, Section::Idle];

    fn label(self) -> &'static str {
        match self {
            Section::Needs => tx("NEEDS YOU"),
            Section::Maybe => tx("MAY NEED YOU"),
            Section::Working => tx("WORKING"),
            Section::Waiting => tx("WAITING"),
            Section::Idle => tx("IDLE"),
        }
    }

    fn color(self) -> Color {
        match self {
            Section::Needs => Color::Bad,
            Section::Maybe | Section::Waiting => Color::Wait,
            Section::Working => Color::Ok,
            Section::Idle => Color::Dim,
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Section::Needs => "▲",
            Section::Maybe => "?",
            Section::Working => "●",
            Section::Waiting => "◐",
            Section::Idle => "○",
        }
    }

    /// `▲ NEEDS YOU`
    fn title(self) -> String {
        format!("{} {}", self.mark(), self.label())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Esc,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    /// Tab, and with Shift.
    Next,
    Previous,
    PageUp,
    PageDown,
    Home,
    End,
    /// Delete a word, everything.
    DeleteWord,
    DeleteAll,
    Tap(i32, i32),
    /// Lines that the wheel turned down.
    Wheel(i32),
    Paste(String),
    Resize,
    /// The user turned to this window.
    Look,
    /// A tap that is dealt with already.
    Opened,
    /// A tap on the cat.
    Touch,
}

/// What a tap on a place does.
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Key(Key),
    Row(String),
    /// A button of an agent, whichever is selected.
    On(String, Key),
    Folder(Folder),
    /// One of the three places at the bottom of a phone.
    Tab(usize),
    /// A row of its page More.
    Choice(usize),
    /// The cat, where it looks out of a dark window.
    Cat,
}

/// What a phone opens on a page of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Folder {
    Section(Section),
    Others,
}

/// (line, from, to, what it does)
type Zone = (i32, i32, i32, Hit);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Message,
    Stop,
    Permit,
}

/// The message, stop or permission being prepared. The agent and the request are fixed here, whatever the list does
/// meanwhile: the answer can only reach the ones on the screen.
#[derive(Clone, Debug)]
pub struct Ask {
    pub kind: Kind,
    pub agent: Agent,
    pub text: String,
    pub request: Option<Request>,
    pub allow: bool,
    /// Which one of several requests.
    place: String,
    /// The first line shown of a request, and whether its end was shown.
    top: i32,
    read: bool,
    /// The width it was shown in: another one breaks the lines elsewhere. And how many lines had room.
    width: i32,
    room: i32,
    /// The window it was asked in: in another one the buttons are elsewhere.
    size: (i32, i32),
    /// In how many looks the request was missing.
    missing: u8,
    /// The question is asked: y confirms.
    sure: bool,
    at: f64,
}

impl Ask {
    /// The seconds until it can be answered; None if it can be now.
    fn settles(&self) -> Option<f64> {
        Some(self.at + SETTLED - clock::mono()).filter(|left| *left > 0.0)
    }

    /// Whether the message can join a running turn. A command of the program itself or a program that takes none meanwhile
    /// would make Paseo cut the turn off, so then it waits for the end.
    fn joins(&self) -> bool {
        ["claude", "codex", "omp", "opencode", "pi"].contains(&self.agent.tool.as_str()) && !self.text.trim_start().starts_with('/')
    }

    /// Why a request cannot be allowed.
    fn unsure(&self) -> &'static str {
        if self.request.as_ref().is_some_and(|r| r.checking) {
            tx("Checking for a few seconds whether this is the whole request…")
        } else if self.agent.alone {
            tx("whodo cannot verify the full request, so you cannot allow it here. Deny it, or decide in OpenCode.")
        } else {
            tx("whodo cannot verify the full request, so you cannot allow it here. Deny it, or decide in Paseo.")
        }
    }

    /// When a message gets to the agent, in words.
    fn arrives(&self) -> &'static str {
        match self.agent.group {
            Group::Idle => tx("Idle. Your message will start it again"),
            _ if self.joins() => tx("Does not interrupt its work"),
            _ => tx("It gets this once its current turn ends"),
        }
    }
}

/// What reaches the world outside.
#[derive(Clone, Debug)]
pub enum Task {
    /// Carry out what the user confirmed, and tell `Screen::acted`.
    Act(Box<Ask>, Vec<String>),
    /// Bring the terminal of a process to the front, and tell `Screen::went`.
    GoTo(i32),
    /// Open a link; the text is what was said about it.
    Open(String, String),
    Notify(String),
    /// Look again now.
    Refresh,
    /// The same, for a user who is about to leave: what keeps a computer awake is not looked at every time.
    Leave,
    /// Write down these choices.
    Save(Choice),
    /// Write down that the user looked at whodo now.
    Looked,
}

/// What went wrong. It stays until a key was pressed in its sight.
enum Failure {
    /// What the user confirmed could not be done.
    Act(String),
    /// These were gone in the middle of their work, all at once.
    Cut(Vec<Cut>),
    /// So many of Paseo's agents were at work when it was closed.
    Paseo(usize),
    /// A computer was out of reach and is back without these, which were at work on it.
    Back(String, Vec<Cut>),
}

impl Failure {
    /// Whether it is about agents that are in no list any more.
    fn is_end(&self) -> bool {
        !matches!(self, Failure::Act(_))
    }

    /// Whether it names several of them.
    fn is_several(&self) -> bool {
        matches!(self, Failure::Cut(ends) | Failure::Back(_, ends) if ends.len() > 1)
    }

    /// In `room` columns, as far as that can be done with shorter names. `aloud`: others may read it, as on a locked screen.
    fn text(&self, room: i32, aloud: bool) -> String {
        let named = |cut: &Cut, room: i32| {
            let place = cut.machine.as_ref().map_or(String::new(), |name| format!(" · {name}"));
            let short = |text: &str, room: i32| shorten(text, (room - wide(&place)).max(8) as usize).into_owned();
            // What the user wrote may read like a sentence of its own, and is nobody else's business.
            let name = match cut.untitled {
                true if aloud => short(&cut.project, room),
                true => format!("“{}”", short(&cut.name, room - 2)),
                false => short(&cut.name, room),
            };
            name + &place
        };
        // As many of the names behind it as have room; the others are counted.
        let with_names = |mut text: String, ends: &[Cut]| {
            let mut used = wide(&text);
            for (i, cut) in ends.iter().enumerate() {
                let name = format!("{}{}", if i == 0 { ": " } else { ", " }, named(cut, 40));
                let rest = format!(" +{}", ends.len() - i);
                used += wide(&name);
                if used + if i + 1 < ends.len() { wide(&rest) } else { 0 } > room {
                    text += if i == 0 { "" } else { &rest };
                    break;
                }
                text += &name;
            }
            text
        };
        match self {
            Failure::Act(text) => text.clone(),
            Failure::Cut(ends) if ends.len() == 1 => {
                let text = |name: &str| tf!("%s ended in the middle of its work", name);
                text(&named(&ends[0], room - wide(&text(""))))
            }
            Failure::Cut(ends) => with_names(tf!("%d agents ended in the middle of their work", ends.len()), ends),
            Failure::Back(machine, ends) if ends.len() == 1 => {
                let text = |name: &str| tf!("%s is back without %s, which was at work", machine, name);
                text(&named(&ends[0], room - wide(&text(""))))
            }
            Failure::Back(machine, ends) => with_names(tf!("%s is back without %d agents that were at work", machine, ends.len()), ends),
            Failure::Paseo(1) => tf!("Paseo was closed while %d of its agents was at work", 1),
            Failure::Paseo(count) => tf!("Paseo was closed while %d of its agents were at work", *count),
        }
    }
}

/// Whether a computer is out of reach, or does not tell what Paseo does there.
fn is_away(m: &MachineLook) -> bool {
    let is_mute = |s: &Snapshot| s.off == Off::Broken || s.mute.iter().any(|name| name == "Paseo");
    !m.problem.is_empty() && !m.is_empty() || m.look.as_deref().is_some_and(is_mute)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Sort(usize),
    Idle(bool),
    Alerts(bool),
    Lang(Lang),
    /// The name of the cat.
    Cat(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    GoOn,
    Quit,
    /// Start again in another language.
    Speak(Lang),
    /// Start again, for the configuration was changed.
    Again,
}

/// A row that can be selected.
#[derive(Clone, Copy, Debug)]
enum Row<'a> {
    Agent(&'a Agent),
    Other(&'a Other),
}

/// The same, kept.
#[derive(Clone, Debug)]
enum Item {
    Agent(Box<Agent>),
    Other(Box<Other>),
}

impl<'a> Row<'a> {
    fn agent(self) -> Option<&'a Agent> {
        if let Row::Agent(a) = self { Some(a) } else { None }
    }
    fn id(self) -> &'a str {
        match self {
            Row::Agent(a) => &a.id,
            Row::Other(o) => &o.id,
        }
    }
    fn name(self) -> &'a str {
        match self {
            Row::Agent(a) => &a.name,
            Row::Other(o) => &o.name,
        }
    }
    fn machine(self) -> &'a str {
        match self {
            Row::Agent(a) => a.machine.as_deref(),
            Row::Other(o) => o.machine.as_deref(),
        }
        .unwrap_or("")
    }
    fn cpu(self) -> f64 {
        match self {
            Row::Agent(a) => a.cpu,
            Row::Other(o) => o.cpu,
        }
    }
    /// The load in the last half minute, in percent. The list tells it and is sorted by it, so that rows do not trade places
    /// at every look.
    fn load(self) -> f64 {
        let lately = lately(self.history(), 10);
        if lately.is_empty() { self.cpu() } else { (sum(lately.iter().copied()) / lately.len() as f64).round_ties_even() }
    }
    fn mem(self) -> f64 {
        match self {
            Row::Agent(a) => a.mem,
            Row::Other(o) => o.mem,
        }
    }
    fn history(self) -> &'a [f64] {
        match self {
            Row::Agent(a) => &a.history,
            Row::Other(o) => &o.history,
        }
    }
    fn jobs(self) -> &'a [Job] {
        match self {
            Row::Agent(a) => &a.jobs,
            Row::Other(o) => &o.jobs,
        }
    }
    /// Whether its load can be told: all of its processes are known.
    fn is_known(self) -> bool {
        match self {
            Row::Agent(a) => a.found,
            // Containers run there, but in a program that goes by another name.
            Row::Other(o) => !o.jobs.is_empty() || o.containers.is_empty(),
        }
    }
    fn containers(self) -> &'a [Container] {
        match self {
            Row::Agent(a) => &a.containers,
            Row::Other(o) => &o.containers,
        }
    }
    fn kept(self) -> Item {
        match self {
            Row::Agent(a) => Item::Agent(Box::new(a.clone())),
            Row::Other(o) => Item::Other(Box::new(o.clone())),
        }
    }
}

impl Item {
    fn row(&self) -> Row<'_> {
        match self {
            Item::Agent(a) => Row::Agent(a),
            Item::Other(o) => Row::Other(o),
        }
    }
}

/// The last values of a load.
fn lately(history: &[f64], n: usize) -> &[f64] {
    &history[history.len().saturating_sub(n)..]
}

/// What tells an agent from all others: copies of a machine share the ids.
type Who = (String, String);

fn whose(a: &Agent) -> Who {
    (a.machine.clone().unwrap_or_default(), a.full.clone())
}

pub struct Screen {
    view: Option<Arc<View>>,
    error: Option<Trouble>,
    /// When the view arrived.
    at: f64,
    selected: Option<String>,
    /// Until a key moves it, the first row stays selected.
    moved: bool,
    /// The selected row's number, for when it disappears.
    place: usize,
    top: i32,
    detail: Option<Item>,
    /// On a phone: the opened group, the page More with the row that keys chose, and whether the selection has to be brought
    /// into sight.
    folder: Option<Folder>,
    menu: bool,
    choice: Option<usize>,
    show: bool,
    phone: bool,
    /// Where Tab went to, and since when that is shown: what Enter presses there, as a finger would.
    finger: Option<(Hit, Option<f64>)>,
    /// The terminal is one that passes on no taps, as far as is known.
    keys_only: bool,
    /// The overview that the open details were reached from, and how far it was scrolled.
    from: Option<(f64, i32)>,
    help: bool,
    /// What becomes of the agents when the user goes.
    leaving: bool,
    /// Start of the time that the open overview covers.
    summary: Option<f64>,
    scroll: i32,
    query: String,
    typing: bool,
    /// The name for the cat that is being typed.
    naming: Option<String>,
    /// When the user touched the cat last.
    touched: Option<f64>,
    kept: State,
    /// The user's last look that was written down, and when that was.
    noted: f64,
    written: Option<f64>,
    /// What the last key did, shown for a moment.
    said: String,
    said_until: f64,
    said_well: bool,
    ask: Option<Ask>,
    /// Permission requests answered here: they are not asked again while Paseo still lists them.
    /// False while the answer is still on its way.
    answered: HashMap<(Who, String), bool>,
    failures: VecDeque<Failure>,
    /// The ends that were told already.
    cut: HashSet<Cut>,
    /// Agents of Paseo that were at work and are not listed any more, and since when.
    left: Vec<(Who, f64)>,
    /// Which agents of Paseo were at work on a computer when that went out of reach, and since when it is back.
    parted: HashMap<String, (Vec<Cut>, Option<f64>)>,
    /// Paseo on this computer is closed, as far as is known.
    closed: bool,
    /// Since when the first of them is shown.
    seen: Option<f64>,
    /// When the key that is handled next was pressed.
    pub pressed: Option<f64>,
    /// Messages that were given up or failed.
    drafts: HashMap<Who, String>,
    /// Start of an absence not looked at yet.
    away: Option<f64>,
    /// When every absence began and ended.
    absences: Vec<(f64, f64)>,
    /// The questions at the end that the user has read here, until they are answered, and those on the open page: they are
    /// read once it is left, for nothing may move under the user's eyes.
    read: HashMap<Who, String>,
    reading: HashMap<Who, String>,
    /// The page: the row whose details are open, and whether the overview is.
    page: (Option<String>, bool),
    /// The very first time, until a key is pressed.
    welcome: bool,
    /// The group of every agent so far, and until when one counts as just finished.
    groups: HashMap<String, Group>,
    fresh: HashMap<String, f64>,
    zones: Vec<Zone>,
    /// Those from before the last look moved them, and when that was; none if a key did.
    before: Option<(Vec<Zone>, f64)>,
    moving: bool,
    /// What the user was told already, see `words::news`, and after how many looks: the first ones only find out how things
    /// are.
    urgent: HashSet<words::Matter>,
    /// Agent -> the permission requests that it had last.
    asked: HashMap<Who, HashSet<String>>,
    /// The machines that were seen at least once.
    met: HashSet<String>,
    looks: u8,
    pub tasks: Vec<Task>,
}

impl Screen {
    /// `opened`: by the user, who looks at it now.
    pub fn new(kept: State, opened: bool) -> Screen {
        let now = clock::now();
        Screen {
            view: None,
            error: None,
            at: clock::mono(),
            selected: None,
            moved: false,
            place: 0,
            top: 0,
            detail: None,
            folder: None,
            menu: false,
            choice: None,
            show: false,
            phone: false,
            finger: None,
            // Paseo's app on a phone keeps the taps to itself.
            keys_only: std::env::var_os("PASEO_TERMINAL_ID").is_some(),
            from: None,
            help: false,
            leaving: false,
            summary: None,
            scroll: 0,
            query: String::new(),
            typing: false,
            naming: None,
            touched: None,
            noted: kept.last,
            written: None,
            said: String::new(),
            said_until: 0.0,
            said_well: true,
            ask: None,
            answered: HashMap::new(),
            failures: VecDeque::new(),
            cut: HashSet::new(),
            left: vec![],
            parted: HashMap::new(),
            closed: false,
            seen: None,
            pressed: None,
            drafts: HashMap::new(),
            away: Some(kept.last).filter(|last| *last != 0.0 && now - last > AWAY),
            absences: Some((kept.last, now)).filter(|(left, back)| opened && *left != 0.0 && back - left > AWAY).into_iter().collect(),
            read: HashMap::new(),
            reading: HashMap::new(),
            page: (None, false),
            welcome: kept.last == 0.0,
            groups: HashMap::new(),
            fresh: HashMap::new(),
            zones: vec![],
            before: None,
            moving: false,
            urgent: HashSet::new(),
            asked: HashMap::new(),
            met: HashSet::new(),
            looks: 0,
            tasks: vec![],
            // Without a last look nobody was away.
            kept: State { last: if opened || kept.last == 0.0 { now } else { kept.last }, ..kept },
        }
    }

    /// When a key was pressed last, or the user turned to this window.
    pub fn last(&self) -> f64 {
        self.kept.last
    }

    /// When the user looked last, if it is time to write that down: another window, or a plugin, may want to know it before
    /// whodo is closed.
    pub fn unsaved(&mut self) -> Option<f64> {
        self.until_noted().filter(|left| *left <= 0.0)?;
        (self.noted, self.written) = (self.kept.last, Some(clock::mono()));
        Some(self.noted)
    }

    /// The seconds until the user's last look is to be written down, if it is not yet.
    fn until_noted(&self) -> Option<f64> {
        (self.kept.last > self.noted).then(|| self.written.map_or(0.0, |at| at + NOTE - clock::mono()))
    }

    /// Whether nothing would be lost if whodo began anew.
    pub fn is_idle(&self) -> bool {
        let typing = self.typing || self.naming.is_some() || self.ask.is_some();
        !typing && self.drafts.is_empty() && self.failures.is_empty() && self.tasks.is_empty()
    }

    /// What the cat is called; empty if the user wants no name for it. While one is typed, that is it.
    fn cat(&self) -> &str {
        self.naming.as_deref().or(self.kept.cat.as_deref()).map_or("Nochka", str::trim)
    }

    /// How far the cat has its eyes open, and the seconds until that changes.
    fn blink(&self) -> Option<(street::Lids, f64)> {
        let since = clock::mono() - self.touched?;
        street::BLINK.iter().find(|(until, _)| since < *until).map(|(until, lids)| (*lids, until - since))
    }

    fn lids(&self) -> street::Lids {
        self.blink().map_or(street::Lids::Open, |(lids, _)| lids)
    }

    // ---- news from outside

    /// A look at the computers ended.
    pub fn looked(&mut self, found: Result<View, Trouble>) {
        let view = match found {
            Ok(view) => view,
            Err(why) => {
                if why == Trouble::Closed && !self.closed {
                    let now = Snapshot { off: Off::Closed, ..Snapshot::default() };
                    self.find_ends(&View { now, machines: vec![] });
                }
                return self.error = Some(why);
            }
        };
        (self.error, self.at) = (None, clock::mono());
        let now = words::news(&view);
        // What a machine's first look finds was there before, and what a lost one told holds until it is back.
        // Answered elsewhere, and asked for something else before this look.
        for a in view.now.agents.iter().filter(|a| a.group == Group::Needs) {
            let mut ids: HashSet<String> = a.requests.iter().map(|r| r.id.clone()).collect();
            if a.alone && ids.is_empty() && !a.question.is_empty() {
                ids.insert(words::first_asked(&a.question).to_owned()); // its log has no better sign of another one
            }
            if ids.is_empty() {
                continue;
            }
            if self.asked.get(&whose(a)).is_some_and(|before| before.is_disjoint(&ids)) {
                self.urgent.retain(|key| (&key.0, &key.1) != (&whose(a).0, &a.full));
            }
            self.asked.insert(whose(a), ids);
        }
        let new: Vec<_> = view.machines.iter().filter(|m| m.look.is_some() && !self.met.contains(&m.name)).collect();
        let is_new = |key: &words::Matter| !self.urgent.contains(key) && !new.iter().any(|m| m.name == key.0);
        let mut fresh: Vec<&String> = now.iter().filter(|(key, _)| is_new(key)).map(|(_, text)| text).collect();
        fresh.sort();
        if self.kept.alerts && self.looks >= 2 {
            // More nobody reads, but that there are more is told.
            let told = if fresh.len() > 5 { 4 } else { 5 };
            let more = fresh.len().saturating_sub(told);
            self.tasks.extend(fresh.into_iter().take(told).map(|text| Task::Notify(text.clone())));
            self.tasks.extend((more > 0).then(|| Task::Notify(tf!("%d more need you", more))));
        }
        let away: Vec<_> = view.machines.iter().filter(|m| m.look.is_none()).collect();
        // Nobody knows whether those still wait.
        let unsure: HashSet<Who> = view.now.agents.iter().filter(|a| Self::may_need(a)).map(whose).collect();
        self.urgent.retain(|key| away.iter().any(|m| m.name == key.0) || unsure.contains(&(key.0.clone(), key.1.clone())));
        // Once it goes on, the next request is its first one again.
        let asking = |a: &&Agent| a.group == Group::Needs || Self::may_need(a);
        let here: HashSet<Who> = view.now.agents.iter().filter(asking).map(whose).collect();
        self.asked.retain(|who, _| here.contains(who) || away.iter().any(|m| m.name == who.0));
        self.urgent.extend(now.into_iter().map(|(key, _)| key));
        self.met.extend(view.machines.iter().filter(|m| m.look.is_some()).map(|m| m.name.clone()));
        self.looks = self.looks.saturating_add(1);
        // Once it is at work again, the same question counts anew. While it is still told, only a subagent or a job goes on.
        self.read.retain(|who, asks| {
            let is = |a: &&Agent| a.full == who.1 && a.machine.as_deref().unwrap_or_default() == who.0;
            let goes_on = |a: &Agent| if a.asks.is_empty() { a.group == Group::Working } else { a.asks != *asks };
            !view.now.agents.iter().find(is).is_some_and(goes_on)
        });
        self.finished(&view);
        self.find_ends(&view);
        self.check_request(&view);
        self.view = Some(Arc::new(view));
        self.follow();
        self.moving = true;
    }

    /// A request that is on the screen may turn out to be another one, or only half known: then the question begins anew. If
    /// it is gone, so is the question. What was answered is forgotten once Paseo does not list it any more.
    fn check_request(&mut self, view: &View) {
        fn key<'a>(machine: Option<&'a str>, agent: &'a str, id: &'a str) -> (&'a str, &'a str, &'a str) {
            (machine.unwrap_or_default(), agent, id)
        }
        let of = |a| -> &Agent { a };
        let listed: HashMap<_, &Request> = view
            .now
            .agents
            .iter()
            .map(of)
            .flat_map(|a| a.requests.iter().map(|r| (key(a.machine.as_deref(), &a.full, &r.id), r)))
            .collect();
        self.answered.retain(|((machine, agent), id), arrived| !*arrived || listed.contains_key(&key(Some(machine), agent, id)));
        let Some(ask) = &mut self.ask else { return };
        let Some(shown) = &mut ask.request else { return };
        match listed.get(&key(ask.agent.machine.as_deref(), &ask.agent.full, &shown.id.clone())) {
            Some(now) => {
                if std::mem::take(&mut ask.missing) > 0 {
                    ask.at = clock::mono(); // what was pressed without it is no answer
                }
                if **now != *shown {
                    *shown = (*now).clone();
                    (ask.top, ask.read, ask.at) = (0, false, clock::mono());
                    self.finger = None; // it stood at the answer to another one
                }
            }
            None => {
                // Paseo may fail to tell its requests once, and a lost machine tells nothing at all.
                let agent = view.now.agents.iter().find(|a| whose(a) == whose(&ask.agent));
                let asks = agent.is_some_and(|a| a.group == Group::Needs);
                ask.missing = ask.missing.saturating_add(1);
                self.finger = None;
                if !agent.is_some_and(|a| a.lost || Self::may_need(a)) && (!asks || ask.missing > 2) {
                    self.ask = None;
                    self.say(tx("It no longer asks for this. Nothing was sent"), true, 6.0);
                }
            }
        }
    }

    /// Whoever is gone in the middle of its work is in no list any more, so that is told by itself.
    fn find_ends(&mut self, view: &View) {
        let new: Vec<Cut> = view.now.cut.iter().filter(|cut| !self.cut.contains(*cut)).cloned().collect();
        let mut ends: Vec<Failure> = if new.is_empty() { vec![] } else { vec![Failure::Cut(new)] };
        self.cut = view.now.cut.iter().cloned().collect();
        if let Some(before) = self.view.clone() {
            let count = self.closed_with_paseo(&before, view);
            ends.extend((count > 0).then_some(Failure::Paseo(count)));
            ends.extend(self.came_back(&before, view));
        }
        self.closed = view.now.off == Off::Closed;
        if self.kept.alerts {
            self.tasks.extend(ends.iter().map(|end| Task::Notify(words::plainly(&end.text(80, true)))));
        }
        self.failures.extend(ends);
        self.failures.truncate(50); // nobody reads more
    }

    /// How many agents of a Paseo that is closed now were at work. It takes them from its list a moment before it is gone.
    fn closed_with_paseo(&mut self, before: &View, view: &View) -> usize {
        let closed = |view: &View, name: &str| match name {
            "" => view.now.off == Off::Closed,
            name => view.machines.iter().any(|m| m.name == name && m.is_closed()),
        };
        let now = clock::mono();
        let there: HashSet<Who> = view.now.agents.iter().map(whose).collect();
        let away = |a: &Agent| view.machines.iter().any(|m| Some(&m.name) == a.machine.as_ref() && is_away(m));
        let going = before.now.agents.iter().filter(|a| !a.alone && a.is_going() && !a.lost && !away(a));
        self.left.extend(going.map(|a| (whose(a), now)));
        self.left.retain(|(who, at)| now - at < 30.0 && !there.contains(who));
        let was_closed = |machine: &str| if machine.is_empty() { self.closed } else { closed(before, machine) };
        self.left.extract_if(.., |((machine, _), _)| !was_closed(machine) && closed(view, machine)).count()
    }

    /// Computers that were out of reach and are back without agents of Paseo that were at work there. One that is done stays in
    /// Paseo's list. What ended outside Paseo tells the far end itself.
    fn came_back(&mut self, before: &View, view: &View) -> Vec<Failure> {
        let (now, mut without) = (clock::mono(), vec![]);
        for m in view.machines.iter().filter(|m| m.name != tx("here")) {
            let on_it = |a: &&Agent| !a.alone && a.machine.as_ref() == Some(&m.name);
            if is_away(m) {
                let (known, back) = self.parted.entry(m.name.clone()).or_default();
                let going = before.now.agents.iter().filter(on_it).filter(|a| a.is_going() && !a.lost);
                known.extend(going.map(|a| Cut {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    untitled: a.untitled,
                    project: a.project.clone(),
                    machine: None,
                    at: String::new(),
                }));
                known.truncate(1000); // nobody has more
                *back = None;
            } else if let Some((known, back)) = self.parted.get_mut(&m.name) {
                known.retain(|cut| !view.now.agents.iter().filter(on_it).any(|a| a.id == cut.id));
                // Its first looks may not have all of them.
                if known.is_empty() || now - *back.get_or_insert(now) > 15.0 {
                    let (known, _) = self.parted.remove(&m.name).unwrap_or_default();
                    without.extend((!known.is_empty()).then(|| Failure::Back(m.name.clone(), known)));
                }
            }
        }
        without
    }

    /// An agent that finishes while the screen is open stays in sight for a minute, even if idle ones are hidden.
    fn finished(&mut self, view: &View) {
        let now = clock::mono();
        let groups: HashMap<String, Group> = view.now.agents.iter().map(|a| (a.id.clone(), a.group)).collect();
        for (id, group) in &groups {
            if *group != Group::Idle {
                self.fresh.remove(id);
            } else if self.groups.get(id).is_some_and(|before| *before != Group::Idle) {
                self.fresh.insert(id.clone(), now + 60.0);
            }
        }
        self.fresh.retain(|id, until| groups.contains_key(id) && *until > now);
        self.groups = groups;
    }

    /// The open details and the selection go on with the new view, unless something else is in front of them.
    fn follow(&mut self) {
        let page = (self.detail.as_ref().map(|open| open.row().id().to_owned()), self.summary.is_some());
        if self.page != page {
            self.page = page;
            self.read.extend(self.reading.drain());
        }
        let Some(view) = self.view.clone().filter(|_| !self.help && !self.leaving && self.summary.is_none()) else { return };
        let ids: Vec<String> = self.rows_here(&view).iter().map(|row| row.id().to_owned()).collect();
        let place = |id: &Option<String>| ids.iter().position(|known| Some(known) == id.as_ref());
        if let Some(open) = &self.detail {
            let all = view.now.agents.iter().map(Row::Agent).chain(view.now.others.iter().map(Row::Other));
            let now = all.into_iter().find(|row| Some(row.id()) == self.selected.as_deref()).map(Row::kept);
            let now = now.or_else(|| match open {
                // A load that calmed down leaves the list.
                Item::Other(o) => Some(Item::Other(Box::new(Other { cpu: 0.0, jobs: vec![], containers: vec![], ..(**o).clone() }))),
                Item::Agent(_) => None,
            });
            if now.is_none() {
                self.leave_details();
                self.reading.clear(); // nobody has turned this page
            } else {
                self.detail = now;
            }
            self.place = place(&self.selected).unwrap_or(self.place);
        }
        if self.detail.is_none() {
            if !self.moved {
                self.selected = ids.first().cloned();
            } else if place(&self.selected).is_none() {
                self.selected = ids.get(self.place.min(ids.len().saturating_sub(1))).cloned(); // go on with its neighbor
            }
            self.place = place(&self.selected).unwrap_or(0);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, well: bool, seconds: f64) {
        (self.said, self.said_well, self.said_until) = (text.into(), well, clock::mono() + seconds);
    }

    /// What was confirmed is done, or could not be done. A failure stays until a key was pressed in its sight.
    pub fn acted(&mut self, ask: Ask, outcome: Outcome) {
        let (name, done) = (&ask.agent.name, outcome == Outcome::Done);
        let text = match ask.kind {
            Kind::Permit if done => (if ask.allow { tx("Allowed: ") } else { tx("Denied: ") }).to_owned() + name,
            Kind::Permit if self.phone => tf!("Could not answer %s. If it is still asking, try again", name),
            Kind::Permit => tf!("Could not answer %s. If it is still asking, press a to try again", name),
            Kind::Stop if done => tx("Stopped: ").to_owned() + name,
            Kind::Stop if self.phone => tf!("Could not stop %s. It may still be running", name),
            Kind::Stop => tf!("Could not stop %s. It may still be running. Press x to try again", name),
            Kind::Message if done => tx("Message sent: ").to_owned() + name,
            Kind::Message if outcome == Outcome::Unknown && self.phone => {
                tf!("No confirmation, but %s may have received your message", name)
            }
            Kind::Message if self.phone => tf!("Message not sent: %s. Your text is kept", name),
            Kind::Message if outcome == Outcome::Unknown => {
                tf!("No confirmation, but %s may have received your message. Check before you press m to resend", name)
            }
            Kind::Message => tf!("Message not sent: %s. Your text is kept. Press m to try again", name),
        };
        if let Some(request) = &ask.request {
            let key = (whose(&ask.agent), request.id.clone());
            if done {
                self.answered.insert(key, true)
            } else {
                self.answered.remove(&key)
            };
        }
        if !done && ask.kind == Kind::Message {
            self.drafts.insert(whose(&ask.agent), ask.text);
        }
        if done {
            self.say(text, true, 4.0);
        } else {
            self.said_until = 0.0; // it is no longer on its way
            self.failures.push_back(Failure::Act(text));
        }
        self.tasks.push(Task::Refresh);
    }

    /// The terminal of an agent's process is in front now, or it is only known where that is.
    pub fn went(&mut self, pid: i32, there: bool, place: &str) {
        let text = if there { tf!("Switched to: %s", place) } else { tf!("It runs in %s", place) };
        self.say(text, there, if there { 5.0 } else { 12.0 });
        if there && !self.is_held() {
            // Now the user reads there what it asks. Of their own agents Paseo and OpenCode tell that themselves.
            let agents = self.view.iter().flat_map(|view| &view.now.agents);
            let agent = agents.filter(|a| !a.is_watched() && a.process() == Some(pid) && !a.asks.is_empty()).find(|a| Self::has_place(a));
            self.read.extend(agent.map(|a| (whose(a), a.asks.clone())));
        }
    }

    /// These questions stand in these lines of a page. Those that are whole in sight are read once it is left.
    fn saw(&mut self, seen: std::ops::Range<usize>, asked: impl IntoIterator<Item = (std::ops::Range<usize>, Who, String)>) {
        let whole = asked.into_iter().filter(|(lines, ..)| seen.start <= lines.start && lines.end <= seen.end);
        self.reading.extend(whole.map(|(_, who, asks)| (who, asks)));
    }

    /// A link could not be opened; not told over news of a later key.
    pub fn not_opened(&mut self, text: &str) {
        if self.said == text {
            let is_paseo = text.starts_with(tx("Opening in Paseo: "));
            let text = if is_paseo { tx("Could not open Paseo on this computer") } else { tx("Could not open OpenCode on this computer") };
            self.say(text, false, 4.0);
        }
    }

    /// The terminal took its time to show what is there now: whatever was pressed meanwhile is no answer to it.
    pub fn stalled(&mut self) {
        self.seen = self.seen.map(|_| clock::mono());
        if let Some(ask) = &mut self.ask {
            ask.at = clock::mono();
        }
    }

    /// The seconds until something on the screen changes by itself.
    pub fn next_change(&self) -> f64 {
        let now = clock::mono();
        let said = Some(self.said_until - now).filter(|left| *left > 0.0);
        let stale = Some(self.at + 20.0 - now).filter(|left| *left > 0.0);
        let blink = self.touched.map(|_| self.blink().map_or(0.0, |(_, left)| left));
        let ready = self.ask.as_ref().and_then(Ask::settles);
        said.into_iter().chain(stale).chain(self.until_noted()).chain(blink).chain(ready).fold(f64::INFINITY, f64::min).max(0.01)
    }

    /// The title of the terminal's tab, with whodo's cat: whether someone waits for the user, or nobody can tell.
    pub fn title(&self, name: &str) -> String {
        let is_sure = |view: &Arc<View>| !self.stale() && Self::is_sure(view, &self.everybody(view));
        match self.needy().len() {
            0 if self.view.as_ref().is_none_or(is_sure) => format!("🐈‍⬛ {name}"),
            0 => format!("🐈‍⬛ ? · {name}"),
            1 => format!("🐈‍⬛ {} · {name}", tf!("%d needs you", 1)),
            needs => format!("🐈‍⬛ {} · {name}", tf!("%d need you", needs)),
        }
    }

    /// Why the user is needed, for a terminal that can tell it in its tabs: (what kind of answer, the words).
    pub fn calls(&self) -> Option<(&'static str, String)> {
        let needy = self.needy();
        let first = needy.first()?;
        Some((
            words::call(first),
            if needy.len() == 1 { tf!("%s needs you.", first.title()) } else { tf!("%d agents need you.", needy.len()) },
        ))
    }

    /// Whoever needs the user now, as far as that is known.
    fn needy(&self) -> Vec<&Agent> {
        let agents = self.view.iter().filter(|_| !self.stale()).flat_map(|view| &view.now.agents);
        agents.filter(|a| a.group == Group::Needs && !a.lost).collect()
    }

    // ---- what is shown

    fn stale(&self) -> bool {
        self.error.is_some() || clock::mono() - self.at > 20.0
    }

    /// The agents of the list, in its order.
    fn agents<'a>(&self, view: &'a View) -> Vec<&'a Agent> {
        self.found(view, &self.query)
    }

    /// The same, whatever is searched for.
    fn everybody<'a>(&self, view: &'a View) -> Vec<&'a Agent> {
        self.found(view, "")
    }

    fn found<'a>(&self, view: &'a View, query: &str) -> Vec<&'a Agent> {
        let now = clock::mono();
        let last = |a: &Agent| (a.ended.is_none(), a.quiet); // those that ended at an unknown time come last
        // The latest results nobody looked at are shown too: they wait for the user, if not urgently.
        let mut results: Vec<&Agent> = view.now.agents.iter().filter(|a| a.group == Group::Idle && (a.new || a.alone)).collect();
        results.sort_by_key(|a| last(a));
        let results: HashSet<&str> = results.iter().take(5).map(|a| a.id.as_str()).collect();
        // An idle agent that still loads the machine is never hidden, and none disappears while it is looked at.
        let shown = |a: &&Agent| {
            a.group != Group::Idle
                || self.kept.idle
                || !query.trim().is_empty()
                || a.cpu >= 2.0
                || results.contains(a.id.as_str())
                || self.is_open(a)
                || self.fresh.get(&a.id).is_some_and(|until| *until > now)
                || self.moved && self.selected.as_ref() == Some(&a.id)
        };
        let matches = |a: &&Agent| {
            let program = words::program(&a.tool);
            let stuck = if a.stuck { tx("may be stuck") } else { "" };
            let known = [a.name.as_str(), &a.project, &a.doing, self.doing(a).0, &a.id, &program, stuck]; // the id has the machine
            speaks_of(query, known.into_iter().chain(a.tools.iter().map(String::as_str)).chain(in_containers(&a.containers)))
        };
        let found = view.now.agents.iter().filter(shown).filter(matches);
        let mut found: Vec<(Section, &Agent)> = found.map(|a| (self.section(a), a)).collect();
        found.sort_by(|(section, a), (other, b)| {
            let order = match self.kept.sort {
                // Sorted by name, idle ones still start with the latest to finish.
                0 if a.group == Group::Idle && b.group == Group::Idle => last(a).cmp(&last(b)),
                0 => (&a.project, &a.name).cmp(&(&b.project, &b.name)),
                1 => Row::Agent(b).load().total_cmp(&Row::Agent(a).load()),
                _ => b.usd.unwrap_or(0.0).total_cmp(&a.usd.unwrap_or(0.0)),
            };
            // Those on a lost machine cannot be helped now.
            section.cmp(other).then(a.lost.cmp(&b.lost)).then(order).then_with(|| a.id.cmp(&b.id))
        });
        found.into_iter().map(|(_, a)| a).collect()
    }

    fn rows<'a>(&self, view: &'a View) -> Vec<Row<'a>> {
        let mut rows: Vec<Row> = self.agents(view).into_iter().map(Row::Agent).collect();
        rows.extend(self.others(view));
        rows
    }

    /// What else uses the computers, the most first; what is too small to be listed is told last.
    fn others<'a>(&self, view: &'a View) -> Vec<Row<'a>> {
        let matches =
            |o: &&Other| speaks_of(&self.query, [o.name.as_str(), Row::Other(o).machine()].into_iter().chain(in_containers(&o.containers)));
        let mut others: Vec<Row> = view.now.others.iter().filter(matches).map(Row::Other).collect();
        let is_rest = |row: &Row| row.name() == tx("Kernel and small jobs");
        others.sort_by(|a, b| is_rest(a).cmp(&is_rest(b)).then(b.load().total_cmp(&a.load())));
        others
    }

    /// The rows of the opened section, or all.
    fn rows_here<'a>(&self, view: &'a View) -> Vec<Row<'a>> {
        let mut rows = self.rows(view);
        match self.folder {
            Some(Folder::Section(section)) => rows.retain(|row| row.agent().is_some_and(|a| self.section(a) == section)),
            Some(Folder::Others) => rows.retain(|row| row.agent().is_none()),
            None => {}
        }
        rows
    }

    /// Whether everybody's state is known. With a machine away nobody can say that all is well.
    fn is_sure(view: &View, agents: &[&Agent]) -> bool {
        view.computers().iter().all(|(s, _)| s.mute.is_empty())
            && view.now.off != Off::Broken
            && view.machines.iter().all(|m| m.is_empty() || m.problem.is_empty() && m.look.as_ref().is_some_and(|s| s.off != Off::Broken))
            && !agents.iter().any(|a| a.lost)
    }

    /// Whether an agent asks what cannot be answered here: a question wants more than yes or no.
    fn asks_more(a: &Agent) -> bool {
        (a.group == Group::Needs && a.alone || !a.question.is_empty() || !a.asks.is_empty()) && a.requests.is_empty()
    }

    /// The permission requests of an agent that were not answered here yet.
    fn requests<'a>(&self, a: &'a Agent) -> Vec<&'a Request> {
        a.requests.iter().filter(|r| !self.answered.contains_key(&(whose(a), r.id.clone()))).collect()
    }

    /// Start of the absence whose news were not opened yet.
    fn absent(&self) -> Option<f64> {
        if clock::now() - self.kept.last > AWAY { Some(self.kept.last) } else { self.away }
    }

    /// The agents that finished since then, latest first; not those with a question that is still to be read.
    fn ended<'a>(&self, view: &'a View, since: f64) -> Vec<&'a Agent> {
        let since_then =
            |a: &&Agent| a.group == Group::Idle && !self.asks(a) && a.ended.as_ref().is_some_and(|at| clock::moment(at) as f64 >= since);
        let mut ended: Vec<&Agent> = view.now.agents.iter().filter(since_then).collect();
        ended.sort_by(|a, b| b.ended.cmp(&a.ended));
        ended
    }

    /// Those that may be stuck. Whoever asks something only waits for the answer.
    fn stuck<'a>(&self, view: &'a View) -> Vec<&'a Agent> {
        let waits = |a: &Agent| a.group == Group::Needs || self.asks(a);
        view.now.agents.iter().filter(|a| (a.stuck || a.failing) && !waits(a)).collect()
    }

    /// It looks as if it waited for the user, but nobody can tell for sure.
    pub fn may_need(a: &Agent) -> bool {
        let unsure = || [tx("State unknown"), tx("May be waiting for your answer")].contains(&a.doing.as_str());
        a.group == Group::Waiting && !a.stuck && (!a.question.is_empty() || unsure())
    }

    /// Whether it ended with a question that the user may not have read, here or there: OpenCode tells whether a result was opened,
    /// and Paseo once nothing goes on any more.
    fn asks(&self, a: &Agent) -> bool {
        let is_new = a.new || !a.is_watched() || !a.alone && a.group != Group::Idle;
        is_new && self.read.get(&whose(a)) != Some(&a.asks) && self.is_open(a)
    }

    /// Whether it ended with a question that nobody has answered. After an hour with the user nobody will.
    fn is_open(&self, a: &Agent) -> bool {
        !a.asks.is_empty() && !a.lost && self.here_since(clock::now() - a.quiet as f64) < 3600.0
    }

    /// What an agent does, and since when. One that has a question is not just done.
    fn doing<'a>(&self, a: &'a Agent) -> (&'a str, &'a str) {
        let (text, since) = words::split_time(&a.doing);
        (if a.question.is_empty() && self.is_open(a) { tx("Has a question") } else { text }, since)
    }

    /// How many seconds the user was at whodo since then.
    fn here_since(&self, then: f64) -> f64 {
        let now = clock::now();
        let still = Some((self.kept.last, now)).filter(|(left, now)| now - left > AWAY);
        let away = self.absences.iter().copied().chain(still).map(|(left, back)| (back - left.max(then)).max(0.0));
        now - then - away.sum::<f64>()
    }

    /// Whether it may need the user: nobody can tell for sure, it ended with a question, or it needed the user when its
    /// machine was seen last.
    fn maybe(&self, a: &Agent) -> bool {
        a.lost && a.group == Group::Needs || Self::may_need(a) || self.asks(a)
    }

    fn section(&self, a: &Agent) -> Section {
        match a.group {
            _ if self.maybe(a) => Section::Maybe,
            Group::Needs => Section::Needs,
            Group::Working => Section::Working,
            Group::Waiting => Section::Waiting,
            Group::Idle => Section::Idle,
        }
    }

    // ---- drawing

    pub fn draw(&mut self, c: &mut Canvas) {
        if self.blink().is_none() {
            self.touched = None; // its eyes are open again in what is drawn now
        }
        let before = std::mem::take(&mut self.zones);
        self.paint(c);
        self.point_out(c);
        if std::mem::take(&mut self.moving) && !before.is_empty() && before != self.zones {
            self.before = Some((before, clock::mono()));
        }
    }

    fn paint(&mut self, c: &mut Canvas) {
        let (h, w) = (c.grid.h, c.grid.w);
        if too_small(h, w) {
            if self.ask.is_none() && h > street::LOW && w >= 20 {
                return self.only_street(c);
            }
            c.put(0, 0, &tf!("Window too small: %d×%d", w, h), Color::Plain);
            c.put(1, 0, tx("Needs at least 32×12"), Color::Plain);
            c.put(2, 0, tx("Make it larger or press q"), Color::Plain);
            return;
        }
        if let Some(ask) = self.ask.as_mut().filter(|ask| ask.size != (h, w)) {
            (ask.size, ask.at) = ((h, w), clock::mono()); // whatever was pressed before was meant for other places
        }
        self.phone = w < PHONE;
        if !self.phone {
            (self.folder, self.menu, self.finger) = (None, false, None);
        } else if self.ask.is_some() {
            return self.phone_ask(c);
        } else if self.naming.is_some() && !self.menu {
            // It is typed on the page More, at its place there.
            let at = self.choices().iter().position(|(key, ..)| *key == Key::Char('c'));
            (self.menu, self.choice, self.show) = (true, at, true);
        }
        if self.help {
            return self.help_view(c);
        }
        let Some(view) = self.view.clone() else { return self.first_view(c) };
        if self.leaving {
            self.leave_view(c, &view);
        } else if let Some(since) = self.summary {
            self.summary_view(c, &view, since);
        } else if let Some(open) = self.detail.clone() {
            self.detail_view(c, &view, open.row());
        } else if self.menu {
            self.more_view(c, &view);
        } else if self.phone {
            self.phone_view(c, &view);
        } else {
            self.list_view(c, &view);
        }
        if self.ask.is_some() {
            self.ask_view(c);
        }
    }

    /// Before the first look has ended.
    fn first_view(&mut self, c: &mut Canvas) {
        let w = c.grid.w;
        let high = if self.phone { 0 } else { street::high(c.grid.h) };
        if high > 0 {
            // The windows are where they will be, still dark.
            let end = if w >= SPLIT { list::width(w) } else { w } - 2;
            self.street(c, None, c.grid.h - 2, end, high);
        }
        if self.error.is_none() && !self.phone {
            c.put_bold(0, 2, &self.first_words(true).0, Color::Plain);
            return self.footer(c, vec![("q", tx("quit").into())]);
        }
        c.put_bold(0, 2, tx("MY AGENTS"), Color::Head);
        let mut y = 2;
        if self.error == Some(Trouble::Closed) && !self.phone {
            c.put(y, 2, Section::Idle.mark(), Color::Dim);
            c.put_bold(y, 4, tx("Paseo is not running"), Color::Plain);
            y += 1;
            for (text, color) in [
                (tx("Open the Paseo app or run: paseo start"), Color::Plain),
                (tx("Your agents will appear here once it is running."), Color::Dim),
            ] {
                for line in wrapped(4, text, 3, w) {
                    c.put(y, 4, &line, color);
                    y += 1;
                }
            }
            return self.footer(c, vec![("q", tx("quit").into())]);
        }
        let (text, color) = self.first_words(!self.phone);
        if self.phone {
            return self.phone_first(c, &text, color, self.error.is_some());
        }
        for (i, line) in wrapped(2, &text, 6, w).iter().enumerate() {
            c.put(y + i as i32, 2, line, color);
        }
        let again = self.error.map(|_| ("r", tx("try again").into()));
        self.footer(c, again.into_iter().chain([("q", tx("quit").into())]).collect());
    }

    /// Why there is nothing to see yet. `keys`: r tries again.
    fn first_words(&self, keys: bool) -> (String, Color) {
        match self.error {
            Some(Trouble::Missing) if keys => {
                (tx("Nothing to watch yet: Claude Code, Codex, OpenCode, omp and Paseo were not found here. Install one, then press r. To look around first, run: whodo --demo").into(), Color::Plain)
            }
            Some(Trouble::Missing) => {
                (tx("Nothing to watch yet: Claude Code, Codex, OpenCode, omp and Paseo were not found here. Install one, then try again. To look around first, run: whodo --demo").into(), Color::Plain)
            }
            Some(Trouble::Closed) => {
                (format!("{}. {}", tx("Paseo is not running"), tx("Open the Paseo app or run: paseo start")), Color::Plain)
            }
            Some(_) => (format!("! {}", tx("Paseo is not responding. Retrying automatically.")), Color::Bad),
            None => (tx("Loading your agents…").into(), Color::Plain),
        }
    }

    /// The news of the moment in a window of `w` columns, unless a question is in front: what failed, else what was done.
    fn told(&mut self, w: i32) -> Option<(String, Color)> {
        if self.ask.is_some() {
            return None;
        }
        if let Some(failure) = self.failures.front() {
            self.seen.get_or_insert_with(clock::mono);
            let is_list = !self.help && !self.leaving && self.summary.is_none() && self.detail.is_none() && !self.menu;
            // On a phone it moves away with the page.
            let in_sight = is_list && self.folder.is_none() && (!self.phone || self.query.is_empty() && self.top == 0);
            // The first sentence there tells it, if nothing matters more; of several it may have no room for all names.
            let first = if self.phone { 5 * (w - 20) } else { w - 14 } - wide(&tf!("All dark, but %s.", ""));
            let is_whole = !failure.is_several() || failure.text(first, false) == failure.text(i32::MAX, false);
            let is_told = |view: &Arc<View>| self.verdict(view, 0).about == street::About::Ended;
            if !(in_sight && is_whole && failure.is_end() && self.view.as_ref().is_some_and(is_told)) {
                let lines = if self.phone || failure.is_several() { 3 } else { 1 }; // there is one more, for words break early
                return Some((format!("! {}", failure.text(lines * (w - 4) - 2, false)), Color::Bad));
            }
        }
        let (sign, color) = if self.said_well { ("✓", Color::Ok) } else { ("!", Color::Bad) };
        (clock::mono() < self.said_until).then(|| (format!("{sign} {}", self.said), color))
    }

    /// Key hints as (key, what it does), on the last line. When room is short the later ones drop out, but neither the very last
    /// nor how to leave.
    fn footer(&mut self, c: &mut Canvas, mut keys: Vec<(&'static str, String)>) {
        let (h, w) = (c.grid.h, c.grid.w);
        if let Some((text, color)) = self.told(w) {
            let lines = wrapped(2, &text, 4, w);
            let top = h - lines.len() as i32;
            self.zones.retain(|(line, ..)| *line < top);
            for (y, line) in (top..).zip(lines) {
                c.grid.clear_row(y);
                c.put_bold(y, 2, &line, color);
            }
            return;
        }
        let width = |(key, text): &(&str, String)| wide(key) + 1 + wide(text);
        while 2 + keys.iter().map(|key| width(key) + 3).sum::<i32>() - 3 > w - 1
            && let Some(last) = keys[..keys.len() - 1].iter().rposition(|(key, _)| *key != "q").or((keys.len() > 1).then_some(0))
        {
            keys.remove(last);
        }
        let mut x = 2;
        for hint in &keys {
            let (key, text) = hint;
            c.put_bold(h - 1, x, key, Color::Head);
            c.put(h - 1, x + wide(key) + 1, text, Color::Dim);
            let end = x + width(hint);
            let pressed = match *key {
                "" => None, // not yet
                "Enter" => Some(Key::Enter),
                "Esc" => Some(Key::Esc),
                "↓" => Some(Key::PageDown),
                "↑↓" => None,
                key => Some(Key::Char(key.chars().next().unwrap_or(' '))),
            };
            self.zones.extend(pressed.map(|pressed| (h - 1, x - 1, end + 1, Hit::Key(pressed))));
            x = end + 3;
        }
    }

    /// Draw lines `w` columns wide, scrolled to fit; returns which ones are in sight. `links`: lines that lead to an agent.
    fn page(
        &mut self,
        c: &mut Canvas,
        lines: Vec<Parts>,
        links: &[(usize, String)],
        mut keys: Vec<(&'static str, String)>,
        w: i32,
    ) -> std::ops::Range<usize> {
        if self.phone {
            let view = self.view.clone();
            return self.phone_page(c, view.as_deref(), lines, links);
        }
        let h = c.grid.h;
        let (room, count) = (h - 2, lines.len() as i32);
        self.scroll = self.scroll.min(count - room).max(0);
        for (y, parts) in lines.iter().skip(self.scroll as usize).take(room as usize).enumerate() {
            c.parts(y as i32, parts);
        }
        if count > room {
            let left = count - room - self.scroll;
            let text = if left > 0 { tf!("↓ PgDn, %d more", left) } else { tx("↑ PgUp for more").into() };
            c.put_right(h - 2, w - 2, &text, Color::Dim);
        }
        if !self.help {
            keys.push(("?", tx("all keys").into()));
        }
        self.footer(c, keys);
        self.scroll as usize..(self.scroll + room) as usize
    }

    /// Whether there is something that `p` can bring to the front.
    fn has_place(a: &Agent) -> bool {
        !a.alone || a.process().is_some() && a.machine.as_deref().is_none_or(|name| name == tx("here"))
    }

    /// The hint for p, unless `agent_keys` has it already.
    fn visit_key(a: Option<&Agent>) -> Option<(&'static str, String)> {
        let a = a.filter(|a| !Self::asks_more(a) && Self::has_place(a))?;
        near(a).then(|| ("p", if a.alone { go_there(a) } else { tx("open in Paseo").into() }))
    }

    /// Hints for what can be done with an agent right now.
    fn agent_keys(&self, a: Option<&Agent>) -> Vec<(&'static str, String)> {
        // Nobody can reach one on a lost machine.
        let Some(a) = a.filter(|a| !a.lost) else { return vec![] };
        let more = Self::asks_more(a);
        let mut keys = vec![];
        if !self.requests(a).is_empty() {
            keys.push(("a", tx("allow or deny").into()));
        } else if more && near(a) && Self::has_place(a) {
            let text = match () {
                () if !a.alone => tx("answer in Paseo").into(),
                () if has_failed(a) => go_there(a),
                () => answer_there(a, tx("answer in its terminal")),
            };
            keys.push(("p", text));
        }
        if !a.takes_orders() {
            return keys; // nobody but its own terminal or app can talk to it
        }
        keys.push(("m", tx("message").into()));
        if is_at_it(a) {
            keys.push(("x", tx("stop").into()));
        }
        keys
    }

    /// The mark left of a name, for the few that deserve a look. Whoever may need the user has a place of its own.
    fn sign(&self, a: &Agent) -> Option<(&'static str, Color)> {
        if self.maybe(a) {
            return None;
        }
        if a.failing || a.stuck {
            return Some(("!", if a.failing { Color::Bad } else { Color::Wait }));
        }
        self.fresh.get(&a.id).filter(|until| **until > clock::mono()).map(|_| ("✓", Color::Ok))
    }

    /// The title line of a section, or None if it is empty. Hidden agents are counted, unseen results too.
    fn heading_of(&self, view: &View, section: Section, shown: &[&Agent], w: i32) -> Option<Parts> {
        let seen = shown.iter().filter(|a| self.section(a) == section).count();
        let ids: HashSet<&str> = shown.iter().map(|a| a.id.as_str()).collect();
        let is_hidden = |a: &&Agent| self.query.is_empty() && self.section(a) == section && !ids.contains(a.id.as_str());
        let hidden: Vec<&Agent> = view.now.agents.iter().filter(is_hidden).collect();
        if hidden.is_empty() && seen == 0 {
            return None;
        }
        let mut more = (seen + hidden.len()).to_string();
        if !hidden.is_empty() {
            more += &tf!("  %d hidden", hidden.len());
            let new = hidden.iter().filter(|a| a.new).count();
            if new > 0 {
                more += &tf!(", %d not viewed", new);
            }
            if w >= PHONE {
                more += tx(", i to show");
            }
        }
        Some(crate::canvas::heading(&section.title(), section.color(), &more, w))
    }

    /// What stands in the list when there is no agent to show.
    fn nobody(&self, view: &View, shown: &[&Agent]) -> Option<String> {
        if shown.is_empty() && !self.query.is_empty() {
            if !self.others(view).is_empty() {
                return None;
            }
            let query = &self.query;
            let phone = self.phone;
            return Some(if phone {
                tf!("Nothing matches “%s”.", query)
            } else {
                tf!("Nothing matches “%s”. Esc clears the search.", query)
            });
        }
        let quiet = view.now.agents.is_empty() && view.machines.iter().all(|m| m.problem.is_empty());
        quiet.then(|| crate::words::no_agents().into())
    }
}

/// Whether every word that is searched for stands in one of these.
fn speaks_of<'a>(query: &str, about: impl Iterator<Item = &'a str>) -> bool {
    query.trim().is_empty() || {
        let about = fold(&about.collect::<Vec<_>>().join(" "));
        fold(query).split_whitespace().all(|word| about.contains(word))
    }
}

/// By which words containers are found.
fn in_containers(all: &[Container]) -> impl Iterator<Item = &str> {
    let docker = (!all.is_empty()).then_some("Docker");
    docker.into_iter().chain(all.iter().flat_map(|c| [c.name.as_str(), &c.image, &c.project]))
}

/// Whether what `p` brings to the front can be seen from here: over SSH only what runs in tmux or Rex can.
fn near(a: &Agent) -> bool {
    static PLACE: std::sync::LazyLock<(bool, bool)> = std::sync::LazyLock::new(|| {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        (!set("SSH_CONNECTION") && !set("SSH_TTY"), set("TMUX") || set("REX_BLOCK"))
    });
    PLACE.0 || a.alone && PLACE.1
}

/// Where one without Paseo is answered, unless that is a terminal: its app, or OpenCode if no window of it is known.
fn app_of(a: &Agent) -> &str {
    if a.app.is_empty() && a.tool == "opencode" && a.pid.is_none() && a.near.is_empty() { "OpenCode" } else { &a.app }
}

fn go_there(a: &Agent) -> String {
    if a.app.is_empty() { tx("go to its terminal").into() } else { tf!("go to %s", &a.app) }
}

/// The same for one that waits; `terminal`: the words for one in a terminal.
fn answer_there(a: &Agent, terminal: &str) -> String {
    let app = app_of(a);
    if app.is_empty() { terminal.into() } else { tf!("answer in %s", app) }
}

fn too_small(h: i32, w: i32) -> bool {
    w < 32 || h < if w < PHONE { 12 } else { 10 }
}

fn below(left: i32) -> String {
    if left > 0 { tf!("↓ %d more", left) } else { tx("↑ more above").into() }
}

/// Lines of text that fit right of x.
fn wrapped(x: i32, text: &str, limit: usize, width: i32) -> Vec<String> {
    wrapped_in(x, text, limit, width.min(150))
}

fn wrapped_in(x: i32, text: &str, limit: usize, width: i32) -> Vec<String> {
    wrap(text, (width - x - 2).max(10) as usize, Some(limit))
}

/// In a window of `w` columns with room for two columns of a page: how wide each of them is.
fn beside(w: i32) -> Option<(i32, i32)> {
    const RIGHT: i32 = 84;
    (w >= 170).then_some((w - RIGHT - 3, RIGHT))
}

/// What was said, in `limit` lines right of x: in the lines that it has itself, if they fit, else one behind the other. The last
/// one says that there is more.
fn told(x: i32, text: &str, limit: usize, width: i32) -> Vec<String> {
    let mut lines = vec![];
    for line in text.lines() {
        // What follows an item stands behind its sign.
        let sign = line.split_once(' ').map_or("", |(sign, _)| sign);
        let digits = sign.strip_suffix(['.', ')']).unwrap_or("");
        let number = (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
        let indent = if sign == "·" || number { sign.chars().count() + 1 } else { 0 };
        let rest = &line[line.char_indices().nth(indent).map_or(0, |(i, _)| i)..];
        for (i, part) in wrapped_in(x + indent as i32, rest, usize::MAX, width).into_iter().enumerate() {
            lines.push(if i == 0 && indent > 0 { format!("{sign} {part}") } else { " ".repeat(indent) + &part });
        }
    }
    if lines.len() <= limit { lines } else { wrapped_in(x, text, limit, width) }
}

/// All of a request, line by line as it was written. Nothing is left out, and no line is wider than the screen. A line that
/// had to be broken goes on behind a sign, in columns where no text of the request can stand: a shell takes a line that ends
/// for something else.
fn whole(text: &str, width: i32) -> Vec<String> {
    colored(text, "", width).into_iter().map(|(line, _)| line).collect()
}

/// Whether it gave up, and waits for nothing but a look.
fn has_failed(a: &Agent) -> bool {
    a.question.is_empty() && a.doing == tx("Failed and stopped")
}

/// Whether there is something to stop. Paseo may still tell the last failure of one that works again.
fn is_at_it(a: &Agent) -> bool {
    a.group != Group::Idle && !(a.alone && has_failed(a))
}

/// The same in colors where it is an edit of files that came with its changes: what is new, and what goes.
fn colored(text: &str, tool: &str, width: i32) -> Vec<(String, Color)> {
    let is_change = tool == "edit" && text.contains("\n@@");
    let room = (width.min(150) - 4).max(10) as usize;
    let text = crate::text::visible(text);
    let color = |line: &str| match line.as_bytes().first() {
        Some(b'+') if is_change => Color::Ok,
        Some(b'-') if is_change => Color::Bad,
        Some(b'@') if is_change => Color::Dim,
        _ => Color::Plain,
    };
    // The sign may stand in the request itself; then it must not pass for this one.
    if !text.contains('↳') && text.split('\n').all(|line| crate::text::broken(line, room).len() == 1) {
        return text.split('\n').map(|line| (line.to_owned(), color(line))).collect();
    }
    let parts = |line| {
        let parts = crate::text::broken(line, room - 2).into_iter().enumerate();
        parts.map(move |(i, part)| (if i == 0 { "  " } else { "↳ " }.to_owned() + &part, color(line)))
    };
    text.split('\n').flat_map(parts).collect()
}

/// A message as it will be sent, spaces and all.
fn written(text: &str, width: i32) -> Vec<String> {
    crate::text::broken(text, (width.min(150) - 4).max(10) as usize)
}

fn text_lines(x: i32, lines: Vec<String>, color: Color) -> impl Iterator<Item = Parts> {
    lines.into_iter().map(move |line| vec![part(x, line, color)])
}
