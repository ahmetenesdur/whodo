//! whodo with made-up agents: to try the screen without any, and for screenshots. No agent is read or messaged; what the
//! user decides changes only the made-up ones.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::Duration;

use crate::act::Outcome;
use crate::app::{Event, Latest, World, show};
use crate::lang::{ago, lasted, tx};
use crate::machine::merged;
use crate::model::{
    Account, Agent, Awake, Container, Group, Health, Job, Lid, MachineLook, Nap, Off, Other, Problem, Provider, Request, Rest, Snapshot,
    View, Window, sum,
};
use crate::screen::{EVERY, Kind, Task};
use crate::state::State;
use crate::{clock, tf};

/// Remembered from last time: the user was away for a while.
pub fn state() -> State {
    State { last: clock::now() - 2400.0, ..State::default() }
}

/// What the user did with which agent last, and when; and how often the page before leaving was opened.
#[derive(Default)]
pub struct Orders {
    given: HashMap<String, (Kind, i64)>,
    leaving: usize,
}

pub struct Demo {
    machines: bool,
    orders: Arc<Mutex<Orders>>,
    latest: Latest,
    to: Option<mpsc::Sender<Event>>,
}

impl Demo {
    pub fn new(machines: bool) -> Demo {
        Demo { machines, orders: Arc::default(), latest: Latest::default(), to: None }
    }
}

impl World for Demo {
    fn name(&self) -> &'static str {
        "whodo --demo" // the plugin for Tern must not take it for the real one
    }
    fn start(&mut self, to: mpsc::Sender<Event>) {
        self.to = Some(to.clone());
        let (machines, orders, latest) = (self.machines, self.orders.clone(), self.latest.clone());
        std::thread::spawn(move || {
            while show(&latest, &to, Ok(view(machines, &orders.lock().unwrap()))) {
                std::thread::sleep(Duration::from_secs_f64(EVERY));
            }
        });
    }

    fn carry_out(&mut self, task: Task, _: f64) {
        let Some(to) = &self.to else { return };
        match task {
            Task::Act(ask, _) => {
                let mut orders = self.orders.lock().unwrap();
                orders.given.insert(ask.agent.full.clone(), (ask.kind, clock::now() as i64));
                show(&self.latest, to, Ok(view(self.machines, &orders)));
                let _ = to.send(Event::Acted(ask, Outcome::Done));
            }
            Task::Open(..) | Task::GoTo(_) | Task::Visit(_) => {
                let _ = to.send(Event::OnlyDemo);
            }
            Task::Leave => {
                let mut orders = self.orders.lock().unwrap();
                orders.leaving += 1;
                show(&self.latest, to, Ok(view(self.machines, &orders)));
            }
            Task::Notify(_) | Task::Refresh | Task::Retry | Task::Save(_) | Task::Looked => {}
        }
    }

    fn leave(&mut self, _: f64, _: Vec<u64>) {}
}

/// This long before the demo began: what is over does not move.
fn at(seconds: i64) -> String {
    static START: LazyLock<i64> = LazyLock::new(|| clock::now() as i64);
    stamp(*START - seconds)
}

fn stamp(at: i64) -> String {
    clock::stamp_of(at) + ".000Z"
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
        tool: "claude".into(),
        pid: None,
        name: name.into(),
        project: project.into(),
        group,
        doing: doing.into(),
        stuck: false,
        new: false,
        blind: false,
        question: String::new(),
        asks: String::new(),
        asks_at: None,
        went_on: 0,
        wrote: None,
        requests: vec![],
        ended: Some(at(quiet)),
        failing: false,
        plan: None,
        unfinished: vec![],
        priced: true,
        near: vec![],
        app: String::new(),
        jobs: vec![],
        task: String::new(),
        asked: String::new(),
        model: "claude-opus-5-6".into(),
        thinking: Some("high".into()),
        found: true,
        closed: false,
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
        containers: containers()
            .into_iter()
            .filter(|c| c.used_by.contains(&name.into()))
            .map(|c| Container { used_by: vec![], ..c })
            .collect(),
        limited_by: "Claude".into(),
        may_ask: Some(group == Group::Needs),
        awake: Awake::No,
        over_ssh: false,
        can_be_visited: false,
        ends_with: Some("Paseo".into()),
        in_tmp: false,
        machine: None,
        lost: false,
        watch_only: false,
        untitled: false,
    }
}

