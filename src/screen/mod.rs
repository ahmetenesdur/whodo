//! The screen: what it shows and what the keys do. It only decides; whatever reaches the world outside is a `Task` for
//! `app` to carry out.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use indexmap::{IndexMap, IndexSet};

use crate::act::Outcome;
use crate::canvas::{Canvas, Color, Parts, part, wide};
use crate::lang::{Lang, ago, lasted, tx};
use crate::model::{Agent, Container, Cut, Group, Job, MachineLook, Off, Other, Request, Trouble, View, sum};
use crate::state::{SORTS, State};
use crate::text::{fold, shorten, wrap};
use crate::{clock, tf, words};
use field::Field;

mod details;
mod field;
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
    /// It has stopped with something left on its own list, and the user may not know that yet.
    Unfinished,
    Idle,
}

impl Section {
    const ALL: [Section; 6] = [Section::Needs, Section::Maybe, Section::Working, Section::Waiting, Section::Unfinished, Section::Idle];

    fn label(self) -> &'static str {
        match self {
            Section::Needs => tx("NEEDS YOU"),
            Section::Maybe => tx("MAY NEED YOU"),
            Section::Working => tx("WORKING"),
            Section::Waiting => tx("WAITING"),
            Section::Unfinished => tx("LEFT UNFINISHED"),
            Section::Idle => tx("IDLE"),
        }
    }

    fn color(self) -> Color {
        match self {
            Section::Needs => Color::Bad,
            Section::Maybe => Color::Wait,
            Section::Working => Color::Ok,
            // Amber would call the user, and it does not wait for him.
            Section::Waiting => Color::Plain,
            Section::Unfinished => Color::Thread,
            Section::Idle => Color::Dim,
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Section::Needs => "▲",
            Section::Maybe => "?",
            Section::Working => "●",
            Section::Waiting => "◐",
            Section::Unfinished => "◕",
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
    WordLeft,
    WordRight,
    PageUp,
    PageDown,
    Home,
    End,
    /// Delete the letter behind the cursor, the word before it, and everything before or behind it.
    Delete,
    DeleteWord,
    DeleteBefore,
    DeleteBehind,
    /// A tap on what throws the whole text away.
    Clear,
    Tap(i32, i32),
    /// Lines that the wheel turned down.
    Wheel(i32),
    Paste(String),
    Resize,
    /// The user turned to this window, or away from it.
    Look,
    Away,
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
    /// Out of it again.
    Back,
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

/// What is selected, whether a key did that, the opened group, and the first line in sight.
type Place = (Option<String>, bool, Option<Folder>, i32);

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
    pub text: Field,
    pub request: Option<Request>,
    pub allow: bool,
    /// Which one of several requests.
    place: String,
    /// A message that fits, for as long as nothing else is typed.
    offer: Option<String>,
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

    /// What would be sent now: what is typed, else the message that is offered.
    fn words(&self) -> &str {
        if self.text.is_empty() { self.offer.as_deref().unwrap_or_default() } else { &self.text }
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
        if self.agent.group == Group::Idle || has_failed(&self.agent) {
            tx("Your message starts it again")
        } else if self.joins() {
            tx("Does not interrupt its work")
        } else {
            tx("It reads this after its turn")
        }
    }
}

/// An agent on another computer whose terminal the user wants to see.
#[derive(Clone, Debug)]
pub struct Visit {
    pub id: String,
    pub machine: String,
    pub pid: i32,
    /// He sits somewhere else than at this computer.
    pub is_held: bool,
    pub trip: Arc<Trip>,
}

/// How far he is on his way there.
#[derive(Debug, Default)]
pub struct Trip {
    /// He has turned to something else meanwhile, and nothing may open before his eyes any more.
    pub is_over: AtomicBool,
    /// The ssh that shows that terminal, while it runs. Held while one is started, so that none is overlooked.
    pub ssh: Mutex<Option<i32>>,
}

impl Trip {
    pub fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Acquire)
    }

    pub fn ssh(&self) -> MutexGuard<'_, Option<i32>> {
        self.ssh.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

/// How a visit has ended.
#[derive(Debug)]
pub enum Arrival {
    /// He sees it now in a window here: where that is, and its pane if it is in tmux.
    There(String, Option<String>),
    /// tmux has opened a window for it, in which it may still fail.
    Opened,
    /// He was there and is back.
    Back,
    Failed(String),
    /// He did not want it any more.
    GivenUp,
}

/// What reaches the world outside.
#[derive(Clone, Debug)]
pub enum Task {
    /// Carry out what the user confirmed, and tell `Screen::acted`.
    Act(Box<Ask>, Vec<String>),
    /// Bring the terminal of a process to the front, and tell `Screen::went`.
    GoTo(i32),
    /// Show the terminal of an agent on another computer, and tell `Screen::visited`.
    Visit(Box<Visit>),
    /// Open a link; the text is what was said about it.
    Open(String, String),
    Notify(words::Notification),
    /// Look again now.
    Refresh,
    /// The same because the user wants it: also look for a computer that only he can have put right.
    Retry,
    /// The same, for a user who is about to leave: what keeps a computer awake is not looked at every time.
    Leave,
    /// Write down these choices.
    Save(Choice),
    /// Write down that the user looked at whodo now.
    Looked,
}

/// An order on its way: when the user confirmed it, whom for, and what is told until it has arrived.
struct Sent {
    at: f64,
    id: String,
    name: String,
    text: &'static str,
}

/// What can be done after an answer: a key, its words, and the agent that it is about.
struct Next {
    key: &'static str,
    text: String,
    id: String,
}

impl Next {
    fn of(key: &'static str, text: impl Into<String>, a: &Agent) -> Next {
        Next { key, text: text.into(), id: a.id.clone() }
    }
}

/// What of whodo itself can be wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Own {
    Settings,
    State,
}

/// What went wrong. It stays until a key was pressed in its sight.
#[derive(Clone)]
enum Failure {
    /// What the user confirmed could not be done.
    Act(String),
    /// These were gone in the middle of their work, all at once, and on the same computer.
    Cut(Vec<Cut>),
    /// So many agents of Paseo, on this computer or another, were at work when it was closed.
    Paseo(Option<String>, usize),
    /// Something about whodo itself. Nothing is lost if it begins anew.
    Own(Own, String),
}

/// Whether a computer has told so much within a minute that it would only hide what the others tell. All of it is on the screen.
/// `machine`: empty for what is about all of them together.
fn is_noisy(rung: &VecDeque<(f64, String)>, machine: &str) -> bool {
    machine != tx("here") && rung.iter().filter(|(at, who)| who == machine && clock::mono() - at < 60.0).count() >= 10
}

impl Failure {
    /// Whether it is about agents that are in no list any more.
    fn is_end(&self) -> bool {
        !matches!(self, Failure::Act(_) | Failure::Own(..))
    }

    /// The computer that it is about, if it is a single one.
    fn machine(&self) -> Option<String> {
        match self {
            Failure::Act(_) | Failure::Own(..) => None,
            Failure::Paseo(machine, _) => machine.clone(),
            Failure::Cut(ends) => ends[0].machine.clone(),
        }
    }

    /// Whether it names several of them.
    fn is_several(&self) -> bool {
        matches!(self, Failure::Cut(ends) if ends.len() > 1)
    }

