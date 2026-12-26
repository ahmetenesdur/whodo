//! whodo with made-up agents: to try the screen without any, and for screenshots. Nothing is read, and messaging or
//! stopping does nothing.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use crate::app::{Event, World};
use crate::lang::{ago, lasted, tx};
use crate::machine::merged;
use crate::model::{Account, Agent, Group, Job, MachineLook, Off, Other, Provider, Request, Snapshot, View, Window, sum};
use crate::screen::{EVERY, Task};
use crate::state::State;
use crate::{clock, tf};

/// Remembered from last time: the user was away for a while.
pub fn state() -> State {
    State { last: clock::now() - 2400.0, ..State::default() }
}

pub struct Demo {
    machines: bool,
    to: Option<mpsc::Sender<Event>>,
}

impl Demo {
    pub fn new(machines: bool) -> Demo {
        Demo { machines, to: None }
    }
}

impl World for Demo {
    fn start(&mut self, to: mpsc::Sender<Event>) {
        self.to = Some(to.clone());
        let machines = self.machines;
        std::thread::spawn(move || {
            while to.send(Event::Look(Ok(Box::new(if machines { several() } else { View { now: snapshot(), machines: vec![] } })))).is_ok()
            {
                std::thread::sleep(Duration::from_secs_f64(EVERY));
            }
        });
    }

    fn carry_out(&mut self, task: Task, _: f64) {
        if let (Task::Act(ask, _), Some(to)) = (task, &self.to) {
            let _ = to.send(Event::Acted(ask, true));
        }
    }

    fn leave(&mut self, _: f64) {}
}

fn at(seconds: i64) -> String {
    clock::stamp_of(clock::now() as i64 - seconds) + ".000Z"
}

/// A plausible load curve that ends at `level`.
fn wave(level: f64, swing: f64, speed: f64) -> Vec<f64> {
    const N: i32 = 240;
    let value = |i: i32| (level + swing * ((i as f64 / speed).sin() + 0.5 * (i as f64 / speed * 2.7 + 1.0).sin())).max(0.0);
    let last = value(N - 1);
    (0..N).map(|i| (value(i) + (level - last) * (i as f64 / N as f64).powi(6)).max(0.0)).collect()
}

fn agent(number: i32, name: &str, project: &str, group: Group, doing: impl Into<String>, quiet: i64) -> Agent {
    Agent {
        id: format!("{:07x}", 0xa1b2c3_i64 * (number as i64 + 3) % 0xfffffff),
        full: format!("demo-{number}"),
        server: "demo".into(),
        alone: false,
        pid: None,
        name: name.into(),
        project: project.into(),
        group,
        doing: doing.into(),
        stuck: false,
        new: false,
        question: String::new(),
        requests: vec![],
        ended: Some(at(quiet)),
        failing: false,
        plan: None,
        priced: true,
        jobs: vec![],
        task: String::new(),
        asked: String::new(),
        model: "claude-opus-5-6".into(),
        thinking: Some("high".into()),
        found: true,
        cpu: 0.0,
        history: vec![0.0; 240],
        mem: 0.3,
        tools: vec![],
        services: vec![],
        steps: vec![],
        note: String::new(),
        quiet,
        context: 84_000 + 9_000 * number as i64,
        usd: Some(0.0),
        today: Some(0.0),
        subs_usd: Some(0.0),
        subagents: vec![],
        subs_total: 0,
        shared: vec![],
        machine: None,
        lost: false,
    }
}

impl Agent {
    fn load(mut self, cpu: f64, mem: f64, speed: f64) -> Agent {
        (self.cpu, self.mem, self.history) = (cpu, mem, wave(cpu, cpu * 0.9, speed));
        self
    }

    fn cost(mut self, usd: f64) -> Agent {
        (self.usd, self.today) = (Some(usd), Some(usd * 0.8));
        self
    }

    fn says(mut self, note: &str) -> Agent {
        self.note = note.into();
        self
    }

    /// (seconds ago, tool, detail), latest first.
    fn steps(mut self, steps: &[(i64, &str, &str)]) -> Agent {
        self.steps = steps.iter().rev().map(|(ago, tool, detail)| (Some(at(*ago)), tool.to_string(), detail.to_string())).collect();
        self
    }
}