impl Agent {
    fn load(mut self, cpu: f64, mem: f64, speed: f64) -> Agent {
        (self.cpu, self.mem, self.history) = (cpu, mem, wave(cpu, cpu * 0.9, speed));
        self
    }

    /// Only the logs of omp tell what a session cost today.
    fn cost(mut self, usd: f64) -> Agent {
        (self.usd, self.today) = (Some(usd), (self.tool == "omp").then_some(usd * 0.8));
        self
    }

    /// What the user asked for.
    fn task(mut self, task: &str) -> Agent {
        self.task = task.into();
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
            requests: vec![Request {
                id: "demo".into(),
                tool: "bash".into(),
                text: push.into(),
                complete: true,
                checking: false,
                input: String::new(),
            }],
            ..agent(1, "Release notes for 2.4", "Shop", Group::Needs, tx("Needs your permission"), 95)
        }
        .cost(0.84)
        .task(
            "Write the release notes for 2.4 from the merged changes. Keep them short, for people who use the shop. Then push the branch.",
        )
        .says(
            "The notes are ready: 14 changes in three groups, in plain words. I left out two that nobody will notice. I need your \
             permission to push the branch.",
        )
        .steps(&[
            (95, "bash", push),
            (130, "write", "CHANGELOG.md"),
            (200, "bash", "gh pr list --state merged --label 2.4"),
            (260, "read", "docs/releases/2.3.md"),
            (300, "bash", "git log v2.3..HEAD --oneline"),
        ]),
        Agent {
            tools: vec![tx("Tests").into(), "Node".into()],
            plan: Some((3, 5, "Fix the two tests that still fail".into())),
            shared: vec![("api.ts".into(), vec!["Search results page".into()])],
            jobs: vec![
                (format!("{} · node vitest checkout", tx("Tests")), 9.4, 0.9, 8.0),
                ("node pnpm test checkout".into(), 0.3, 0.1, 9.0),
            ],
            ..agent(2, "Offline checkout", "Shop", Group::Working, tx("Running tests"), 8)
        }
        .load(9.7, 1.2, 7.0)
        .cost(6.42)
        .task(
            "Make checkout work offline: keep the cart on the device, send the order once the connection is back, and never charge \
             twice. Write the tests first.",
        )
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
            .task("Load more results while scrolling, and keep the filters in the address.")
            .says("Results now load as you scroll. Next, I will keep the scroll position when someone returns from a product page.")
            .steps(&[(5, "edit", "src/search/results.tsx"), (48, "read", "src/search/useResults.ts"), (110, "bash", "pnpm test search")]),
        Agent {
            subagents: vec!["Dates".into(), "Plurals".into()],
            subs_total: 5,
            subs_usd: Some(7.7),
            plan: Some((3, 6, "Check dates and plurals".into())),
            ..agent(4, "Onboarding in Spanish", "Atlas", Group::Working, tf!("Its %d subagents are working", 2), 40)
        }
        .load(1.6, 0.6, 9.0)
        .cost(12.9)
        .task("Translate the onboarding into Spanish, with the right dates and plurals.")
        .says("Three of the five parts are translated. Dates and plurals are still being checked by two subagents.")
        .steps(&[(40, "wait", ""), (75, "task", "Dates"), (76, "task", "Plurals"), (300, "edit", "locales/es.json")]),
        Agent {
            alone: true,
            tool: "codex".into(),
            pid: Some(1),
            model: "gpt-6.3-astra".into(),
            limited_by: "Codex".into(),
            full: "01a2b5c0-7e1d-4c55-9a0e-3f6d2b8c7a14".into(),
            ends_with: Some(String::new()), // Codex goes on in its server
            ..agent(5, "Map tile cache", "Atlas", Group::Working, tx("Reading code and logs"), 12)
        }
        .cost(1.07)
        .task("The app takes 2 GB after a week. Find out why.")
        .says("Old tiles are never deleted, so the cache only grows. I am looking for where that should happen.")
        .steps(&[(12, "grep", "tileCache"), (31, "read", "src/map/cache.ts"), (64, "bash", "git log --oneline src/map")]),
        Agent { in_tmp: true, ..agent(6, "Crash on rotation", "Atlas", Group::Waiting, tx("Waiting for its background job"), 130) }
            .load(2.2, 0.5, 11.0)
            .cost(4.55)
            .task("The map crashes when the tablet is turned. Fix it and prove it.")
            .says("I can reproduce the crash. A build with the fix is running. I'll test it on the tablet next.")
            .steps(&[(130, "bash", "pnpm build:android"), (190, "edit", "src/map/view.ts")]),
        Agent {
            stuck: true,
            ..agent(7, "Invoice PDF export", "Ledger", Group::Waiting, tf!("Stopped, no jobs running (%s)", lasted(1500)), 1500)
        }
        .cost(2.31)
        .says("I started the export job and will continue when it reports back."),
        Agent {
            new: true,
            asks: "Should a split invoice be rounded once, or each of its parts?".into(),
            ..agent(8, "Tax rules for 2027", "Ledger", Group::Idle, tf!("Done, not viewed (%s)", ago(240)), 240)
        }
        .cost(5.6)
        .says(
            "All 31 rules are in, each with its source. One is left for you. Should a split invoice be rounded once, or each of its parts?",
        ),
        Agent { new: true, ..agent(9, "Dark mode contrast", "Shop", Group::Idle, tf!("Done, not viewed (%s)", ago(1080)), 1080) }
            .cost(1.92)
            .says("All text now meets the 4.5:1 contrast target. I changed seven colors and left the layout alone."),
        Agent {
            alone: true,
            pid: Some(1),
            model: "claude-sonnet-5-6".into(),
            full: "8c41d7f2-05ab-4b9e-a6c3-91e07d52f3b8".into(),
            ends_with: Some(if crate::sys::MAC { "Terminal" } else { "GNOME Terminal" }.into()),
            ..agent(11, "Photo upload retries", "Shop", Group::Working, tx("Thinking"), 3)
        }
        .load(1.1, 0.4, 12.0)
        .cost(0.92)
        .task("Uploads fail on slow connections. Try again, but not forever.")
        .says("The upload gives up after one try. I will let it try four times, with a longer pause each time.")
        .steps(&[(20, "read", "src/upload/send.ts"), (52, "grep", "uploadPhoto")]),
        Agent {
            tool: "codex".into(),
            model: "gpt-6.3-astra".into(),
            limited_by: "Codex".into(),
            ..agent(12, "Payment webhooks", "Ledger", Group::Working, tx("Checking code"), 6)
        }
        .load(3.4, 0.7, 5.0)
        .cost(2.74)
        .task("Handle the new payment events. The same event may arrive twice.")
        .says("Each event is now stored before it is handled, so a second one changes nothing. I am checking the types.")
        .steps(&[(6, "bash", "pnpm lint"), (44, "edit", "src/webhooks/handle.ts"), (120, "read", "src/webhooks/events.ts")]),
        Agent {
            new: true,
            tool: "omp".into(),
            plan: Some((4, 5, String::new())),
            unfinished: vec!["Test on Android".into()],
            ..agent(13, "Faster start of the app", "Atlas", Group::Idle, tf!("%d left to do (%s)", 1, ago(2100)), 2100)
        }
        .cost(3.37)
        .task("The app takes four seconds to start. Make it two.")
        .says("It starts in 1.7 seconds now. Most of the time went into fonts that no screen used."),
        agent(10, "Flaky login test", "Atlas", Group::Idle, tf!("Idle (%s)", ago(5400)), 5400)
            .cost(0.66)
            .says("It was a race condition in the test helper. I fixed it, and the test passed 200 times in a row."),
    ]
}

