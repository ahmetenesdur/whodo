//! whodo while it is open: threads look at the computers and carry out what the user confirmed, one loop draws.

use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::act::Outcome;
use crate::canvas::Canvas;
use crate::collector::Collector;
use crate::config::{self, rules};
use crate::lang::tx;
use crate::machine::{self, Link, Machine, merged};
use crate::model::{MachineLook, Problem, Trouble, View};
use crate::screen::{Arrival, Ask, Choice, EVERY, Flow, Key, Own, PHONE, Screen, Task, Visit};
use crate::term::{self, Input, Term};
use crate::{act, clock, run, state, sys, tf};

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
    /// The terminal of this agent on another computer is to be shown here, by that command; the text says where that is.
    Visit(Box<Visit>, Box<Command>, String),
    /// What came of it.
    Visited(Box<Visit>, Arrival),
    /// The demo opens nothing.
    OnlyDemo,
    /// The configuration was changed.
    Configured,
    /// What the user chooses cannot be written down.
    NotSaved,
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
    /// It was told that nothing can be written down.
    told: bool,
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
        Err(Trouble::Broken) => vec![line(None, Some(Problem::Gone(tx("Paseo is not responding").into(), String::new())))], // the others go on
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
            Task::Visit(visit) => {
                let link = self.links.get(&visit.machine).cloned();
                std::thread::spawn(move || to.send(go_over(visit, link)));
            }
            Task::Open(link, text) => {
                std::thread::spawn(move || to.send(if act::open(&link) { Event::Opened(text) } else { Event::NotOpened(text) }));
            }
            Task::Notify((title, text)) => sys::notify(&title, &text),
            Task::Refresh | Task::Retry | Task::Leave => {
                self.look_again.store(true, Ordering::Release);
                if let Some(wake) = &self.wake {
                    let _ = wake.send(());
                }
                self.links.values().for_each(|link| link.retry(matches!(task, Task::Retry)));
            }
            Task::Looked => self.save(last, |_| {}),
            Task::Save(choice) => self.save(last, |kept| match choice {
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
        machine::end_all();
    }
}

impl Computers {
    /// Once it is told that this does not work: whodo is as good without it, only not the next time.
    fn save(&mut self, last: f64, change: impl FnOnce(&mut state::State)) {
        if !state::save(last, change) && !std::mem::replace(&mut self.told, true) {
            self.to.iter().for_each(|to| _ = to.send(Event::NotSaved));
        }
    }
}

/// Lead the user to the terminal of an agent on another computer: to the window here that shows it already, or there.
fn go_over(visit: Box<Visit>, link: Option<Link>) -> Event {
    let failed = |visit, why: String| Event::Visited(visit, Arrival::Failed(why));
    let Some((link, place)) = link.and_then(|link| Some((link.clone(), link.whereabouts(visit.pid)?))) else {
        let text = tf!("No answer from %s", &visit.machine);
        return failed(visit, text);
    };
    if place.is_over {
        return failed(visit, tx("It has just ended").into());
    }
    // Whoever holds a phone does not see the windows of this computer. Before each step it is looked whether he still wants it.
    if !visit.is_held
        && let Some(ssh) = link.process().and_then(|own| act::ssh_with(&place.ports, own))
        && !visit.trip.is_over()
        // That window may show another pane of the same tmux now.
        && (place.pane.is_empty() || link.select(visit.pid))
        && !visit.trip.is_over()
        && let (true, there, pane) = act::go_to(ssh)
    {
        return Event::Visited(visit, Arrival::There(there, pane));
    }
    if place.pane.is_empty() {
        let text = tf!("It runs in a terminal on %s. whodo can show it here if it runs in tmux there", &visit.machine);
        return failed(visit, text);
    }
    let inside = act::is_set("TMUX");
    let mut command = link.visit(visit.pid, &if inside { act::prefix() } else { String::new() });
    if inside {
        // In a window of its own, next to the others. tmux runs what stands between `#(` and `)` in a name.
        let words = std::iter::once(command.get_program()).chain(command.get_args()).map(|word| run::quoted(&word.to_string_lossy()));
        let line = words.collect::<Vec<_>>().join(" ");
        let stays = format!("{line} || {{ echo; echo {}; read -r _; }}", run::quoted(tx("Enter closes this window.")));
        if visit.trip.is_over() {
            return Event::Visited(visit, Arrival::GivenUp);
        }
        let done = run::run_for(10, Command::new("tmux").args(["new-window", "-n", &visit.machine.replace('#', ""), "sh", "-c", &stays]));
        return match done.is_ok_and(|done| done.well) {
            true => Event::Visited(visit, Arrival::Opened),
            false => failed(visit, tx("tmux opens no window").into()),
        };
    }
    // tmux covers this once it is there, and tells the same for a moment.
    let text = format!("{}, tmux {}. {}", visit.machine, place.pane, act::way_back(&place.prefix, ""));
    command.stderr(Stdio::piped());
    Event::Visit(visit, Box::new(command), text)
}