    /// The same as a notification.
    fn notice(&self) -> words::Notification {
        let place = |machine: &Option<String>| machine.as_ref().map_or(String::new(), |name| format!(" · {name}"));
        // What the user wrote is nobody else's business, and others may read this, as on a locked screen.
        let named = |cut: &Cut| (if cut.untitled { &cut.project } else { &cut.name }).to_owned() + &place(&cut.machine);
        let (title, text) = match self {
            Failure::Act(text) | Failure::Own(_, text) => (text.clone(), String::new()),
            Failure::Cut(ends) if ends.len() == 1 => (named(&ends[0]), tx("Ended in the middle of its work").into()),
            Failure::Cut(ends) => {
                (tf!("%d agents ended in the middle of their work", ends.len()), ends.iter().map(named).collect::<Vec<_>>().join(", "))
            }
            Failure::Paseo(machine, 1) => (tx("Paseo was closed").to_owned() + &place(machine), tx("One of its agents was at work").into()),
            Failure::Paseo(machine, count) => {
                (tx("Paseo was closed").to_owned() + &place(machine), tf!("%d of its agents were at work", *count))
            }
        };
        (words::plainly(&title), words::plainly(&text))
    }

    /// In `room` columns, as far as that can be done with shorter names.
    fn text(&self, room: i32) -> String {
        let place = |machine: &Option<String>| machine.as_ref().map_or(String::new(), |name| format!(" · {name}"));
        let named = |cut: &Cut, room: i32| {
            let place = place(&cut.machine);
            let short = |text: &str, room: i32| shorten(text, (room - wide(&place)).max(8) as usize).into_owned();
            // What the user wrote may read like a sentence of its own.
            let name = if cut.untitled { format!("“{}”", short(&cut.name, room - 2)) } else { short(&cut.name, room) };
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
            Failure::Act(text) | Failure::Own(_, text) => text.clone(),
            Failure::Cut(ends) if ends.len() == 1 => {
                let text = |name: &str| tf!("%s ended in the middle of its work", name);
                text(&named(&ends[0], room - wide(&text(""))))
            }
            Failure::Cut(ends) => with_names(tf!("%d agents ended in the middle of their work", ends.len()), ends),
            Failure::Paseo(machine, 1) => tf!("Paseo%s was closed while %d of its agents was at work", place(machine), 1),
            Failure::Paseo(machine, count) => tf!("Paseo%s was closed while %d of its agents were at work", place(machine), *count),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Sort(usize),
    Idle(bool),
    Alerts(bool),
    Lang(Lang),
    /// The name of the cat.
    Cat(String),
    /// What the user has read.
    Read(Vec<u64>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    GoOn,
    Quit,
    /// Start again in another language.
    Speak(Lang),
    /// Start again, for the configuration was changed.
    Again,
    /// Show the demo instead.
    Demo,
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

/// `2 left: Ask for the key · Push it`
fn left_of(a: &Agent) -> String {
    tf!("%d left: %s", a.left(), a.unfinished.join(" · "))
}

fn ended_since(a: &Agent, since: f64) -> bool {
    a.ended.as_ref().is_some_and(|at| clock::moment(at) as f64 >= since)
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
    /// The first and the last row of the list in sight: where the page before and the next one begin.
    edges: Option<(String, String)>,
    /// The loads that the list is sorted by, and when they were taken last.
    loads: HashMap<String, f64>,
    weighed: f64,
    began: f64,
    detail: Option<Item>,
    /// On a phone: the opened group, the page More with the row that keys chose, and whether the selection has to be brought
    /// into sight.
    folder: Option<Folder>,
    menu: bool,
    choice: Option<usize>,
    show: bool,
    /// The user has scrolled away from it himself.
    rolled: bool,
    phone: bool,
    /// Where Tab went to, and since when that is shown: what Enter presses there, as a finger would.
    finger: Option<(Hit, Option<f64>)>,
    /// The terminal is one that passes on no taps, as far as is known; and whether the user goes by keys, for then the buttons name
    /// theirs.
    keys_only: bool,
    by_keys: bool,
    /// The overview that the open details were reached from, and how far it was scrolled.
    from: Option<(f64, i32)>,
    help: bool,
    /// What becomes of the agents when the user goes.
    leaving: bool,
    /// Start of the time that the open overview covers.
    summary: Option<f64>,
    scroll: i32,
    /// How far the pages below the open one were scrolled.
    below: Vec<i32>,
    query: Field,
    typing: bool,
    /// Where the user was before he searched, for when he gives it up.
    searched: Option<Place>,
    /// The name for the cat that is being typed.
    naming: Option<Field>,
    /// When the user touched the cat last.
    touched: Option<f64>,
    kept: State,
    /// The user's last look that was written down, and when that was.
    noted: f64,
    written: Option<f64>,
    /// What the last key did, shown for a moment.
    said: String,
    said_at: f64,
    said_until: f64,
    /// Of what he was warned before a message is lost, and when: the same again right after that does it. `armed`: the same, while
    /// the key after that is handled.
    warned: Option<(&'static str, f64)>,
    armed: Option<(&'static str, f64)>,
    /// What can be done next, told behind that.
    next: Option<Next>,
    is_next_shown: bool,
    /// The orders on their way.
    sent: Vec<Sent>,
    said_well: bool,
    ask: Option<Ask>,
    /// Permission requests answered here: they are not asked again while Paseo still lists them.
    /// False while the answer is still on its way.
    answered: HashMap<(Who, String), bool>,
    failures: VecDeque<Failure>,
    /// The ends that were told already.
    cut: HashSet<Cut>,
    /// The first line that the note at the bottom takes in this drawing.
    note: i32,
    /// Since when the first of them is shown.
    seen: Option<f64>,
    /// When the key that is handled next was pressed.
    pub pressed: Option<f64>,
    /// Messages that were given up or failed.
    drafts: HashMap<Who, Vec<(f64, Field)>>,
    /// Start of an absence not looked at yet.
    away: Option<f64>,
    /// When every absence began and ended.
    absences: Vec<(f64, f64)>,
    /// What the user has read of how agents ended, and what of that stands on the open page: it is read once that is left, for
    /// nothing may move under his eyes.
    read: HashSet<u64>,
    reading: HashSet<u64>,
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
    /// The line of the last tap.
    tapped: i32,
    moving: bool,
    /// What the user was told already, see `words::news`, and after how many looks: the first ones only find out how things
    /// are.
    urgent: HashSet<words::Matter>,
    /// What was told in the last minute: when, and about which computer.
    rung: VecDeque<(f64, String)>,
    /// Agent -> the permission requests that it had last.
    asked: HashMap<Who, HashSet<String>>,
    /// The machines that were seen at least once.
    met: HashSet<String>,
    looks: u8,
    /// The user is at this window, as far as the terminal tells.
    in_front: bool,
    /// The terminal shows something else for a while: that of an agent on another computer.
    pub is_lent: bool,
    /// Ends that were told on the screen alone, for the user was there.
    unheard: Vec<Failure>,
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
            edges: None,
            loads: HashMap::new(),
            weighed: clock::mono(),
            began: clock::mono(),
            detail: None,
            folder: None,
            menu: false,
            choice: None,
            show: false,
            rolled: false,
            phone: false,
            finger: None,
            // Paseo's app on a phone keeps the taps to itself.
            keys_only: std::env::var_os("PASEO_TERMINAL_ID").is_some(),
            by_keys: std::env::var_os("PASEO_TERMINAL_ID").is_some(),
            from: None,
            help: false,
            leaving: false,
            summary: None,
            scroll: 0,
            below: vec![],
            query: Field::default(),
            typing: false,
            searched: None,
            naming: None,
            touched: None,
            noted: kept.last,
            written: None,
            said: String::new(),
            said_at: 0.0,
            said_until: 0.0,
            warned: None,
            armed: None,
            next: None,
            is_next_shown: false,
            sent: vec![],
            said_well: true,
            ask: None,
            answered: HashMap::new(),
            failures: VecDeque::new(),
            cut: HashSet::new(),
            note: 0,
            seen: None,
            pressed: None,
            drafts: HashMap::new(),
            away: Some(kept.last).filter(|last| *last != 0.0 && now - last > AWAY),
            absences: Some((kept.last, now)).filter(|(left, back)| opened && *left != 0.0 && back - left > AWAY).into_iter().collect(),
            read: kept.read.iter().copied().collect(),
            reading: HashSet::new(),
            page: (None, false),
            welcome: kept.last == 0.0,
            groups: HashMap::new(),
            fresh: HashMap::new(),
            zones: vec![],
            before: None,
            tapped: -1,
            moving: false,
            urgent: HashSet::new(),
            rung: VecDeque::new(),
            asked: HashMap::new(),
            met: HashSet::new(),
            looks: 0,
            in_front: false,
            is_lent: false,
            unheard: vec![],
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

    /// Whether nothing would be lost if whodo began anew. `stays`: whether a computer is still among the user's then; what ended
    /// on another one he does not need to know, and it may tell of ends for as long as it is there.
    pub fn is_idle(&self, stays: impl Fn(&str) -> bool) -> bool {
        let typing = self.typing || self.naming.is_some() || self.ask.is_some();
        let is_gone = |failure: &Failure| {
            matches!(failure, Failure::Own(..))
                || failure.is_end() && failure.machine().is_some_and(|name| name != tx("here") && !stays(&name))
        };
        !typing && self.drafts.is_empty() && self.failures.iter().all(is_gone) && self.tasks.is_empty()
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

    /// How far its eyes are open, by what the first line says: narrow while it cannot see everyone, closed before the first look.
    fn lids(&self, about: Option<street::About>) -> street::Lids {
        match about {
            None => street::Lids::Closed,
            Some(street::About::Nothing) => street::Lids::Half,
            // If all is well it blinks at whoever comes back.
            Some(street::About::Nobody) => self.blink().map_or(street::Lids::Open, |(lids, _)| lids),
            Some(_) => street::Lids::Open,
        }
    }

    // ---- news from outside

    /// A look at the computers ended.
    pub fn looked(&mut self, found: Result<View, Trouble>) {
        let view = match found {
            Ok(view) => view,
            Err(why) => {
                return self.error = Some(why);
            }
        };
        (self.error, self.at) = (None, clock::mono());
        self.rung.retain(|(at, _)| clock::mono() - at < 60.0);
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
        let mut fresh: Vec<(&String, &words::Notification)> =
            now.iter().filter(|(key, _)| is_new(key)).map(|(key, told)| (&key.0, told)).collect();
        let mut held: HashSet<words::Matter> = HashSet::new();
        if self.is_watched() && self.looks >= 2 {
            // He sees it for himself. If he presses no key and does not turn away, he may have left his place.
            held.extend(now.iter().filter(|(key, _)| is_new(key)).map(|(key, _)| key.clone()));
        } else if self.kept.alerts && self.looks >= 2 {
            // What one computer is too loud for now is told later, if it still holds then, and not while nobody can know that.
            let is_loud = |machine: &String| {
                let is_lost = view.machines.iter().any(|m| m.name == *machine && m.is_unseen());
                is_lost || !view.machines.is_empty() && is_noisy(&self.rung, machine)
            };
            held.extend(now.iter().filter(|(key, _)| is_new(key) && is_loud(&key.0)).map(|(key, _)| key.clone()));
            fresh.retain(|(machine, _)| !is_loud(machine));
            // One of each computer first: none of them hides what another one tells.
            let mut turns: HashMap<&String, usize> = HashMap::new();
            let mut turn = |machine| {
                let turn = turns.entry(machine).or_default();
                *turn += 1;
                *turn
            };
            let mut fresh: Vec<_> = fresh.into_iter().map(|(machine, told)| (turn(machine), told, machine)).collect();
            fresh.sort_by_key(|(turn, ..)| *turn);
            // More nobody reads, but that there are more is told.
            let more = fresh.split_off(if fresh.len() > 5 { 4 } else { fresh.len() });
            for (_, told, machine) in fresh {
                self.rung.push_back((clock::mono(), machine.clone()));
                self.tasks.push(Task::Notify(told.clone()));
            }
            if !more.is_empty() {
                let names = more.iter().map(|(_, (title, _), _)| title.as_str()).collect::<Vec<_>>().join(", ");
                self.tasks.push(Task::Notify((tf!("%d more need you", more.len()), words::plainly(&names))));
            }
        }
        let away: Vec<_> = view.machines.iter().filter(|m| m.is_unseen()).collect();
        // Nobody knows whether those still wait.
        let unsure: HashSet<Who> = view.now.agents.iter().filter(|a| Self::may_need(a)).map(whose).collect();
        self.urgent.retain(|key| away.iter().any(|m| m.name == key.0) || unsure.contains(&(key.0.clone(), key.1.clone())));
        // Once it goes on, the next request is its first one again.
        let asking = |a: &&Agent| a.group == Group::Needs || Self::may_need(a);
        let here: HashSet<Who> = view.now.agents.iter().filter(asking).map(whose).collect();
        self.asked.retain(|who, _| here.contains(who) || away.iter().any(|m| m.name == who.0));
        self.urgent.extend(now.into_iter().map(|(key, _)| key).filter(|key| !held.contains(key)));
        self.met.extend(view.machines.iter().filter(|m| m.look.is_some()).map(|m| m.name.clone()));
        self.looks = self.looks.saturating_add(1);
        // What he has opened in Paseo or OpenCode he knows, also once it has gone on by itself and ends with the same. Not at the
        // first look: Paseo may tell a moment later that it is new.
        let viewed = |view: &View| -> Vec<u64> {
            let viewed = || view.now.agents.iter().filter(|a| !a.is_unseen());
            let questions = viewed().filter(|a| self.is_recent(a, a.asked_ago())).filter_map(Agent::question_id);
            questions.chain(viewed().filter(|a| self.is_recent(a, a.quiet)).filter_map(Agent::rest_id)).collect()
        };
        let before = self.view.as_deref().map(viewed).unwrap_or_default();
        let read = viewed(&view).into_iter().filter(|one| before.contains(one)).collect();
        self.learned(read);
        self.finished(&view);
        self.find_ends(&view);
        self.check_request(&view);
        self.weigh(&view);
        let was_lit = !self.needy().is_empty();
        self.view = Some(Arc::new(view));
        if was_lit && self.needy().is_empty() {
            self.touched = Some(clock::mono()); // the last light is out, and the cat blinks at the user
        }
        self.follow();
        self.show |= self.moved && !self.rolled; // the selected one may stand elsewhere now
        self.moving = true;
    }

    /// Whether the user is looking at this window: then he sees for himself what a notification would tell.
    fn is_watched(&self) -> bool {
        self.in_front && !self.is_lent && clock::now() - self.kept.last < 60.0
    }

    /// The user is here, so he knows what stands on the page now. `all`: it tells who needs him, and not only about one of them.
    fn knows(&mut self, all: bool) {
        let Some(view) = &self.view else { return };
        // Who writes to an agent or stops it is not told there whether it needs him. On a phone that has the whole page.
        let asked = self.ask.as_ref().filter(|ask| ask.kind == Kind::Permit).map(|ask| whose(&ask.agent));
        let is_covered = self.help || self.leaving || self.summary.is_some() || self.phone && self.ask.is_some();
        let open = self.detail.as_ref().filter(|_| !is_covered && self.scroll == 0); // at the top, as in the list
        let one = asked.or_else(|| open.and_then(|open| open.row().agent().map(whose)));
        let seen = |key: &words::Matter| all || one.as_ref().is_some_and(|(machine, id)| (machine, id) == (&key.0, &key.1));
        self.urgent.extend(words::news(view).into_iter().map(|(key, _)| key).filter(seen));
    }

    /// Whether the page tells who needs the user. That stands at its top.
    fn is_about_all(&self) -> bool {
        match () {
            () if self.help || self.phone && self.ask.is_some() => false,
            () if self.leaving || self.summary.is_some() => self.scroll == 0,
            // A phone shows only those who are searched for.
            () => self.detail.is_none() && self.folder.is_none() && !self.menu && (!self.phone || self.query.is_empty() && self.top == 0),
        }
    }

    /// Take the loads that the list is sorted by. They change at every look, and rows that trade places all the time can neither be
    /// read nor chosen. So this is done twice a minute, as the loads are those of half a minute, and not while the user moves among
    /// the rows. At the start, when there is little to go by, it is done sooner.
    fn weigh(&mut self, view: &View) {
        let now = clock::mono();
        if now - self.weighed >= (self.weighed - self.began).clamp(EVERY, 30.0) && clock::now() - self.kept.last > 5.0 {
            self.loads.clear();
            self.weighed = now;
        }
        let rows = view.now.agents.iter().map(Row::Agent).chain(view.now.others.iter().map(Row::Other));
        self.loads = rows.map(|row| (row.id().to_owned(), self.weight(row))).collect();
    }

    fn weight(&self, row: Row) -> f64 {
        self.loads.get(row.id()).copied().unwrap_or_else(|| row.load())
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
                    self.say_for(tx("It no longer asks for this. Nothing was sent"), true, 6.0);
                }
            }
        }
    }

    /// Whoever is gone in the middle of its work is in no list any more, so that is told by itself.
    fn find_ends(&mut self, view: &View) {
        let (mut new, mut of_paseo): (IndexMap<&Option<String>, Vec<Cut>>, IndexMap<&Option<String>, usize>) = Default::default();
        for cut in view.now.cut.iter().filter(|cut| !self.cut.contains(*cut)) {
            match cut.paseo {
                true => *of_paseo.entry(&cut.machine).or_default() += 1,
                false => new.entry(&cut.machine).or_default().push(cut.clone()),
            }
        }
        let mut ends: Vec<Failure> = of_paseo.into_iter().map(|(machine, count)| Failure::Paseo(machine.clone(), count)).collect();
        ends.extend(new.into_values().map(Failure::Cut));
        // What a computer told that is out of reach now, it may tell again.
        let is_away = |cut: &Cut| view.machines.iter().any(|m| m.is_unseen() && Some(&m.name) == cut.machine.as_ref());
        self.cut.retain(is_away);
        self.cut.extend(view.now.cut.iter().cloned());
        // Whoever pressed no key since that was told may have left his place.
        if !self.is_watched() {
            let ends = std::mem::take(&mut self.unheard).into_iter().filter(|_| self.kept.alerts);
            let unread: Vec<_> = ends.filter_map(|end| self.unread(end)).map(|end| Task::Notify(end.notice())).collect();
            self.tasks.extend(unread);
        }
        for end in ends {
            let machine = end.machine().unwrap_or_default();
            if self.kept.alerts && (view.machines.is_empty() || !is_noisy(&self.rung, &machine)) {
                match self.is_watched() {
                    true => self.unheard.push(end.clone()),
                    false => self.tasks.push(Task::Notify(end.notice())),
                }
            }
            self.rung.push_back((clock::mono(), machine));
            self.fail(end);
        }
    }

    /// What of an end nobody has read yet.
    fn unread(&self, end: Failure) -> Option<Failure> {
        let waits = |is_it: &dyn Fn(&Failure) -> bool| self.failures.iter().any(is_it);
        match end {
            Failure::Cut(mut ends) => {
                ends.retain(|cut| waits(&|failure| matches!(failure, Failure::Cut(all) if all.contains(cut))));
                (!ends.is_empty()).then_some(Failure::Cut(ends))
            }
            Failure::Paseo(machine, count) => {
                let is_there = waits(&|failure| matches!(failure, Failure::Paseo(other, _) if *other == machine));
                is_there.then_some(Failure::Paseo(machine, count))
            }
            _ => None,
        }
    }

    /// The user turns away from this window. He knows what stood in it, and of the ends the one that was told there.
    fn turns_away(&mut self, all: bool) {
        if !self.is_watched() {
            return;
        }
        self.knows(all);
        // The same as if a key had taken that one away.
        let told = self.seen.and_then(|_| self.failures.pop_front());
        let unheard = std::mem::take(&mut self.unheard).into_iter().filter_map(|end| self.unread(end)).collect();
        self.unheard = unheard;
        told.into_iter().for_each(|failure| self.failures.push_front(failure));
    }

    /// Tell it behind what is on the screen now. Ends that nobody has read yet are one message, or there would be no end of them.
    fn fail(&mut self, failure: Failure) {
        for waiting in self.failures.iter_mut().skip(1) {
            match (waiting, &failure) {
                (Failure::Cut(all), Failure::Cut(more)) if all[0].machine == more[0].machine => {
                    all.extend(more.iter().take(100_usize.saturating_sub(all.len())).cloned());
                    return;
                }
                (Failure::Paseo(known, count), Failure::Paseo(machine, more)) if known == machine => {
                    *count = (*count).max(*more);
                    return;
                }
                _ => {}
            }
        }
        self.failures.push_back(failure);
    }

    /// Tell something about whodo itself, or that what was told of that does not hold any more.
    pub fn note(&mut self, about: Own, text: Option<String>) {
        let is_it = |failure: &Failure| matches!(failure, Failure::Own(own, _) if *own == about);
        if self.failures.front().is_some_and(is_it) {
            self.seen = None;
        }
        self.failures.retain(|failure| !is_it(failure));
        self.failures.extend(text.map(|text| Failure::Own(about, text)));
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
            let read = self.reading.drain().collect();
            self.learned(read);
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

    /// Tell something for as long as it takes to notice and to read it, or until the next key.
    pub fn say(&mut self, text: impl Into<String>, well: bool) {
        let text = text.into();
        let seconds = (1.5 + text.chars().count() as f64 / 15.0).max(3.0);
        self.say_for(text, well, seconds);
    }

    fn say_for(&mut self, text: impl Into<String>, well: bool, seconds: f64) {
        let now = clock::mono();
        (self.said, self.said_well, self.said_at, self.said_until, self.next) = (text.into(), well, now, now + seconds, None);
    }

    /// Whether the user can leave now. A message that he has not sent would be lost, so he is told that first.
    pub fn may_leave(&mut self) -> bool {
        self.may(tx("Your unsent message would be lost. Once more to quit"))
    }

    fn may(&mut self, warning: &'static str) -> bool {
        if self.ask.as_ref().is_some_and(|ask| ask.kind == Kind::Message && !ask.text.trim().is_empty()) {
            self.answer(Key::Esc, clock::mono()); // it is kept as a draft
        }
        let now = clock::mono();
        let told = self.warned.take().or(self.armed.take());
        if self.drafts.is_empty() || told.is_some_and(|(text, at)| text == warning && now - at < 5.0) {
            return true;
        }
        // Nothing may stand where it is told.
        (self.ask, self.naming, self.typing) = (None, None, false);
        self.say(warning, false);
        self.warned = Some((warning, now));
        false
    }

    /// Keep what the user has written to an agent, and when. Something else that he has written to it may have come back, too.
    fn keep(&mut self, a: &Agent, at: f64, text: Field) {
        let all = self.drafts.entry(whose(a)).or_default();
        all.push((at, text));
        all.sort_by(|(at, _), (other, _)| at.total_cmp(other));
    }

    /// All of that in one text.
    fn kept(&mut self, a: &Agent) -> Option<Field> {
        let mut all = self.drafts.remove(&whose(a))?;
        if all.len() == 1 {
            return all.pop().map(|(_, text)| text); // the cursor is where he left it
        }
        Some(Field::from(all.iter().map(|(_, text)| &**text).collect::<Vec<_>>().join(" ").as_str()))
    }

    /// What he was warned of, as long as the next key may do it.
    fn warning(&self) -> Option<&'static str> {
        self.warned.filter(|(_, at)| clock::mono() - at < 5.0).map(|(text, _)| text)
    }

    /// Whom something was sent to without an answer yet.
    pub fn unconfirmed(&self) -> Option<String> {
        let names: IndexSet<&str> = self.sent.iter().map(|sent| sent.name.as_str()).collect();
        (!names.is_empty()).then(|| names.into_iter().collect::<Vec<_>>().join(", "))
    }

    /// Select one that is perhaps not among those searched for.
    fn select(&mut self, id: String) {
        (self.selected, self.moved, self.show, self.rolled) = (Some(id), true, true, false);
        let is_listed = |view: &Arc<View>| self.rows(view).iter().any(|row| Some(row.id()) == self.selected.as_deref());
        if !self.view.as_ref().is_some_and(is_listed) {
            self.query.clear();
        }
    }

    /// What was confirmed is done, or could not be done. A failure stays until a key was pressed in its sight.
    pub fn acted(&mut self, ask: Ask, outcome: Outcome) {
        let (name, done) = (&ask.agent.name, outcome == Outcome::Done);
        // Another one for the same agent may still be on its way.
        self.sent.retain(|sent| (sent.at, &sent.id) != (ask.at, &ask.agent.id));
        let text = match ask.kind {
            Kind::Permit if done => (if ask.allow { tx("Allowed: ") } else { tx("Denied: ") }).to_owned() + name,
            Kind::Permit if outcome == Outcome::Unknown && self.phone => {
                tf!("No confirmation, but %s may have received your answer. If it is still asking, try again", name)
            }
            Kind::Permit if outcome == Outcome::Unknown => {
                tf!("No confirmation, but %s may have received your answer. If it is still asking, press a to try again", name)
            }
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
            self.keep(&ask.agent, ask.at, ask.text);
        }
        if done {
            self.say(text, true);
            self.next = match ask.kind {
                // No alone does not tell it what to do instead.
                Kind::Permit if !ask.allow => Some(Next::of("m", tx("tell it why"), &ask.agent)),
                // The same one may ask for more.
                Kind::Permit => match self.find(&ask.agent.id).filter(|a| self.can_answer(a)) {
                    Some(a) => Some(Next::of("a", tx("its next request"), a)),
                    None => self.who_asks().map(|a| Next::of("a", tf!("next: %s", a.name.as_str()), a)),
                },
                _ => None,
            };
        } else {
            self.said_until = 0.0; // it is no longer on its way
            self.fail(Failure::Act(text));
        }
        self.tasks.push(Task::Refresh);
    }

    /// The terminal of an agent's process is in front now, or it is only known where that is.
    pub fn went(&mut self, pid: i32, there: bool, place: &str) {
        let text = if there { tf!("Switched to: %s", place) } else { tf!("It runs in %s", place) };
        self.say_for(text, there, if there { 5.0 } else { 12.0 });
        if there && !self.is_held() {
            // Now the user reads there what it asks. Of their own agents Paseo and OpenCode tell that themselves.
            let agents = self.view.iter().flat_map(|view| &view.now.agents);
            let agent = agents.filter(|a| is_here(a) && !a.is_watched() && a.process() == Some(pid)).find(|a| Self::has_place(a));
            self.learned(agent.into_iter().flat_map(Agent::endings).collect());
        }
    }

    /// What came of a visit to an agent on another computer. Where it is surely before the user's eyes he knows what it asks.
    pub fn visited(&mut self, visit: &Visit, arrival: &Arrival) {
        match arrival {
            Arrival::There(place, _) => self.say(tf!("Switched to: %s", place), true),
            Arrival::Opened => return self.say(tx("It opens in a new window of tmux"), true),
            Arrival::Back => self.said_until = 0.0,
            Arrival::Failed(why) => return self.say_for(why.as_str(), false, 12.0),
            Arrival::GivenUp => return self.say(tx("Another key was pressed, so whodo did not go there"), false),
        }
        let agent = self.view.iter().flat_map(|view| &view.now.agents).find(|a| a.id == visit.id);
        self.learned(agent.into_iter().flat_map(Agent::endings).collect());
    }

    /// The user knows this now, also in a whodo that is opened after this one.
    fn learned(&mut self, mut read: Vec<u64>) {
        read.retain(|one| self.read.insert(*one));
        if !read.is_empty() {
            self.tasks.push(Task::Save(Choice::Read(read)));
        }
    }

    /// whodo is closed, and with it the page that is open: what was read there.
    pub fn closed(&mut self) -> Vec<u64> {
        self.reading.drain().collect()
    }

    /// What these agents leave the user with stands in these lines of a page. Those that are whole in sight are read once it is left.
    fn saw(&mut self, seen: std::ops::Range<usize>, asked: impl IntoIterator<Item = (std::ops::Range<usize>, u64)>) {
        let whole = asked.into_iter().filter(|(lines, _)| seen.start <= lines.start && lines.end <= seen.end);
        self.reading.extend(whole.map(|(_, read)| read));
    }

    /// A link could not be opened; not told over news of a later key.
    pub fn not_opened(&mut self, text: &str) {
        if self.said == text {
            let is_paseo = text.starts_with(tx("Opening in Paseo: "));
            let text = if is_paseo { tx("Could not open Paseo on this computer") } else { tx("Could not open OpenCode on this computer") };
            self.say(text, false);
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
        let loads = (self.view.is_none() && self.error.is_none()).then(|| 1.0 - (now - self.began).fract());
        said.into_iter()
            .chain(stale)
            .chain(self.until_noted())
            .chain(blink)
            .chain(ready)
            .chain(loads)
            .fold(f64::INFINITY, f64::min)
            .max(0.01)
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
        // The latest results nobody looked at are shown too: they wait for the user, if not urgently. And a list that would be short
        // without them has the latest of all.
        const FEW: usize = 5;
        let waits = |a: &Agent| a.new || a.alone;
        let (mut idle, busy): (Vec<&Agent>, Vec<&Agent>) = view.now.agents.iter().partition(|a| a.group == Group::Idle);
        idle.sort_by_key(|a| (!waits(a), last(a)));
        let count = idle.iter().filter(|a| waits(a)).count().min(FEW).max(FEW.saturating_sub(busy.len()));
        let results: HashSet<&str> = idle.iter().take(count).map(|a| a.id.as_str()).collect();
        // An idle agent that still loads the machine is never hidden, and none disappears while it is looked at.
        let shown = |a: &&Agent| {
            a.group != Group::Idle
                || self.kept.idle
                || a.left() > 0 && self.is_recent(a, a.quiet)
                || !query.trim().is_empty()
                || a.cpu >= 2.0
                || results.contains(a.id.as_str())
                || self.asked_lately(a)
                || self.fresh.get(&a.id).is_some_and(|until| *until > now)
                || self.moved && self.selected.as_ref() == Some(&a.id)
        };
        let matches = |a: &&Agent| {
            let program = words::program(&a.tool);
            let stuck = if a.stuck { tx("may be stuck") } else { "" };
            let yarn = if self.section(a) == Section::Unfinished { tx("Left unfinished") } else { "" };
            let known = [a.name.as_str(), &a.doing, self.doing(a).0, &a.id, stuck, yarn]; // the id has the machine
            speaks_of(query, known.into_iter().chain(unseen(a, &program)))
        };
        let found = view.now.agents.iter().filter(shown).filter(matches);
        let mut found: Vec<(Section, &Agent)> = found.map(|a| (self.section(a), a)).collect();
        found.sort_by(|(section, a), (other, b)| {
            let place = |a: &Agent| view.machines.iter().position(|m| Some(&m.name) == a.machine.as_ref());
            let order = match self.sort(view) {
                1 => self.weight(Row::Agent(b)).total_cmp(&self.weight(Row::Agent(a))),
                2 => b.usd.unwrap_or(0.0).total_cmp(&a.usd.unwrap_or(0.0)),
                3 if place(a) != place(b) => place(a).cmp(&place(b)),
                // Sorted by name, idle ones still start with the latest to finish, behind those that are not idle.
                _ if a.group == Group::Idle && b.group == Group::Idle => last(a).cmp(&last(b)),
                _ if a.group == Group::Idle || b.group == Group::Idle => a.group.cmp(&b.group),
                _ => (&a.project, &a.name).cmp(&(&b.project, &b.name)),
            };
            // Those on a lost machine cannot be helped now.
            section.cmp(other).then(a.lost.cmp(&b.lost)).then(order).then_with(|| a.id.cmp(&b.id))
        });
        found.into_iter().map(|(_, a)| a).collect()
    }

    /// What an agent was found by, if that does not stand in its row. `seen`: what does.
    fn why_found(&self, a: &Agent, seen: &[&str]) -> Option<String> {
        let (query, seen) = (fold(&self.query), fold(&seen.join("\n")));
        let word = query.split_whitespace().find(|word| !seen.contains(word))?;
        unseen(a, &words::program(&a.tool)).find(|text| fold(text).contains(word)).map(str::to_owned)
    }

    /// What the list is sorted by; with one computer that is none to sort by.
    fn sort(&self, view: &View) -> usize {
        if view.machines.is_empty() { self.kept.sort % (SORTS - 1) } else { self.kept.sort }
    }

    /// The same in a word.
    fn sorted(&self) -> &'static str {
        let sort = self.view.as_ref().map_or(0, |view| self.sort(view));
        [tx("project and name"), tx("load"), tx("cost"), tx("machine")][sort]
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
        others.sort_by(|a, b| is_rest(a).cmp(&is_rest(b)).then(self.weight(*b).total_cmp(&self.weight(*a))));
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
        // One that may be switched off is no loss, nor are its agents.
        let is_expected = |a: &Agent| view.machines.iter().any(|m| Some(&m.name) == a.machine.as_ref() && !m.is_missed());
        Self::away(view).next().is_none() && Self::tells_all(view) && !agents.iter().any(|a| a.lost && !is_expected(a))
    }

    /// The machines that cannot be seen now. One without anything open lacks nothing.
    fn away(view: &View) -> impl Iterator<Item = &MachineLook> {
        view.machines.iter().filter(|m| m.is_missed())
    }

    /// Whether those that can be seen tell how all of their agents are.
    fn tells_all(view: &View) -> bool {
        let known = |s: &crate::model::Snapshot| s.mute.is_empty() && !s.missing && s.off != Off::Broken;
        known(&view.now) && view.machines.iter().filter(|m| !m.is_unseen()).filter_map(|m| m.look.as_deref()).all(known)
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

    /// The agents that finished since then, latest first; not those with a question that is still to be read, or with something
    /// left on their list.
    fn ended<'a>(&self, view: &'a View, since: f64) -> Vec<&'a Agent> {
        let is_done = |a: &Agent| a.group == Group::Idle && !self.asks(a) && a.left() == 0;
        let mut ended: Vec<&Agent> = view.now.agents.iter().filter(|a| is_done(a) && ended_since(a, since)).collect();
        ended.sort_by(|a, b| b.ended.cmp(&a.ended));
        ended
    }

    /// Those with something left on their list that stopped since then or not long ago, latest first.
    fn unfinished<'a>(&self, view: &'a View, since: f64) -> Vec<&'a Agent> {
        let is_late = |a: &Agent| self.is_recent(a, a.quiet) || !a.lost && ended_since(a, since);
        let has_left = |a: &&Agent| a.group == Group::Idle && a.left() > 0 && !self.asks(a) && is_late(a);
        let mut found: Vec<&Agent> = view.now.agents.iter().filter(has_left).collect();
        found.sort_by_key(|a| a.quiet);
        found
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

    /// Whether the user may not know this yet, neither here nor there where the agent runs.
    fn is_news(&self, a: &Agent, what: Option<u64>) -> bool {
        a.is_unseen() && what.is_some_and(|what| !self.read.contains(&what))
    }

    /// Whether the user was there for less than an hour since then. After that it is no news any more.
    fn is_recent(&self, a: &Agent, ago: i64) -> bool {
        !a.lost && self.here_since(clock::now() - ago as f64) < 3600.0
    }

    /// Whether it ended with a question that the user may not have read, or had done so when its machine was seen last.
    fn asks(&self, a: &Agent) -> bool {
        self.asked_lately(a) && self.is_news(a, a.question_id())
    }

    /// Whether it ended with a question that nobody has answered.
    fn is_open(&self, a: &Agent) -> bool {
        !a.lost && self.asked_lately(a)
    }

    /// After an hour nobody answers any more.
    fn asked_lately(&self, a: &Agent) -> bool {
        !a.asks.is_empty() && self.here_since(clock::now() - a.asked_ago() as f64) < 3600.0
    }

    /// Whether it has stopped with work left that the user may not know of. Its question would matter more.
    fn stops_early(&self, a: &Agent) -> bool {
        a.group == Group::Idle && self.is_recent(a, a.quiet) && !self.is_open(a) && self.is_news(a, a.rest_id())
    }

    /// What an agent does, and since when. One that has a question is not just done. Where nobody can look now, that is what it did
    /// last, and when that was.
    fn doing<'a>(&self, a: &'a Agent) -> (&'a str, Cow<'a, str>) {
        let (text, since) = words::split_time(&a.doing);
        if a.lost {
            let mut machines = self.view.iter().flat_map(|view| &view.machines);
            let seen = machines.find(|m| Some(&m.name) == a.machine.as_ref()).and_then(words::last_seen);
            return (if self.asks(a) { tx("Has a question") } else { text }, seen.map_or(since.into(), Cow::from));
        }
        match a.question.is_empty() && self.is_open(a) {
            true if a.went_on > 0 => (tx("Has a question"), ago(a.asked_ago()).into()),
            true => (tx("Has a question"), since.into()),
            false => (text, since.into()),
        }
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
            Group::Idle if self.stops_early(a) => Section::Unfinished,
            Group::Idle => Section::Idle,
        }
    }

