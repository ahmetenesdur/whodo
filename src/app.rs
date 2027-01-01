//! whodo while it is open: threads look at the computers and carry out what the user confirmed, one loop draws.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::act::Outcome;
use crate::canvas::Canvas;
use crate::collector::Collector;
use crate::config::{self, rules};
use crate::lang::tx;
use crate::machine::{Link, Machine, merged};
use crate::model::{MachineLook, Problem, Trouble, View};
use crate::screen::{Ask, Choice, EVERY, Flow, Key, PHONE, Screen, Task};
use crate::term::{self, Input, Term};
use crate::{act, clock, state, sys};

pub enum Event {
    /// And when it came.
    Input(Input, f64),
    /// There is a new view in the box.
    Look(Latest),
    Acted(Box<Ask>, Outcome),
    /// Whether the user is there now, where that is, and its pane if it is in tmux.
    Went(i32, bool, String, Option<String>),
    /// What is said about it, as for one that could not be opened.
    Opened(String),
    NotOpened(String),
    /// The demo opens nothing.
    OnlyDemo,
    /// The configuration was changed.
    Configured,
    /// Asked to end by a signal.
    Signal(i32),
    /// Continued after it was stopped from outside.
    Continued,
}

/// The latest view, if it was not taken yet. A terminal that takes nothing for a while must not pile up the views since then.
pub type Latest = Arc<Mutex<Option<Result<View, Trouble>>>>;

/// Put a view into the box, and tell so unless the last one still waits there; false when nobody listens any more.
pub fn show(latest: &Latest, to: &mpsc::Sender<Event>, found: Result<View, Trouble>) -> bool {
    let waited = latest.lock().unwrap_or_else(|broken| broken.into_inner()).replace(found).is_some();
    waited || to.send(Event::Look(latest.clone())).is_ok()
}

/// Where the views come from and what is done with the user's wishes; the demo has its own.
pub trait World {
    /// For the title of the tab.
    fn name(&self) -> &'static str {
        "whodo"
    }
    /// Look at the computers from now on, and send what is found.
    fn start(&mut self, to: mpsc::Sender<Event>);
    fn carry_out(&mut self, task: Task, last: f64);
    /// The screen was closed; a key was pressed last then, and this was read on the page that was open.
    fn leave(&mut self, last: f64, read: Vec<u64>);
}

/// The real one.
#[derive(Default)]
pub struct Computers {
    links: HashMap<String, Link>,
    look_again: Arc<AtomicBool>,
    wake: Option<mpsc::Sender<()>>,
    to: Option<mpsc::Sender<Event>>,
}

/// This computer's view, or one of all machines.
pub fn look(collector: &mut Collector, machines: &mut [Machine]) -> Result<View, Trouble> {
    let here = collector.snapshot();
    if machines.is_empty() {
        return here.map(|now| View { now, machines: vec![] });
    }
    let line = |look, problem| MachineLook { name: tx("here").into(), problem, look, ..MachineLook::default() };
    let mut looks = match here {
        Ok(s) => vec![line(Some(Arc::new(s)), None)],
        Err(Trouble::Missing) => vec![], // no agents here: only the others count
        Err(Trouble::Closed) => vec![line(None, Some(Problem::Empty(tx("Paseo is not running").into())))],
        Err(Trouble::Broken) => vec![line(None, Some(Problem::Gone(tx("Paseo is not responding").into())))], // the others go on
    };
    looks.extend(machines.iter_mut().map(Machine::look));
    Ok(merged(looks))
}

/// The other machines, connecting.
pub fn machines() -> Vec<Machine> {
    rules().machine.iter().map(|rule| Machine::new(rule).start()).collect()
}

impl World for Computers {
    fn start(&mut self, to: mpsc::Sender<Event>) {
        let mut machines = machines();
        self.links = machines.iter().map(|m| (m.name.clone(), m.link.clone())).collect();
        let mut collector = Collector::default();
        self.look_again = collector.look_again.clone();
        let (wake, woken) = mpsc::channel();
        (self.wake, self.to) = (Some(wake), Some(to.clone()));
        let latest = Latest::default();
        std::thread::spawn(move || {
            let mut told = None;
            loop {
                while woken.try_recv().is_ok() {}
                let found = look(&mut collector, &mut machines);
                let well = found.is_ok();
                if !show(&latest, &to, found) {
                    return;
                }
                // Once for each change: one with a mistake in it stays until the user corrects it.
                let changed = config::is_changed().then(config::changed);
                if changed != told {
                    told = changed;
                    let _ = to.send(Event::Configured);
                }
                if well && collector.costed < 2 {
                    collector.costed += 1;
                    continue;
                }
                let _ = woken.recv_timeout(Duration::from_secs_f64(EVERY));
            }
        });
    }