/// What runs in Docker: two for an agent at work, one that an agent has left there, and one of nobody here.
fn containers() -> Vec<Container> {
    let one = |name: &str, image: &str, (age, cpu, mem): (f64, f64, f64), project: &str, users: &[&str]| Container {
        name: name.into(),
        image: image.into(),
        health: Health::Fine,
        age,
        cpu: Some(cpu),
        mem: Some(mem),
        project: project.into(),
        used_by: users.iter().map(|name| name.to_string()).collect(),
    };
    vec![
        one("blog-db-1", "postgres:16", (270_000.0, 0.1, 0.2), "Blog", &[]),
        one("shop-db-1", "postgres:17", (1500.0, 0.8, 0.2), "Shop", &["Offline checkout"]),
        one("shop-payments-1", "stripe-mock", (1500.0, 0.2, 0.1), "Shop", &["Offline checkout"]),
        one("contrast-preview", "node:22", (2600.0, 0.4, 0.3), "Shop", &["Dark mode contrast"]),
    ]
}

fn other(name: &str, cpu: f64, mem: f64, jobs: &[(&str, f64, f64, f64)]) -> Other {
    let jobs: Vec<Job> = jobs.iter().map(|(name, cpu, mem, age)| (name.to_string(), *cpu, *mem, *age)).collect();
    let history = wave(cpu, cpu * 0.7, 6.0);
    Other { id: format!("other {name}"), name: name.into(), cpu, mem, history, jobs, containers: vec![], machine: None }
}