/// Run what shows that terminal, until the user comes back. What ssh complains about is shown, and tells why it failed.
fn show_over_there(command: &mut Command, visit: &Visit) -> Arrival {
    let mut child = {
        let mut ssh = visit.trip.ssh();
        if visit.trip.is_over() {
            return Arrival::GivenUp;
        }
        match command.spawn() {
            Ok(child) => {
                *ssh = Some(child.id() as i32);
                child
            }
            Err(e) => return Arrival::Failed(config::reason(&e)),
        }
    };
    let (said, last) = mpsc::channel();
    let (complaints, trip) = (BufReader::new(child.stderr.take().expect("piped")), visit.trip.clone());
    std::thread::spawn(move || {
        for line in complaints.lines().map_while(Result::ok).filter(|line| !line.trim().is_empty()) {
            if trip.ssh().is_some() {
                eprintln!("{line}\r");
            }
            let _ = said.send(line);
        }
    });
    let done = child.wait();
    *visit.trip.ssh() = None;
    if done.is_ok_and(|done| done.success()) {
        return Arrival::Back;
    }
    // Whatever it has started may hold on to where it complains, so that has no end to wait for.
    std::thread::sleep(Duration::from_millis(100));
    let last = last.try_iter().last();
    Arrival::Failed(match last {
        Some(last) => format!("{}: {}", visit.machine, crate::text::visible(crate::text::first(last.trim(), 200))),
        None => tf!("The connection to %s was ended", &visit.machine),
    })
}

/// The visit that is on its way. Whatever ends whodo ends it, too.
#[derive(Default)]
struct OnTheWay(Option<Box<Visit>>);

impl OnTheWay {
    /// Whether that is a new one. Only the latest may still open anything.
    fn begin(&mut self, visit: &Visit) -> bool {
        if let Some(known) = &self.0 {
            let is_same = known.id == visit.id;
            known.trip.is_over.store(!is_same, Ordering::Release);
            if is_same {
                return false; // the key was pressed again, for it takes a while
            }
        }
        self.0 = Some(Box::new(visit.clone()));
        true
    }

    fn give_up(&self) {
        self.0.iter().for_each(|visit| visit.trip.is_over.store(true, Ordering::Release));
    }

    fn is(&self, visit: &Visit) -> bool {
        self.0.as_ref().is_some_and(|known| Arc::ptr_eq(&known.trip, &visit.trip))
    }
}

impl Drop for OnTheWay {
    fn drop(&mut self) {
        let Some(visit) = &self.0 else { return };
        self.give_up();
        // Asked at first, for it puts the terminal in order before it ends. One that was stopped does not hear that.
        for signal in [libc::SIGHUP, libc::SIGKILL] {
            let Some(ssh) = *visit.trip.ssh() else { break };
            // SAFETY: only sends a signal, to a child that still runs.
            unsafe { libc::kill(ssh, signal) };
            let end = clock::mono() + 0.4;
            while visit.trip.ssh().is_some() && clock::mono() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        term::restore_lent();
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
            if signal == SIGINT && term::is_lent() {
                continue; // that was for the program that has the terminal now
            }
            let event = if signal == SIGCONT { Event::Continued } else { Event::Signal(signal) };
            let _ = signaled.send(event);
            if signal != SIGCONT {
                // Enough to leave in order, unless a frozen terminal takes nothing more.
                std::thread::sleep(Duration::from_secs(1));
                machine::end_all();
                term::abandon(128 + signal);
            }
        }
    });
    Ok((to, from))
}

/// Listen to the keyboard.
fn listen(to: mpsc::Sender<Event>) {
    std::thread::spawn(move || {
        let mut held = VecDeque::new();
        loop {
            let input = term::read(&mut held);
            let over = input.is_err(); // the terminal is gone
            if to.send(input.map_or(Event::Signal(libc::SIGHUP), |input| Event::Input(input, clock::mono()))).is_err() || over {
                return;
            }
        }
    });
}

/// Seconds without a letter after which they count again.
const HUSH: f64 = 1.0;

/// How the program goes on after the screen.
pub enum End {
    Flow(Flow),
    Signal(i32),
    /// whodo was opened to lead somewhere, and has; to this pane, if that is in tmux.
    Led(Option<String>),
}