    // ---- drawing

    pub fn draw(&mut self, c: &mut Canvas) {
        if self.blink().is_none() {
            self.touched = None; // its eyes are open again in what is drawn now
        }
        let before = std::mem::take(&mut self.zones);
        self.is_next_shown = false;
        self.paint(c);
        self.point_out(c);
        c.grid.focus.get_or_insert((0, 2)); // not wherever something has changed last
        if std::mem::take(&mut self.moving) && !before.is_empty() && before != self.zones {
            self.before = Some((before, clock::mono()));
        }
    }

    fn paint(&mut self, c: &mut Canvas) {
        let (h, w) = (c.grid.h, c.grid.w);
        if too_small(h, w) {
            // That the next q loses a message has to be told here, too.
            let warned = self.warning().map(|_| tx("q again loses draft"));
            if self.ask.is_none() && has_street(h, w) {
                self.only_street(c);
                if let Some(text) = warned {
                    c.grid.clear_row(0);
                    c.put_bold(0, 0, text, Color::Bad);
                }
                return;
            }
            let least = match () {
                () if self.ask.is_none() => "20×4",
                () if w >= PHONE => "76×10",
                () => "32×12",
            };
            // What helps comes first, as far as it has room: there may be one line, and a few columns.
            // The last column stays free.
            let fits = |texts: &[String]| texts.iter().find(|text| wide(text) < w).cloned().unwrap_or_else(|| "q".into());
            let first = warned.map_or_else(|| tf!("Needs %s", least), str::to_owned);
            let lines = [fits(&[first, least.into()]), fits(&[tx("q quits").into()]), tf!("Too small: %d×%d", w, h)];
            return (0..).zip(&lines).for_each(|(y, line)| c.put(y, 0, line, Color::Plain));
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
            self.build(c, &self.street(None, &[], 0, end, high), c.grid.h - 2);
        }
        if self.error.is_none() && !self.phone {
            c.put_bold(0, 2, &self.first_words(true).0, Color::Plain);
            return self.footer(c, vec![("q", tx("quit").into())]);
        }
        c.put_bold(0, 2, tx("AGENTS"), Color::Head);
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
            return self.phone_first(c, &text, color);
        }
        for (i, line) in wrapped(2, &text, 6, w).iter().enumerate() {
            c.put(y + i as i32, 2, line, color);
        }
        let demo = self.can_show_demo().then(|| ("d", tx("look around").into()));
        let again = self.error.map(|_| ("r", tx("try again").into()));
        self.footer(c, demo.into_iter().chain(again).chain([("q", tx("quit").into())]).collect());
    }

    /// Whether there is nothing at all to watch here: then whodo can still show what it would look like.
    fn can_show_demo(&self) -> bool {
        self.view.is_none() && self.error == Some(Trouble::Missing)
    }

    /// Why there is nothing to see yet. `keys`: r tries again.
    fn first_words(&self, keys: bool) -> (String, Color) {
        match self.error {
            Some(Trouble::Missing) => {
                let what = tx("Nothing to watch yet: Claude Code, Codex, OpenCode, omp and Paseo were not found here.");
                let how = if keys {
                    tx("Install one, and whodo finds it by itself. To look around first, with made-up agents, press d.")
                } else {
                    tx("Install one, and whodo finds it by itself. To look around first, there are made-up agents.")
                };
                (format!("{what} {how}"), Color::Plain)
            }
            Some(Trouble::Closed) => {
                (format!("{}. {}", tx("Paseo is not running"), tx("Open the Paseo app or run: paseo start")), Color::Plain)
            }
            Some(_) => (format!("! {}", tx("Paseo is not responding. Retrying automatically.")), Color::Bad),
            None => {
                // One that answers slowly looks no different from one that hangs, unless something moves.
                let waited = (clock::mono() - self.began) as i64;
                let time = if waited >= 3 { format!(" {}", lasted(waited)) } else { String::new() };
                (tx("Loading your agents…").to_owned() + &time, Color::Plain)
            }
        }
    }

    /// The news of the moment in lines for a window of this size, unless a question is in front: what failed, else what was done.
    fn told(&mut self, h: i32, w: i32) -> Option<(Vec<String>, Color)> {
        if self.ask.is_some() {
            return None;
        }
        // The next key may lose what he has written, so that is told before anything else.
        if let Some(text) = self.warning() {
            return Some((behind("!", text, 4, w), Color::Bad));
        }
        if let Some(failure) = self.failures.front() {
            self.seen.get_or_insert_with(clock::mono);
            let is_list = !self.help && !self.leaving && self.summary.is_none() && self.detail.is_none() && !self.menu;
            // On a phone it moves away with the page.
            let in_sight = is_list && self.folder.is_none() && (!self.phone || self.query.is_empty() && self.top == 0);
            // The first sentence there tells it, if nothing matters more; of several it may have no room for all names.
            let first = if self.phone { 5 * (w - 20) } else { w.min(240) - 14 } - wide(&tf!("All dark, but %s.", ""));
            let is_whole = !failure.is_several() || failure.text(first) == failure.text(i32::MAX);
            let is_told = |view: &Arc<View>| self.verdict(view, 0).about == street::About::Ended;
            if !(in_sight && is_whole && failure.is_end() && self.view.as_ref().is_some_and(is_told)) {
                // Of several all are named if they fit into half of the window. Words break early, so fewer columns may fill it.
                let most = if failure.is_several() { (h / 2).max(4) } else { [1, 4][usize::from(self.phone)] };
                let lines = |room: i32, limit: usize| behind("!", &failure.text(room), limit, w);
                let mut rooms = std::iter::once(i32::MAX).chain((1..=most).rev().map(|n| n * (w.min(150) - 6)));
                let fits = rooms.find(|room| lines(*room, usize::MAX).len() as i32 <= most);
                return Some((lines(fits.unwrap_or(w - 6), fits.map_or(4, |_| usize::MAX)), Color::Bad));
            }
        }
        let (sign, color) = if self.said_well { ("✓", Color::Ok) } else { ("!", Color::Bad) };
        if clock::mono() < self.said_until {
            return Some((behind(sign, &self.said, 4, w), color));
        }
        None
    }

    /// How many lines of a phone that takes, above the bar.
    fn news_lines(&mut self, h: i32, w: i32) -> i32 {
        self.told(h, w).map_or(i32::from(self.on_its_way().is_some()), |(lines, _)| lines.len() as i32)
    }

    /// What was sent and is not confirmed yet. That may take a while, and without this it would look as if nothing had been answered.
    fn on_its_way(&self) -> Option<String> {
        self.sent.last().filter(|_| self.ask.is_none()).map(|sent| format!("{} {}", Section::Waiting.mark(), sent.text))
    }

    /// Key hints as (key, what it does), on the last line. When room is short the later ones drop out, but neither the very last
    /// nor how to leave.
    fn footer(&mut self, c: &mut Canvas, mut keys: Vec<(&'static str, String)>) {
        let (h, w) = (c.grid.h, c.grid.w);
        self.note = h;
        if let Some((lines, color)) = self.told(h, w) {
            let top = h - lines.len() as i32;
            self.note = top;
            self.zones.retain(|(line, ..)| *line < top);
            let last = lines.last().map_or(0, |line| wide(line));
            for (y, line) in (top..).zip(lines) {
                c.grid.clear_row(y);
                c.put_bold(y, 2, &line, color);
            }
            let is_told = clock::mono() < self.said_until && self.failures.is_empty() && self.warning().is_none() && !self.help;
            let keys = self.next.as_ref().filter(|next| is_told && self.still_holds(next)).map(|next| vec![(next.key, next.text.clone())]);
            if let Some(keys) = keys.filter(|keys| 2 + last + 3 + width_of_keys(keys) < w - 1) {
                self.is_next_shown = true;
                self.keys_from(c, 2 + last + 3, &keys);
            }
            return;
        }
        let mut x = 2;
        if let Some(text) = self.on_its_way() {
            c.put_bold(h - 1, x, &text, Color::Plain);
            x += wide(&text) + 3;
        }
        while x + width_of_keys(&keys) > w - 1
            && let Some(last) = keys[..keys.len() - 1].iter().rposition(|(key, _)| *key != "q").or((keys.len() > 1).then_some(0))
        {
            keys.remove(last);
        }
        self.keys_from(c, x, &keys);
    }

    /// The same from column x on, where something else stands before them.
    fn keys_from(&mut self, c: &mut Canvas, mut x: i32, keys: &[(&'static str, String)]) {
        let h = c.grid.h;
        for hint in keys {
            let (key, text) = hint;
            c.put_bold(h - 1, x, key, Color::Head);
            c.put(h - 1, x + wide(key) + 1, text, Color::Dim);
            let end = x + width_of_keys(std::slice::from_ref(hint));
            let pressed = match *key {
                "" => None, // not yet
                "Enter" => Some(Key::Enter),
                "Esc" => Some(Key::Esc),
                "↓" => Some(Key::PageDown),
                "→" => Some(Key::Right),
                "← →" | "Tab" => None,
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
        self.in_sight(room)
    }

    /// Which lines of a page can be read, if it has so much room: a note may lie over the last ones.
    fn in_sight(&self, room: i32) -> std::ops::Range<usize> {
        self.scroll as usize..(self.scroll + room.min(self.note)) as usize
    }

    /// Whether there is something that `p` can bring to the front.
    fn has_place(a: &Agent) -> bool {
        !a.alone || if is_here(a) { a.process().is_some() } else { a.can_be_visited }
    }

    /// Whether `p` leads the user there from where he is. Whoever holds a phone sees no window of this computer, but what whodo
    /// shows in its own place.
    fn leads(&self, a: &Agent) -> bool {
        near(a) && (!self.is_held() || a.alone && !is_here(a))
    }

    /// The hint for p, unless `agent_keys` has it already.
    fn visit_key(&self, a: Option<&Agent>) -> Option<(&'static str, String)> {
        let a = a.filter(|a| !Self::asks_more(a) && Self::has_place(a))?;
        self.leads(a).then(|| ("p", if a.alone { go_there(a) } else { tx("open in Paseo").into() }))
    }

    /// Hints for what can be done with an agent right now.
    fn agent_keys(&self, a: Option<&Agent>) -> Vec<(&'static str, String)> {
        // Nobody can reach one on a lost machine.
        let Some(a) = a.filter(|a| !a.lost) else { return vec![] };
        let more = Self::asks_more(a);
        let mut keys = vec![];
        if a.takes_orders() && !self.requests(a).is_empty() {
            keys.push(("a", tx("allow or deny").into()));
        } else if more && self.leads(a) && Self::has_place(a) {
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

    /// Whether it asks for what can be allowed or denied here.
    fn can_answer(&self, a: &Agent) -> bool {
        !a.lost && !a.watch_only && a.takes_orders() && !self.requests(a).is_empty()
    }

    fn find(&self, id: &str) -> Option<&Agent> {
        self.view.as_ref()?.now.agents.iter().find(|a| a.id == id)
    }

    /// Whether the key still does what is told of it.
    fn still_holds(&self, next: &Next) -> bool {
        match next.key {
            "a" => self.find(&next.id).is_some_and(|a| self.can_answer(a)),
            _ => self.selected.as_ref() == Some(&next.id),
        }
    }

    /// The first in the list that does.
    fn who_asks(&self) -> Option<&Agent> {
        let view = self.view.as_ref()?;
        self.everybody(view).into_iter().find(|a| self.can_answer(a))
    }

    /// The keys of a page that tells who needs the user.
    fn page_keys(&self) -> Vec<(&'static str, String)> {
        let answer = self.who_asks().map(|_| ("a", tx("allow or deny").to_owned()));
        let is_ill = self.view.as_ref().is_some_and(|view| view.machines.iter().any(header::ill));
        let again = is_ill.then(|| ("r", tx("try again").to_owned()));
        [("Esc", tx("back").to_owned())].into_iter().chain(answer).chain(again).collect()
    }

    /// The mark left of a name, for the few that deserve a look. Whoever may need the user has a place of its own.
    fn sign(&self, a: &Agent) -> Option<(&'static str, Color)> {
        if self.maybe(a) {
            return None;
        }
        if a.failing || a.stuck {
            return Some(("!", if a.failing { Color::Bad } else { Color::Wait }));
        }
        let is_new = self.fresh.get(&a.id).is_some_and(|until| *until > clock::mono());
        (is_new && a.left() == 0).then_some(("✓", Color::Ok))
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
            let query = crate::text::visible(&self.query);
            let phone = self.phone;
            return Some(if phone {
                tf!("Nothing matches “%s”.", query)
            } else {
                tf!("Nothing matches “%s”. Esc clears the search.", query)
            });
        }
        let quiet = view.now.agents.is_empty() && view.machines.iter().all(|m| m.problem.is_none());
        quiet.then(|| crate::words::no_agents().into())
    }
}

/// Lines behind a sign: what goes on stands below the words, not below the sign.
fn behind(sign: &str, text: &str, limit: usize, w: i32) -> Vec<String> {
    let lines = wrapped(4, text, limit, w).into_iter().enumerate();
    lines.map(|(i, line)| format!("{} {line}", if i == 0 { sign } else { " " })).collect()
}

/// How many columns key hints take beside each other.
fn width_of_keys(keys: &[(&str, String)]) -> i32 {
    keys.iter().map(|(key, text)| wide(key) + 1 + wide(text) + 3).sum::<i32>() - 3
}

/// Whether every word that is searched for stands in one of these.
fn speaks_of<'a>(query: &str, about: impl Iterator<Item = &'a str>) -> bool {
    query.trim().is_empty() || {
        let about = fold(&about.collect::<Vec<_>>().join(" "));
        fold(query).split_whitespace().all(|word| about.contains(word))
    }
}

/// What an agent is found by that may not stand in its row: the project, the program, the tools and the containers.
fn unseen<'a>(a: &'a Agent, program: &'a str) -> impl Iterator<Item = &'a str> {
    [a.project.as_str(), program].into_iter().chain(a.tools.iter().map(String::as_str)).chain(in_containers(&a.containers))
}

/// How much of the room for the cat's name is taken.
fn used(name: &str) -> String {
    format!("{} / {}", wide(name), crate::state::LONGEST)
}

/// By which words containers are found.
fn in_containers(all: &[Container]) -> impl Iterator<Item = &str> {
    let docker = (!all.is_empty()).then_some("Docker");
    docker.into_iter().chain(all.iter().flat_map(|c| [c.name.as_str(), &c.image, &c.project]))
}

fn is_here(a: &Agent) -> bool {
    a.machine.as_deref().is_none_or(|name| name == tx("here"))
}

/// Whether what `p` brings to the front can be seen from here: over SSH only what runs in tmux or Rex can, or on another computer.
fn near(a: &Agent) -> bool {
    static PLACE: std::sync::LazyLock<(bool, bool)> = std::sync::LazyLock::new(|| {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        (!set("SSH_CONNECTION") && !set("SSH_TTY"), set("TMUX") || set("REX_BLOCK"))
    });
    PLACE.0 || a.alone && (PLACE.1 || !is_here(a))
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

/// Whether a window that is too small for anything else has room for the street and who needs the user.
fn has_street(h: i32, w: i32) -> bool {
    h > street::LOW && w >= 20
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

/// Whether there is something to stop. Paseo may still tell the last failure of one that works again, unless it has closed it.
fn is_at_it(a: &Agent) -> bool {
    a.group != Group::Idle && !(has_failed(a) && (a.alone || a.closed))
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

fn text_lines(x: i32, lines: Vec<String>, color: Color) -> impl Iterator<Item = Parts> {
    lines.into_iter().map(move |line| vec![part(x, line, color)])
}