    fn carry_out(&mut self, task: Task, last: f64) {
        let Some(to) = self.to.clone() else { return };
        match task {
            Task::Act(ask, command) => {
                let link = ask.agent.machine.as_ref().filter(|name| *name != tx("here")).map(|name| self.links.get(name).cloned());
                std::thread::spawn(move || {
                    let done = match link {
                        None => act::act(&command),
                        Some(link) => link.map_or(Outcome::Failed, |link| link.act(&command)),
                    };
                    to.send(Event::Acted(ask, done))
                });
            }
            Task::GoTo(pid) => {
                std::thread::spawn(move || {
                    let (there, place, pane) = act::go_to(pid);
                    to.send(Event::Went(pid, there, place, pane))
                });
            }
            Task::Open(link, text) => {
                std::thread::spawn(move || to.send(if act::open(&link) { Event::Opened(text) } else { Event::NotOpened(text) }));
            }
            Task::Notify(text) => sys::notify(&text),
            Task::Refresh | Task::Retry | Task::Leave => {
                self.look_again.store(true, Ordering::Release);
                if let Some(wake) = &self.wake {
                    let _ = wake.send(());
                }
                self.links.values().for_each(|link| link.retry(matches!(task, Task::Retry)));
            }
            Task::Looked => state::save(last, |_| {}),
            Task::Save(choice) => state::save(last, |kept| match choice {
                Choice::Sort(sort) => kept.sort = sort,
                Choice::Idle(idle) => kept.idle = idle,
                Choice::Alerts(alerts) => kept.alerts = alerts,
                Choice::Lang(lang) => kept.lang = lang.code().into(),
                Choice::Cat(name) => kept.cat = Some(name),
                Choice::Read(read) => kept.learned(read),
            }),
        }
    }

    fn leave(&mut self, last: f64, read: Vec<u64>) {
        state::save(last, |kept| kept.learned(read));
        self.links.values().for_each(Link::end);
    }
}

pub type Events = (mpsc::Sender<Event>, mpsc::Receiver<Event>);

/// Where all news come together. Signals do from now on, so that none ends the program while it has the terminal.
pub fn events() -> io::Result<Events> {
    let (to, from) = mpsc::channel();
    use signal_hook::consts::{SIGCONT, SIGHUP, SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGHUP, SIGINT, SIGCONT])?;
    let signaled = to.clone();
    std::thread::spawn(move || {
        for signal in signals.forever() {
            let event = if signal == SIGCONT { Event::Continued } else { Event::Signal(signal) };
            let _ = signaled.send(event);
            if signal != SIGCONT {
                // Enough to leave in order, unless a frozen terminal takes nothing more.
                std::thread::sleep(Duration::from_secs(1));
                term::abandon(128 + signal);
            }
        }
    });
    Ok((to, from))
}

/// Listen to the keyboard.
fn listen(to: mpsc::Sender<Event>) {
    std::thread::spawn(move || {
        loop {
            let input = term::read();
            let over = input.is_err(); // the terminal is gone
            if to.send(input.map_or(Event::Signal(libc::SIGHUP), |input| Event::Input(input, clock::mono()))).is_err() || over {
                return;
            }
        }
    });
}

/// How the program goes on after the screen.
pub enum End {
    Flow(Flow),
    Signal(i32),
    /// whodo was opened to lead somewhere, and has; to this pane, if that is in tmux.
    Led(Option<String>),
}