fn agents() -> Vec<Agent> {
    let push = "git push origin release/2.4";
    vec![
        Agent {
            question: push.into(),
            requests: vec![Request { id: "demo".into(), tool: "bash".into(), text: push.into(), complete: true }],
            ..agent(1, "Release notes for 2.4", "Shop", Group::Needs, tx("Needs your permission"), 95)
        }
        .cost(0.84)
        .says("The notes are ready. I need your permission to push the branch.")
        .steps(&[(95, "bash", push), (130, "write", "CHANGELOG.md")]),
        Agent {
            tools: vec![tx("Tests").into(), "Node".into()],
            plan: Some((3, 5, "Fix the two tests that still fail".into())),
            shared: vec![("api.ts".into(), vec!["Search results page".into()])],
            task: "Make the checkout work offline: keep the cart on the device, send the order once the connection is back, and \
                   never charge twice. Write the tests first."
                .into(),
            jobs: vec![
                (format!("{} · node vitest checkout", tx("Tests")), 9.4, 0.9, 8.0),
                ("node pnpm test checkout".into(), 0.3, 0.1, 9.0),
            ],
            ..agent(2, "Offline checkout", "Shop", Group::Working, tx("Running tests"), 8)
        }
        .load(9.7, 1.2, 7.0)
        .cost(6.42)
        .says(
            "The cart now survives a restart and the order is sent once. Two of the 48 tests still fail: both expect the old error \
             message. I am fixing the message, not the tests.",
        )
        .steps(&[
            (8, "bash", "pnpm test checkout"),
            (70, "edit", "src/checkout/queue.ts"),
            (95, "bash", "git diff --stat"),
            (150, "bash", "pnpm test checkout"),
            (290, "edit", "src/checkout/queue.ts"),
            (340, "grep", "sendOrder"),
            (420, "read", "src/checkout/api.ts"),
        ]),
        agent(3, "Search results page", "Shop", Group::Working, tx("Editing files"), 5)
            .load(0.7, 0.3, 8.0)
            .cost(3.18)
            .says("Results load as you scroll now. Next I keep the scroll position when someone comes back from a product.")
            .steps(&[(5, "edit", "src/search/results.tsx"), (48, "read", "src/search/useResults.ts"), (110, "bash", "pnpm test search")]),
        Agent {
            subagents: vec!["Dates".into(), "Plurals".into()],
            subs_total: 5,
            subs_usd: Some(7.7),
            plan: Some((3, 6, "Check dates and plurals".into())),
            ..agent(4, "Onboarding in Spanish", "Atlas", Group::Working, tx("Waiting for its subagents"), 40)
        }
        .load(1.6, 0.6, 9.0)
        .cost(12.9)
        .says("Three of five parts are translated. Dates and plurals are still being checked by two subagents.")
        .steps(&[(40, "wait", ""), (75, "task", "Dates"), (76, "task", "Plurals"), (300, "edit", "locales/es.json")]),
        Agent {
            alone: true,
            model: "gpt-6.3-astra".into(),
            ..agent(5, "Map tiles cache", "Atlas", Group::Working, tx("Reading code and logs"), 12)
        }
        .cost(1.07)
        .says("Old tiles are never deleted, so the cache only grows. I am looking for the place that should do it.")
        .steps(&[(12, "grep", "tileCache"), (31, "read", "src/map/cache.ts"), (64, "bash", "git log --oneline src/map")]),
        agent(6, "Crash on rotation", "Atlas", Group::Waiting, tx("Waiting for its background job"), 130)
            .load(2.2, 0.5, 11.0)
            .cost(4.55)
            .says("I can repeat the crash. A build with the fix is running. I'll test it on the tablet next.")
            .steps(&[(130, "bash", "pnpm build:android"), (190, "edit", "src/map/view.ts")]),
        Agent {
            stuck: true,
            ..agent(7, "Invoice PDF export", "Ledger", Group::Waiting, tf!("Turn ended, no jobs running (%s)", lasted(1500)), 1500)
        }
        .cost(2.31)
        .says("I started the export job and will continue when it reports back."),
        Agent { new: true, ..agent(8, "Tax rules for 2027", "Ledger", Group::Idle, tf!("Done, not viewed (%s)", ago(240)), 240) }
            .cost(5.6)
            .says("All 31 rules are in, each with its source. One needs a decision from you: rounding on split invoices."),
        Agent { new: true, ..agent(9, "Dark mode contrast", "Shop", Group::Idle, tf!("Done, not viewed (%s)", ago(1080)), 1080) }
            .cost(1.92)
            .says("All text now meets the 4.5:1 contrast target. I changed seven colors and left the layout alone."),
        agent(10, "Flaky login test", "Atlas", Group::Idle, tf!("Idle (%s)", ago(5400)), 5400)
            .cost(0.66)
            .says("It was a race in the test helper. Fixed, and it passed 200 runs in a row."),
    ]
}