/// (hours of the window, percent, hours until it is reset)
fn account(name: &str, plan: &str, used: [(i64, f64, f64); 2]) -> Account {
    let window = |(hours, used, left)| Window { key: 3600 * hours, tier: String::new(), used, resets: clock::now() + 3600.0 * left + 60.0 };
    Account { name: name.into(), plan: plan.into(), windows: used.map(window).to_vec() }
}

/// What an agent does after the user's order.
fn follow(a: &mut Agent, orders: &Orders) {
    let Some((kind, at)) = orders.given.get(&a.full) else { return };
    let since = clock::now() as i64 - at;
    (a.requests, a.question, a.asks, a.stuck, a.new) = (vec![], String::new(), String::new(), false, false);
    a.unfinished.clear(); // the user knows, or it is at work on that
    (a.quiet, a.ended, a.may_ask) = (since, Some(stamp(*at)), Some(false));
    (a.group, a.doing) = match kind {
        Kind::Stop => (Group::Idle, tf!("Idle (%s)", ago(since))),
        _ => (Group::Working, tx("Thinking").into()),
    };
    if *kind == Kind::Stop {
        (a.cpu, a.jobs, a.tools, a.subagents) = (0.0, vec![], vec![], vec![]);
    }
}

pub fn view(machines: bool, orders: &Orders) -> View {
    let now = snapshot(orders);
    if machines { several(now) } else { View { now, machines: vec![] } }
}

fn snapshot(orders: &Orders) -> Snapshot {
    const HOURS: [f64; 24] =
        [2.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.4, 6.8, 9.9, 7.2, 3.1, 8.4, 11.6, 9.3, 5.2, 6.1, 3.3, 1.2, 0.0, 0.0, 0.0, 0.0];
    let mut agents = agents();
    agents.iter_mut().for_each(|a| follow(a, orders));
    if orders.given.contains_key("demo-1") {
        // Meanwhile the job that it waited for has reported back.
        for a in agents.iter_mut().filter(|a| a.stuck) {
            (a.group, a.doing, a.stuck, a.quiet, a.ended) = (Group::Working, tx("Thinking").into(), false, 5, Some(at(5)));
        }
    }
    agents.sort_by_key(|a| a.group);
    let others = vec![
        other(tx("macOS file indexing (Spotlight)"), 11.2, 0.4, &[("mds_stores", 8.1, 0.2, 90000.0), ("mds", 3.1, 0.1, 90000.0)]),
        other(&format!("Xcode{}", tx(" (app)")), 6.3, 2.1, &[("Xcode", 6.3, 2.1, 8000.0)]),
        Other { containers: containers(), ..other(&format!("Docker{}", tx(" (app)")), 1.6, 2.4, &[("Docker", 0.3, 0.4, 270_000.0)]) },
        other(tx("Kernel and small jobs"), 5.8, 5.2, &[("WindowServer", 1.9, 0.3, 90000.0)]),
    ];
    let cpu = sum(agents.iter().map(|a| a.cpu).chain(others.iter().map(|o| o.cpu)));
    let now = clock::local(clock::now() as i64).hour as usize;
    let hourly: Vec<f64> = HOURS.iter().enumerate().map(|(i, usd)| if i <= now { *usd } else { 0.0 }).collect();
    let claude =
        vec![account("wo*", "Max 20x", [(5, 62.0, 2.0), (168, 81.0, 9.0)]), account("ho*", "Pro", [(5, 18.0, 4.0), (168, 35.0, 75.0)])];
    Snapshot {
        cut: vec![],
        missing: false,
        time: clock::wall(),
        cpu,
        history: wave(cpu, 14.0, 11.0),
        limits: vec![
            Provider { name: "Claude".into(), accounts: claude },
            Provider { name: "Codex".into(), accounts: vec![account("wo*", "Plus", [(5, 12.0, 3.0), (168, 24.0, 130.0)])] },
        ],
        omp: true,
        off: Off::No,
        mute: vec![],
        shared: vec![("src/checkout/api.ts".into(), vec!["Offline checkout".into(), "Search results page".into()])],
        today: Some(sum(hourly.iter().copied())),
        hourly,
        mem_free: Some(48),
        disk_free: 212.0,
        disk_total: 994.0,
        // The first time nothing keeps it awake, the second time the user has done what the page says.
        rest: Rest { nap: if orders.leaving > 1 { Nap::Kept } else { Nap::After(10) }, lid: Lid::Sleeps, ..Rest::default() },
        resumes: false,
        agents,
        others,
        ahead: 0,
    }
}

