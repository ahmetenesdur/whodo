//! What one look at a computer finds. `--json` prints it, and machines send it to each other.

use crate::lang::tx;
use crate::paths::base_name;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// When, which tool, on what.
pub type Step = (Option<String>, String, String);
/// What, CPU share, GB, seconds alive.
pub type Job = (String, f64, f64, f64);
/// A file, and the agents that changed it.
pub type Shared = (String, Vec<String>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Needs,
    Working,
    Waiting,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub tool: String,
    pub text: String,
    /// Whether `text` is surely all of it; only then it can be allowed.
    pub complete: bool,
    /// It is about to be, if nothing speaks against it for a few seconds.
    #[serde(default)]
    pub checking: bool,
    /// What Paseo is told to run when it is allowed, as JSON, so that nothing else can run than what `text` shows.
    #[serde(default)]
    pub input: String,
}

/// What is not as it should be with a container, or not yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    #[default]
    Fine,
    Starting,
    Unhealthy,
    /// It ends again and again, and Docker starts it anew.
    Restarting,
    Paused,
}

/// A container that runs in Docker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Container {
    pub name: String,
    pub image: String,
    pub health: Health,
    /// Seconds since it was started.
    pub age: f64,
    /// Share of the computer, and GB, as far as they are known.
    pub cpu: Option<f64>,
    pub mem: Option<f64>,
    /// The project that it was started for, if that is known.
    pub project: String,
    /// The names of the agents that use it. Not told where it stands with one of them.
    pub used_by: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub full: String,
    pub server: String,
    /// It runs without Paseo.
    pub alone: bool,
    /// The program: `omp`, `claude`, `codex`, `opencode` or what Paseo calls it.
    #[serde(default)]
    pub tool: String,
    pub pid: Option<i32>,
    /// Without `pid`: the processes on this computer that may be it, or the one of its app or of the window with its tab.
    #[serde(skip)]
    pub near: Vec<i32>,
    /// The app it is a chat in, if it is in no terminal.
    #[serde(default)]
    pub app: String,
    pub name: String,
    /// Its name is, or may be, only the beginning of what the user wrote.
    #[serde(default)]
    pub untitled: bool,
    pub project: String,
    pub group: Group,
    pub doing: String,
    pub stuck: bool,
    /// Nobody has opened its result yet, as Paseo or OpenCode tells.
    pub new: bool,
    /// Its window does not tell that, like the one of `opencode mini`, and any in a terminal that does not say whether it is in front.
    #[serde(default)]
    pub blind: bool,
    pub question: String,
    /// The question to the user that its last reply ended with, while nobody has written to it since. It is told when it is
    /// empty too: a server tells only what has changed.
    #[serde(default)]
    pub asks: String,
    /// When it asked that, by the clock of its computer, and for how many seconds it has gone on by itself since.
    #[serde(default)]
    pub asks_at: Option<String>,
    #[serde(default)]
    pub went_on: i64,
    /// When the user wrote to it last, by the same clock, if that is known.
    #[serde(default)]
    pub wrote: Option<String>,
    pub requests: Vec<Request>,
    pub ended: Option<String>,
    pub failing: bool,
    pub plan: Option<(i64, i64, String)>,
    /// What it has left undone of that list, the first of it: its turn is over, it has done something about the list since the user
    /// wrote to it, and the user has not broken it off.
    #[serde(default)]
    pub unfinished: Vec<String>,
    /// Whether its cost can be known.
    pub priced: bool,
    pub jobs: Vec<Job>,
    pub task: String,
    pub asked: String,
    pub model: String,
    pub thinking: Option<String>,
    pub found: bool,
    /// Paseo has closed it, for it had done nothing for an hour, or Paseo was closed itself. Told when it is not, too: a server
    /// tells only what has changed.
    #[serde(default)]
    pub closed: bool,
    pub cpu: f64,
    #[serde(default)]
    pub history: Vec<f64>,
    pub mem: f64,
    pub tools: Vec<String>,
    pub services: Vec<String>,
    pub steps: Vec<Step>,
    pub note: String,
    pub quiet: i64,
    pub context: i64,
    pub usd: Option<f64>,
    pub today: Option<f64>,
    pub subs_usd: Option<f64>,
    pub subagents: Vec<String>,
    pub subs_total: usize,
    pub shared: Vec<Shared>,
    /// What runs in Docker for it.
    #[serde(default)]
    pub containers: Vec<Container>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// Whose usage limits it uses up, by the name in `Snapshot::limits`, if that is known.
    #[serde(default)]
    pub limited_by: String,
    /// Whether it may stop to ask for a permission, if its mode is known.
    #[serde(default)]
    pub may_ask: Option<bool>,
    /// Whether it keeps its computer from going to sleep by itself.
    #[serde(default)]
    pub awake: Awake,
    /// It runs in an SSH connection and ends with that.
    #[serde(default)]
    pub over_ssh: bool,
    /// Its terminal can be shown at another computer: it is in tmux, or in such a connection.
    #[serde(default)]
    pub can_be_visited: bool,
    /// The app that it ends with once that is quit, if that is known; empty: it goes on without any.
    #[serde(default)]
    pub ends_with: Option<String>,
    /// It works in a folder that is emptied when its computer restarts.
    #[serde(default)]
    pub in_tmp: bool,
    /// Its machine cannot be reached now; this is the last that was known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
    /// The user has said that nothing is to be done on its machine.
    #[serde(skip)]
    pub watch_only: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Other {
    pub id: String,
    pub name: String,
    pub cpu: f64,
    pub mem: f64,
    #[serde(default)]
    pub history: Vec<f64>,
    pub jobs: Vec<Job>,
    /// Where this is Docker: all that runs in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub containers: Vec<Container>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// Its length in seconds.
    pub key: i64,
    pub tier: String,
    pub used: f64,
    pub resets: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub plan: String,
    pub windows: Vec<Window>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub name: String,
    pub accounts: Vec<Account>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Off {
    #[default]
    #[serde(rename = "")]
    No,
    #[serde(rename = "closed")]
    Closed,
    #[serde(rename = "missing")]
    Missing,
    /// It does not answer; its agents are those it told last.
    #[serde(rename = "broken")]
    Broken,
}

/// Whether an agent keeps its computer awake while it works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Awake {
    #[default]
    No,
    /// With a gap now and then in which the computer can fall asleep.
    Barely,
    Yes,
}