fn other(name: &str, cpu: f64, mem: f64, jobs: &[(&str, f64, f64, f64)]) -> Other {
    let jobs: Vec<Job> = jobs.iter().map(|(name, cpu, mem, age)| (name.to_string(), *cpu, *mem, *age)).collect();
    Other { id: format!("other {name}"), name: name.into(), cpu, mem, history: wave(cpu, cpu * 0.7, 6.0), jobs, machine: None }
}

/// (hours of the window, percent, hours until it is reset)
fn account(name: &str, plan: &str, used: [(i64, f64, f64); 2]) -> Account {
    let window = |(hours, used, left)| Window { key: 3600 * hours, tier: String::new(), used, resets: clock::now() + 3600.0 * left + 60.0 };
    Account { name: name.into(), plan: plan.into(), windows: used.map(window).to_vec() }
}

fn snapshot() -> Snapshot {
    const HOURS: [f64; 24] =
        [2.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.4, 6.8, 9.9, 7.2, 3.1, 8.4, 11.6, 9.3, 5.2, 6.1, 3.3, 1.2, 0.0, 0.0, 0.0, 0.0];
    let agents = agents();
    let others = vec![
        other(tx("macOS file indexing (Spotlight)"), 11.2, 0.4, &[("mds_stores", 8.1, 0.2, 90000.0), ("mds", 3.1, 0.1, 90000.0)]),
        other(&format!("Xcode{}", tx(" (app)")), 6.3, 2.1, &[("Xcode", 6.3, 2.1, 8000.0)]),
        other(tx("Kernel and small jobs"), 7.4, 5.2, &[("WindowServer", 1.9, 0.3, 90000.0)]),
    ];
    let cpu = sum(agents.iter().map(|a| a.cpu).chain(others.iter().map(|o| o.cpu)));
    let now = clock::local(clock::now() as i64).hour as usize;
    let hourly: Vec<f64> = HOURS.iter().enumerate().map(|(i, usd)| if i <= now { *usd } else { 0.0 }).collect();
    let claude =
        vec![account("wo*", "Max 20x", [(5, 62.0, 2.0), (168, 81.0, 9.0)]), account("ho*", "Pro", [(5, 18.0, 4.0), (168, 35.0, 75.0)])];
    Snapshot {
        time: clock::wall(),
        cpu,
        history: wave(cpu, 14.0, 11.0),
        limits: vec![
            Provider { name: "Claude".into(), accounts: claude },
            Provider { name: "Codex".into(), accounts: vec![account("wo*", "plus", [(5, 12.0, 3.0), (168, 24.0, 130.0)])] },
        ],
        omp: true,
        off: Off::No,
        shared: vec![("src/checkout/api.ts".into(), vec!["Offline checkout".into(), "Search results page".into()])],
        today: Some(sum(hourly.iter().copied())),
        hourly,
        mem_free: Some(48),
        disk_free: 212.0,
        disk_total: 994.0,
        agents,
        others,
    }
}

/// The same agents on three computers, by project; a fourth cannot be reached.
fn several() -> View {
    let whole = snapshot();
    let mut looks = vec![];
    for (name, project, cpu, free, disk, today) in [
        (tx("here"), "Shop", 34.0, 48, 212.0, 31.2),
        ("studio", "Atlas", 58.0, 61, 1480.0, 24.9),
        ("frankfurt", "Ledger", 9.0, 37, 61.0, 9.4),
    ] {
        let here = project == "Shop";
        let look = Snapshot {
            cpu,
            history: wave(cpu, cpu * 0.5, 4.0 + name.len() as f64),
            mem_free: Some(free),
            disk_free: disk,
            today: Some(today),
            agents: whole.agents.iter().filter(|a| a.project == project).cloned().collect(),
            others: if here { whole.others[..2].to_vec() } else { vec![] },
            shared: if here { whole.shared.clone() } else { vec![] },
            ..whole.clone()
        };
        looks.push(MachineLook { name: name.into(), problem: String::new(), look: Some(Arc::new(look)) });
    }
    looks.push(MachineLook { name: "old-laptop".into(), problem: tx("not reachable, trying again").into(), look: None });
    merged(looks)
}