/// Show the screen until the user leaves it. `is_popup`: it lies over his work, so it also ends once it has led him somewhere.
pub fn run(term: &mut Term, screen: &mut Screen, world: &mut impl World, (to, from): Events, is_popup: bool) -> io::Result<End> {
    listen(to.clone());
    world.start(to);
    let mut waiting: VecDeque<Event> = VecDeque::new();
    // The configuration is another one; and how many orders are on their way.
    let (mut anew, mut acting) = (false, 0);
    // Where the last key is to lead the user; and once he is there, the pane if that is in tmux.
    let (mut wish, mut led) = (None, None);
    loop {
        if anew && acting == 0 && waiting.is_empty() && screen.is_idle() {
            if config::is_changed() && config::read().is_ok() {
                return Ok(End::Flow(Flow::Again));
            }
            anew = false; // with a mistake in it, or as it was before, whodo goes on
        }
        if let Some(last) = screen.unsaved() {
            world.carry_out(Task::Looked, last);
        }
        let (h, w) = Term::size();
        let mut canvas = Canvas::new(h, w);
        screen.draw(&mut canvas);
        let began = clock::mono();
        term.show(&canvas.grid)?;
        if clock::mono() - began > 0.3 {
            screen.stalled();
        }
        screen.shown();
        term.set_touch(w < PHONE || h < 18)?; // a phone, upright or on its side
        term.set_title(&screen.title(world.name()))?;
        term.set_status(screen.calls())?;
        term.ask()?;
        // Every key is answered on the screen before the next one counts: nobody confirms what was not shown.
        let event = match waiting.pop_front() {
            Some(event) => event,
            None => match from.recv_timeout(Duration::from_secs_f64(screen.next_change().min(3600.0))) {
                Ok(event) => event,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(End::Signal(libc::SIGHUP)),
            },
        };
        match event {
            Event::Input(Input::Quit, _) => return Ok(End::Flow(Flow::Quit)),
            Event::Input(Input::Suspend, _) => term.suspend()?,
            Event::Input(Input::Light(light), _) => term.set_light(light),
            Event::Input(Input::Key(mut key), at) => {
                if matches!(key, Key::Look | Key::Resize) {
                    term.doubt();
                } else {
                    (wish, led) = (None, None);
                }
                if key == Key::Resize {
                    term.forget();
                } else if matches!(key, Key::Enter | Key::Next) && screen.is_typing() {
                    // More right behind it: a line break or a tab inside a text that a terminal pastes letter by letter. What
                    // comes from elsewhere in between, like a look at the agents, is not the end of that text.
                    let end = at + 0.02;
                    while let Ok(next) = from.recv_timeout(Duration::from_secs_f64((end - clock::mono()).max(0.0))) {
                        let typed = match &next {
                            Event::Input(Input::Key(Key::Look | Key::Resize), _) => None,
                            Event::Input(Input::Key(typed), then) => Some((typed, *then)),
                            _ => None,
                        };
                        let is_last = typed.is_some();
                        if typed.is_some_and(|(typed, then)| then < end && matches!(typed, Key::Char(_) | Key::Enter | Key::Next)) {
                            key = Key::Paste(" ".into());
                        }
                        waiting.push_back(next);
                        if is_last {
                            break;
                        }
                    }
                }
                screen.pressed = Some(at);
                let flow = screen.press(key, h, w);
                if flow != Flow::GoOn {
                    std::mem::take(&mut screen.tasks).into_iter().for_each(|task| world.carry_out(task, screen.last()));
                    return Ok(End::Flow(flow));
                }
            }
            Event::Look(latest) => {
                let found = latest.lock().unwrap_or_else(|broken| broken.into_inner()).take();
                if let Some(found) = found {
                    screen.looked(found);
                }
            }
            Event::Acted(ask, outcome) => {
                acting -= 1;
                screen.acted(*ask, outcome);
            }
            Event::Configured => anew = true,
            Event::Went(pid, there, place, pane) => {
                screen.went(pid, there, &place);
                led = (there && wish == Some(pid.to_string())).then_some(pane);
            }
            Event::Opened(text) => led = (wish == Some(text)).then_some(None),
            Event::NotOpened(text) => screen.not_opened(&text),
            Event::OnlyDemo => screen.say(tx("This is only the demo, so nothing was opened"), false, 4.0),
            Event::Signal(signal) => return Ok(End::Signal(signal)),
            Event::Continued => term.renew()?,
        }
        for task in std::mem::take(&mut screen.tasks) {
            acting += i32::from(matches!(task, Task::Act(..)));
            match &task {
                Task::GoTo(pid) => wish = Some(pid.to_string()),
                Task::Open(_, text) => wish = Some(text.clone()),
                _ => {}
            }
            world.carry_out(task, screen.last());
        }
        // Not before it is known what came of an order, and not if something would be lost.
        if is_popup
            && acting == 0
            && screen.is_idle()
            && let Some(pane) = led.take()
        {
            return Ok(End::Led(pane));
        }
    }
}