/// Whether a letter follows before that time: then a line break or a tab was inside a text that a terminal pastes letter by letter. What
/// comes from elsewhere in between, like a look at the agents, is not the end of that text. All of it is `waiting` then, in its order,
/// behind whatever has come before the first picture.
fn goes_on(end: f64, waiting: &mut VecDeque<Event>, from: &mpsc::Receiver<Event>) -> bool {
    let mut at = 0;
    loop {
        if at == waiting.len() {
            let Ok(next) = from.recv_timeout(Duration::from_secs_f64((end - clock::mono()).max(0.0))) else { return false };
            waiting.push_back(next);
        }
        match &waiting[at] {
            Event::Input(Input::Key(Key::Look | Key::Away | Key::Resize), _) => {}
            Event::Input(Input::Key(key), then) => return *then < end && matches!(key, Key::Char(_) | Key::Enter | Key::Next),
            _ => {}
        }
        at += 1;
    }
}

/// Show the screen until the user leaves it. `is_popup`: it lies over his work, so it also ends once it has led him somewhere.
pub fn run(term: &mut Term, screen: &mut Screen, world: &mut impl World, (to, from): Events, is_popup: bool) -> io::Result<End> {
    listen(to.clone());
    world.start(to.clone());
    let mut waiting: VecDeque<Event> = VecDeque::new();
    if term.is_asked() {
        // The first picture waits a moment for the background, or it would change its colors right away.
        let end = clock::mono() + 0.15;
        while let Ok(event) = from.recv_timeout(Duration::from_secs_f64((end - clock::mono()).max(0.0))) {
            if let Event::Input(Input::Light(light), _) = event {
                term.set_light(light);
                break;
            }
            waiting.push_back(event);
        }
    }
    // The configuration is another one; and how many orders are on their way.
    let (mut anew, mut acting) = (false, 0);
    // Where the last key is to lead the user; and once he is there, the pane if that is in tmux.
    let (mut wish, mut led) = (None, None);
    let mut on_the_way = OnTheWay::default();
    // Until when no letter counts. The terminal over there may have ended while the user was typing into it.
    let mut hush = 0.0;
    loop {
        // While the user is at a terminal on another computer, whodo draws nothing, but goes on looking and telling.
        let is_lent = term::is_lent();
        screen.is_lent = is_lent;
        if anew && acting == 0 && waiting.is_empty() && !is_lent {
            match config::is_changed().then(config::read) {
                // What one has told that is taken out now, or is to be watched in another way, does not hold that up.
                Some(Ok(new)) if screen.is_idle(|name| new.machine.iter().any(|m| m.name == name && rules().machine.contains(m))) => {
                    return Ok(End::Flow(Flow::Again));
                }
                Some(Ok(_)) => {}
                // With a mistake in it, or as it was before, whodo goes on.
                Some(Err(why)) => {
                    anew = false;
                    // What is wrong comes first: a phone has no room for the whole path.
                    let file = config::FILE.display().to_string();
                    screen.note(Own::Settings, Some(tf!("config.ini has a mistake, so the old settings hold: %s. %s", why, file)));
                }
                None => anew = false,
            }
        }
        if let Some(last) = screen.unsaved() {
            world.carry_out(Task::Looked, last);
        }
        let (h, w) = Term::size();
        if !is_lent {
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
        }
        // Every key is answered on the screen before the next one counts: nobody confirms what was not shown.
        let event = match waiting.pop_front() {
            Some(event) => event,
            None => match from.recv_timeout(Duration::from_secs_f64(if is_lent { 3600.0 } else { screen.next_change().min(3600.0) })) {
                Ok(event) => event,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(End::Signal(libc::SIGHUP)),
            },
        };
        match event {
            Event::Input(..) if is_lent => {}
            Event::Input(Input::Quit, _) if screen.may_leave() => return Ok(End::Flow(Flow::Quit)),
            Event::Input(Input::Quit, _) => {}
            Event::Input(Input::Suspend, _) => term.suspend()?,
            Event::Input(Input::Light(light), _) => term.set_light(light),
            Event::Input(Input::Key(Key::Char(_) | Key::Paste(_) | Key::Enter), at) if at < hush => hush = at + HUSH,
            Event::Input(Input::Key(mut key), at) => {
                if matches!(key, Key::Look | Key::Resize) {
                    term.doubt();
                } else if key != Key::Away {
                    (wish, led) = (None, None);
                    on_the_way.give_up(); // unless that key wants it again
                }
                if key == Key::Resize {
                    term.forget();
                } else if matches!(key, Key::Enter | Key::Next) && screen.is_typing() && goes_on(at + 0.02, &mut waiting, &from) {
                    key = Key::Paste(" ".into());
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
            Event::Configured => {
                screen.note(Own::Settings, None); // what was wrong with it may be right now
                anew = true;
            }
            Event::NotSaved => {
                let text = tf!("What you choose here is forgotten once whodo ends: cannot write %s", state::FILE.display().to_string());
                screen.note(Own::State, Some(text));
            }
            Event::Went(pid, there, place, pane) => {
                screen.went(pid, there, &place);
                led = (there && wish == Some(pid.to_string())).then_some(pane);
            }
            Event::Opened(text) => led = (wish == Some(text)).then_some(None),
            Event::NotOpened(text) => screen.not_opened(&text),
            Event::Visit(visit, mut command, text) => {
                let refused = if !on_the_way.is(&visit) || visit.trip.is_over() {
                    Some(Arrival::GivenUp)
                } else if term.lend() {
                    println!("\n  {text}\n");
                    None
                } else {
                    Some(Arrival::Failed(tx("The terminal is busy. Press p again").into()))
                };
                let to = to.clone();
                std::thread::spawn(move || {
                    let arrival = refused.unwrap_or_else(|| show_over_there(&mut command, &visit));
                    to.send(Event::Visited(visit, arrival))
                });
            }
            // One that was given up for another has nothing to say any more.
            Event::Visited(visit, _) if !on_the_way.is(&visit) => {}
            Event::Visited(visit, arrival) => {
                on_the_way.0 = None;
                if is_lent {
                    term.take_back()?;
                    hush = clock::mono() + HUSH;
                }
                if matches!(arrival, Arrival::GivenUp) && !visit.trip.is_over() {
                    screen.tasks.push(Task::Visit(visit)); // the key was pressed again just after that
                } else {
                    if wish.as_ref() == Some(&visit.id) {
                        led = match &arrival {
                            Arrival::There(_, pane) => Some(pane.clone()),
                            Arrival::Opened | Arrival::Back => Some(None),
                            _ => None,
                        };
                    }
                    screen.visited(&visit, &arrival);
                }
            }
            Event::OnlyDemo => screen.say(tx("This is only the demo, so nothing was opened"), false),
            Event::Signal(signal) => return Ok(End::Signal(signal)),
            Event::Continued if is_lent => {}
            Event::Continued => term.renew()?,
        }
        for task in std::mem::take(&mut screen.tasks) {
            acting += i32::from(matches!(task, Task::Act(..)));
            match &task {
                Task::GoTo(pid) => wish = Some(pid.to_string()),
                Task::Open(_, text) => wish = Some(text.clone()),
                Task::Visit(visit) => {
                    wish = Some(visit.id.clone());
                    if !on_the_way.begin(visit) {
                        continue;
                    }
                }
                _ => {}
            }
            world.carry_out(task, screen.last());
        }
        // Not before it is known what came of an order, and not if something would be lost.
        if is_popup
            && acting == 0
            && screen.is_idle(|_| true)
            && let Some(pane) = led.take()
        {
            return Ok(End::Led(pane));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line break in a pasted text sends nothing, whenever that text has come.
    #[test]
    fn a_pasted_text_is_one_text() {
        let now = clock::mono();
        let key = |key: Key, at: f64| Event::Input(Input::Key(key), now + at);
        let letter = |at| key(Key::Char('s'), at);
        // (what waits already, what comes then, whether the text goes on)
        for (early, late, expected) in [
            (vec![], vec![letter(0.001)], true),
            (vec![letter(0.001)], vec![], true),
            (vec![Event::Look(Latest::default()), key(Key::Look, 0.0), letter(0.001)], vec![letter(0.002)], true),
            (vec![Event::Look(Latest::default())], vec![key(Key::Away, 0.0), letter(0.001)], true),
            (vec![], vec![], false),
            (vec![Event::Look(Latest::default())], vec![key(Key::Esc, 0.001), letter(0.002)], false),
            (vec![letter(0.5)], vec![], false),
        ] {
            let (to, from) = mpsc::channel();
            let mut waiting = VecDeque::from(early);
            let count = waiting.len() + late.len();
            late.into_iter().for_each(|event| to.send(event).unwrap());
            assert_eq!(goes_on(now + 0.02, &mut waiting, &from), expected);
            assert_eq!(waiting.len() + from.try_iter().count(), count);
        }
    }

    #[test]
    fn only_the_latest_visit_opens_anything() {
        let visit = |id: &str| Visit { id: id.into(), machine: "studio".into(), pid: 1, is_held: false, trip: Arc::default() };
        let (first, other) = (visit("a"), visit("b"));
        let mut way = OnTheWay::default();
        let is_over = |visit: &Visit| visit.trip.is_over();
        assert!(way.begin(&first) && way.is(&first));
        // Any key gives it up, and the same one wants it again. That is no second visit.
        way.give_up();
        assert!(is_over(&first) && !way.begin(&visit("a")) && !is_over(&first) && way.is(&first));
        assert!(way.begin(&other) && way.is(&other) && !way.is(&first) && is_over(&first) && !is_over(&other));
    }
}