/// When a computer goes to sleep by itself, unless something keeps it awake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Nap {
    #[default]
    Unknown,
    Never,
    /// So many minutes after somebody used it last.
    After(i64),
    /// Once its display is off, which does not happen by itself.
    Dark,
    /// Not until the user ends what keeps it awake for that very reason, like `caffeinate -i`.
    Kept,
}

/// What closing its lid does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lid {
    /// It has none, or it is closed already.
    #[default]
    None,
    Unknown,
    Sleeps,
    Stays,
}

/// What may stop a computer while its user is away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rest {
    pub nap: Nap,
    pub lid: Lid,
    /// How full its battery is, in percent, and for how many minutes, while it runs on it.
    pub battery: Option<(i64, Option<i64>)>,
    /// Other programs that keep it awake now.
    pub held: Vec<String>,
}

/// An agent whose program is gone, while its log stops in the middle of its work.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cut {
    pub id: String,
    pub name: String,
    pub untitled: bool,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub machine: Option<String>,
    /// It ended with its Paseo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paseo: bool,
    /// When that was noticed.
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub time: String,
    pub cpu: f64,
    #[serde(default)]
    pub history: Vec<f64>,
    #[serde(default)]
    pub limits: Vec<Provider>,
    /// Whether omp is used on this computer.
    pub omp: bool,
    /// Why Paseo's agents are missing.
    pub off: Off,
    /// Programs that run, but do not tell about their sessions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mute: Vec<String>,
    /// Those of the last minutes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut: Vec<Cut>,
    /// Whether somebody who was at work before the connection was lost has not been found again yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    pub shared: Vec<Shared>,
    pub today: Option<f64>,
    pub hourly: Vec<f64>,
    pub mem_free: Option<i64>,
    pub disk_free: f64,
    pub disk_total: f64,
    #[serde(default)]
    pub rest: Rest,
    /// Whether Paseo tells its agents to go on when it starts again.
    #[serde(default)]
    pub resumes: bool,
    pub agents: Vec<Agent>,
    pub others: Vec<Other>,
    /// Seconds that its computer's clock is ahead of the one here, if that is more than a few.
    #[serde(skip)]
    pub ahead: i64,
}