/// The same agents on three computers, by project; a fourth cannot be reached.
fn several(whole: Snapshot) -> View {
    let mut looks = vec![];
    for (name, project, cpu, free, disk, share) in [
        (tx("here"), "Shop", 34.0, 48, 212.0, 0.48),
        ("studio", "Atlas", 58.0, 61, 1480.0, 0.38),
        ("frankfurt", "Ledger", 9.0, 37, 61.0, 0.14),
    ] {
        let here = project == "Shop";
        let look = Snapshot {
            cpu,
            history: wave(cpu, cpu * 0.5, 4.0 + name.len() as f64),
            mem_free: Some(free),
            disk_free: disk,
            today: whole.today.map(|usd| usd * share),
            hourly: whole.hourly.iter().map(|usd| usd * share).collect(),
            agents: whole.agents.iter().filter(|a| a.project == project).cloned().collect(),
            others: if here { whole.others[1..].to_vec() } else { vec![] },
            shared: if here { whole.shared.clone() } else { vec![] },
            rest: if here { whole.rest.clone() } else { Rest { nap: Nap::Never, ..Rest::default() } },
            ..whole.clone()
        };
        looks.push(MachineLook { name: name.into(), look: Some(Arc::new(look)), ..MachineLook::default() });
    }
    let was = |at: usize| Agent { full: format!("old-{at}"), group: Group::Working, ..whole.agents[at].clone() };
    looks.push(MachineLook {
        name: "old-laptop".into(),
        problem: Some(Problem::Gone(tx("not reachable").into(), String::new())),
        seen: Some(clock::now() - 2520.0),
        then: Some(Arc::new(Snapshot { agents: vec![was(1), was(4)], ..Snapshot::default() })),
        ..MachineLook::default()
    });
    merged(looks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_moves_the_agent() {
        let find = |orders: &Orders, name| view(true, orders).now.agents.into_iter().find(|a| a.full == name).unwrap();
        let mut orders = Orders::default();
        assert_eq!(find(&orders, "demo-1").group, Group::Needs);
        orders.given.insert("demo-1".into(), (Kind::Permit, clock::now() as i64));
        orders.given.insert("demo-2".into(), (Kind::Stop, clock::now() as i64));
        let (allowed, stopped) = (find(&orders, "demo-1"), find(&orders, "demo-2"));
        assert!(allowed.group == Group::Working && allowed.requests.is_empty() && stopped.group == Group::Idle);
        // With a message it goes on with what it has left.
        assert_eq!((find(&orders, "demo-13").left(), stopped.left()), (1, 0));
        orders.given.insert("demo-13".into(), (Kind::Message, clock::now() as i64));
        assert_eq!((find(&orders, "demo-13").left(), find(&orders, "demo-13").group), (0, Group::Working));
    }
}