/// Why there is no snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Paseo is not running: the user's choice, not a fault.
    Closed,
    /// Neither Paseo nor omp is there.
    Missing,
    /// Paseo does not answer, or not as expected.
    Broken,
}

/// Why there is nothing new from a computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The first look at it is on its way.
    Connecting,
    /// It answers, and there is nothing to see: no agent, and Paseo is closed or not there at all.
    Empty(String),
    /// It cannot be seen for now, and whodo goes on trying; with the words of ssh, if it had any.
    Gone(String, String),
    /// It stays so until the user does something: what it is, and what helps.
    Barred(String, String),
}

impl Problem {
    /// What it is, in few words.
    pub fn brief(&self) -> &str {
        match self {
            Problem::Connecting => tx("connecting…"),
            Problem::Empty(what) | Problem::Gone(what, _) | Problem::Barred(what, _) => what,
        }
    }

    /// With what helps, if the user has to do something, or else why it is so.
    pub fn text(&self) -> String {
        match self {
            Problem::Barred(what, more) | Problem::Gone(what, more) if !more.is_empty() => format!("{what}. {more}"),
            _ => self.brief().into(),
        }
    }
}

/// A computer, as it was seen last.
#[derive(Clone, Debug, Default)]
pub struct MachineLook {
    pub name: String,
    pub problem: Option<Problem>,
    /// What is known of it now. It stays for a moment after the connection is lost.
    pub look: Option<Arc<Snapshot>>,
    /// Until when it was seen, in seconds since 1970, and what there was: kept for as long as it cannot be seen.
    pub seen: Option<f64>,
    pub then: Option<Arc<Snapshot>>,
    /// What the user has said about it: it may be switched off, and nothing is to be done there.
    pub may_be_off: bool,
    pub watch_only: bool,
}

#[cfg(test)]
impl MachineLook {
    /// One for a test, with its problem in words; none if they are empty.
    pub fn of(name: &str, problem: &str, look: Option<Arc<Snapshot>>) -> MachineLook {
        let problem = match problem {
            "" => None,
            "connecting…" => Some(Problem::Connecting),
            "Paseo is not running" => Some(Problem::Empty(problem.into())),
            _ => Some(Problem::Gone(problem.into(), String::new())),
        };
        MachineLook { name: name.into(), problem, look, ..MachineLook::default() }
    }
}

impl MachineLook {
    /// Whether it answers, and there is nothing.
    pub fn is_empty(&self) -> bool {
        matches!(self.problem, Some(Problem::Empty(_)))
    }

    pub fn is_connecting(&self) -> bool {
        self.problem == Some(Problem::Connecting)
    }

    /// Whether nobody knows how its agents are now, for whatever reason.
    pub fn is_unseen(&self) -> bool {
        !self.is_empty() && (self.look.is_none() || self.problem.is_some())
    }

    /// The same where that matters: one that may be switched off and does not answer is as it should be. While whodo is still on its
    /// way there nobody knows that.
    pub fn is_missed(&self) -> bool {
        self.is_unseen() && !(self.may_be_off && matches!(self.problem, Some(Problem::Gone(..))))
    }

    /// The same after it was clear that it does not just take its time.
    pub fn is_ill(&self) -> bool {
        self.is_missed() && !self.is_connecting()
    }
}

/// What the screen draws: this computer, or, with `machines`, the agents of all of them.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub now: Snapshot,
    pub machines: Vec<MachineLook>,
}

impl View {
    /// The computers in it, with ` · name` behind what is said about them when there are several.
    pub fn computers(&self) -> Vec<(&Snapshot, String)> {
        if self.machines.is_empty() {
            return vec![(&self.now, String::new())];
        }
        self.machines.iter().filter_map(|m| Some((&**m.look.as_ref()?, format!(" · {}", m.name)))).collect()
    }
}

impl Agent {
    /// How much it has left undone of its own list.
    pub fn left(&self) -> usize {
        let left = |(done, all, _): &(i64, i64, String)| usize::try_from(all.saturating_sub(*done)).unwrap_or(0);
        self.plan.as_ref().filter(|_| !self.unfinished.is_empty()).map_or(0, left)
    }

    /// ` · server` behind a name when there are several machines.
    pub fn at_machine(&self) -> String {
        self.machine.as_ref().map(|m| format!(" · {m}")).unwrap_or_default()
    }

    /// Its name, with what tells it from others of this name on its computer.
    pub fn called(&self, all: &[Agent]) -> String {
        let same = || all.iter().filter(|a| a.name == self.name && a.machine == self.machine);
        if same().count() <= 1 {
            self.name.clone()
        } else if same().filter(|a| a.project == self.project).count() <= 1 {
            format!("{} ({})", self.name, self.project)
        } else {
            format!("{} ({}, {})", self.name, self.project, base_name(&self.id))
        }
    }

    /// Its name where others may read it, as on a locked screen. Without a title that is its project, for the name is what
    /// the user wrote first.
    pub fn title(&self) -> &str {
        if self.untitled { &self.project } else { &self.name }
    }

    /// Whether something would be lost if it ended now.
    pub fn is_going(&self) -> bool {
        self.group != Group::Idle && self.doing != tx("Failed and stopped")
    }

    /// Whether whodo can answer it, write to it and stop it: Paseo and the server of OpenCode take orders, unless the user has
    /// said that nothing is to be done on its machine.
    pub fn takes_orders(&self) -> bool {
        self.is_served() && !self.watch_only
    }

    fn is_served(&self) -> bool {
        !self.alone || self.tool == "opencode"
    }

    /// Whether its program tells when somebody has looked at its result.
    pub fn is_watched(&self) -> bool {
        self.is_served() && !self.blind
    }

    /// Whether the user may not have seen how it ended, there where it runs: OpenCode tells whether a result was opened, and Paseo
    /// once nothing goes on any more.
    pub fn is_unseen(&self) -> bool {
        self.new || !self.is_watched() || !self.alone && self.group != Group::Idle
    }

    /// How many seconds ago it asked what it asks.
    pub fn asked_ago(&self) -> i64 {
        self.quiet + self.went_on
    }

    /// A number that stands for its question, another one each time that it asks: with that, not with its words, is noted what the
    /// user knows.
    pub fn question_id(&self) -> Option<u64> {
        (!self.asks.is_empty()).then(|| number((&self.full, &self.asks, &self.asks_at)))
    }

    /// The same for what it has left undone since the user wrote to it.
    pub fn rest_id(&self) -> Option<u64> {
        (self.left() > 0).then(|| number((&self.full, self.left(), &self.unfinished, &self.wrote)))
    }

    /// What it leaves the user with: its question, and what is left on its list.
    pub fn endings(&self) -> impl Iterator<Item = u64> {
        self.question_id().into_iter().chain(self.rest_id())
    }

    /// The process on this computer that leads to where it is answered.
    pub fn process(&self) -> Option<i32> {
        // OpenCode tells which window has a tab of it.
        let known = |near: &[i32]| !self.app.is_empty() || self.tool == "opencode" && near.len() == 1;
        self.pid.or_else(|| self.near.first().copied().filter(|_| known(&self.near)))
    }
}

fn number(what: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    hasher.finish()
}

impl Other {
    pub fn at_machine(&self) -> String {
        self.machine.as_ref().map(|m| format!(" · {m}")).unwrap_or_default()
    }
}

/// A sum that is 0 without anything to add; Rust's own is -0, which prints as `-0`.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(0.0, |all, v| all + v)
}

#[cfg(test)]
mod tests {
    use crate::demo;

    #[test]
    fn how_much_is_left() {
        let mut a = demo::view(false, &Default::default()).now.agents.remove(0);
        // Another computer may tell any numbers.
        for (plan, steps, left) in [
            (Some((3, 5)), 2, 2),
            (Some((3, 5)), 0, 0),
            (Some((0, 40)), 12, 40),
            (Some((5, 3)), 1, 0),
            (Some((i64::MIN, i64::MAX)), 1, i64::MAX as usize),
            (None, 1, 0),
        ] {
            (a.plan, a.unfinished) = (plan.map(|(done, all)| (done, all, String::new())), vec!["x".into(); steps]);
            assert_eq!((a.left(), a.rest_id().is_some()), (left, left > 0), "{plan:?} {steps}");
        }
    }
}
