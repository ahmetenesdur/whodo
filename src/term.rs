//! The terminal: entering and leaving the full screen, drawing what changed, and reading keys.

use std::env;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use crossterm::terminal;

use crate::canvas::{Cell, Color, Grid, Style};
use crate::lang::tx;
use crate::run;
use crate::screen::Key;

/// How the colors are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colors {
    None,
    /// The theme's own eight.
    Few,
    /// 256; Some(light) if the background is known, so grays can be exact.
    Many(Option<bool>),
}

/// Status colors on a dark background are the theme's own, but red is too dark in many. The grays, and every color on a light background, are fixed
/// shades that keep text at WCAG's 4.5:1, and so is every color on the selected row. In the order Plain, Ok, Wait, Bad, Dim, Head, Line.
struct Shades {
    colors: [u8; 7],
    lit: [u8; 7],
    back: u8,
}
const DARK: Shades = Shades { colors: [0, 2, 3, 210, 246, 6, 239], lit: [255, 114, 221, 210, 250, 80, 243], back: 237 };
/// The theme's own, in the same order.
const THEME: [u8; 7] = [7, 2, 3, 1, 7, 6, 7];
const LIGHT: Shades = Shades { colors: [0, 22, 94, 124, 241, 24, 250], lit: [232, 22, 94, 124, 239, 24, 247], back: 254 };

impl Colors {
    pub fn of_terminal() -> Colors {
        let set = |name: &str| env::var(name).unwrap_or_default();
        let term = set("TERM");
        if !set("NO_COLOR").is_empty() || term.starts_with("vt") {
            return Colors::None;
        }
        let modern = ["256", "direct", "kitty", "ghostty", "alacritty", "wezterm", "foot", "contour", "rio", "iterm"];
        if set("COLORTERM").is_empty() && !modern.iter().any(|name| term.contains(name)) {
            return Colors::Few;
        }
        Colors::Many(light_background())
    }

    /// The colors of the windows and of buttons, whodo's own: as they are where the terminal can show them, else the nearest.
    fn painted(self, color: Color) -> String {
        static EXACT: LazyLock<bool> = LazyLock::new(|| shows_all(|name| env::var(name).unwrap_or_default()));
        const LAMP: (&str, &str) = ("2;255;196;90", "5;221");
        const CAT: (&str, &str) = ("2;13;19;48", "5;233");
        // Neither red, which means more, nor gray, for whoever does not see all colors.
        const YARN: (&str, &str) = ("2;205;140;235", "5;177");
        const STRAND: (&str, &str) = ("2;132;78;172", "5;97");
        const ROOF: (&str, &str) = ("5;80", "5;80"); // that of the bar beside the selected row
        let light = match self {
            // On white, those of the light and of the yarn would not be read.
            Colors::Many(None) if color == Color::Lamp => return ";33".into(),
            Colors::Many(None) if color == Color::Thread => return ";35".into(),
            Colors::Many(light) => light == Some(true),
            Colors::Few => {
                const CODES: [&str; 14] =
                    ["34", "34;44", "33", "30;43", "33;44", "36", "30;46", "30;44", "33;44", "33;40", "95;44", "30;105", "35", "36;44"];
                return format!(";{}", CODES[color as usize - Color::Window as usize]);
            }
            Colors::None => {
                return match color {
                    Color::Cat | Color::Button | Color::Strand | Color::Roof => ";7",
                    Color::Window | Color::Edge => ";2",
                    _ => "",
                }
                .into();
            }
        };
        let window = if light { ("2;52;80;143", "5;60") } else { ("2;27;40;82", "5;236") };
        let edge = if light { ("2;120;144;200", "5;103") } else { ("2;52;80;143", "5;60") };
        let dusk = if light { ("2;83;109;169", "5;61") } else { ("2;38;58;109", "5;239") };
        let words = if light { ("2;135;95;0", "5;94") } else { LAMP };
        let button = if light { ("2;0;95;135", "5;24") } else { ("2;108;195;204", "5;80") };
        let label = if light { ("2;255;255;255", "5;231") } else { CAT };
        let (front, back) = match color {
            Color::Edge => (edge, Some(window)),
            Color::Lamp => (words, None),
            Color::Cat => (CAT, Some(LAMP)),
            Color::Eyes => (LAMP, Some(window)),
            Color::Rim => (button, None),
            Color::Button => (label, Some(button)),
            Color::Dusk => (CAT, Some(dusk)),
            Color::Glow => (LAMP, Some(dusk)),
            Color::Glint => (LAMP, Some(CAT)),
            Color::Yarn => (YARN, Some(window)),
            Color::Strand => (STRAND, Some(YARN)),
            Color::Thread => (if light { STRAND } else { YARN }, None),
            Color::Roof => (ROOF, Some(window)),
            _ => (window, None),
        };
        let code = |(exact, near): (&'static str, &'static str)| if *EXACT { exact } else { near };
        back.map_or(format!(";38;{}", code(front)), |back| format!(";38;{};48;{}", code(front), code(back)))
    }

    /// The codes of a style, from a plain start.
    fn codes(self, style: Style) -> String {
        let mut codes = String::from("\x1b[0");
        if style.bold {
            codes += ";1";
        }
        if style.underline {
            codes += ";4";
        }
        if style.color >= Color::Window {
            return codes + &self.painted(style.color) + "m";
        }
        let at = style.color as usize;
        let soft = matches!(style.color, Color::Dim | Color::Line);
        match self {
            Colors::Many(light) if style.lit => {
                let shades = if light == Some(true) { &LIGHT } else { &DARK };
                codes += &format!(";38;5;{};48;5;{}", shades.lit[at], shades.back);
            }
            _ if style.lit => codes += ";7",
            Colors::Many(Some(light)) if at > 0 => codes += &format!(";38;5;{}", if light { &LIGHT } else { &DARK }.colors[at]),
            _ if soft => codes += ";2",
            Colors::None => {}
            _ if at > 0 => codes += &format!(";3{}", THEME[at]),
            _ => {}
        }
        codes + "m"
    }
}

/// Whether the terminal shows every color, not only 256. COLORTERM says so, but gets lost over SSH, and the terminals of Paseo
/// do not set it: they only call themselves kitty.
fn shows_all(of: impl Fn(&str) -> String) -> bool {
    let term = of("TERM");
    ["truecolor", "24bit"].contains(&of("COLORTERM").as_str())
        || of("TERM_PROGRAM") == "kitty"
        || ["kitty", "ghostty", "alacritty", "wezterm", "foot", "contour", "direct"].iter().any(|name| term.contains(name))
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let all = three.iter().fold(0, |sum, b| sum << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        out.extend((0..4).map(|i| if i <= three.len() { SIGNS[(all >> (18 - 6 * i)) as usize & 63] as char } else { '=' }));
    }
    out
}

static FULL: AtomicBool = AtomicBool::new(false);
/// Whether an answer about the background may come among the keys.
static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether another program has the terminal for a while, and whether whodo's own reader stands still for that: both would take
/// keys from each other.
struct Loan {
    lent: bool,
    still: bool,
    /// How the terminal read keys before. An ssh that was killed does not put that back.
    modes: Option<libc::termios>,
}
static LOAN: (Mutex<Loan>, Condvar) = (Mutex::new(Loan { lent: false, still: false, modes: None }), Condvar::new());

fn loan() -> MutexGuard<'static, Loan> {
    LOAN.0.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Whether another program has the terminal now.
pub fn is_lent() -> bool {
    loan().lent
}

/// Put the terminal in order after another program had it, however that has ended.
fn tidy(then: &str) -> io::Result<()> {
    if let Some(modes) = &loan().modes {
        // SAFETY: the settings are those that were read from the same terminal.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, modes) };
    }
    write(&format!("{TIDY}{then}"))
}

/// The full screen. Whatever happens, dropping it gives the terminal back as it was.
pub struct Term {
    colors: Colors,
    drawn: Option<Grid>,
    touch: bool,
    title: String,
    status: String,
    /// When it was asked for its background last, and whether it is time to ask again.
    asked: Option<Instant>,
    doubts: bool,
}

const ENTER: &str = "\x1b[22;0t\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[?2004h\x1b[?1004h\x1b[2J";
const LEAVE: &str = "\x1b]7501;state=clear\x07\x1b[?1006l\x1b[?1000l\x1b[?1004l\x1b[?2004l\x1b[?7h\x1b[0m\x1b[?25h\x1b[?1049l\x1b[23;0t";

/// Takes back what a program may have left behind that did not end in order, like the tmux at the end of a connection that was
/// lost: letters of another set, a screen of fewer lines, and the keys and the mouse as only that one reads them.
const TIDY: &str = "\x1b[!p\x1b(B\x0f\x1b[r\x1b[?1l\x1b>\x1b[>4m\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l";

fn write(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

/// Give the terminal back; harmless if it is not taken.
pub fn restore() {
    if FULL.swap(false, Ordering::AcqRel) {
        let _ = write(LEAVE);
        let _ = terminal::disable_raw_mode();
    }
}

/// The same while another program has it, once that has ended.
pub fn restore_lent() {
    if is_lent() {
        let _ = tidy(LEAVE);
    }
}

/// End now, without waiting for the terminal to take anything.
pub fn abandon(code: i32) -> ! {
    let _ = terminal::disable_raw_mode();
    // SAFETY: ends the process; whatever is worth keeping was written when it was chosen.
    unsafe { libc::_exit(code) }
}

impl Term {
    /// Why it cannot be used, if it cannot.
    pub fn problem() -> Option<&'static str> {
        match env::var("TERM").as_deref() {
            Err(_) | Ok("") => Some(tx("TERM is not set")),
            Ok("dumb") => Some(tx("it cannot move the cursor")),
            _ => None,
        }
    }

    pub fn new(colors: Colors) -> io::Result<Term> {
        let mut term = Term { colors, drawn: None, touch: false, title: String::new(), status: String::new(), asked: None, doubts: false };
        term.enter()?;
        Ok(term)
    }

    fn enter(&mut self) -> io::Result<()> {
        terminal::enable_raw_mode()?;
        FULL.store(true, Ordering::Release);
        (self.drawn, self.touch) = (None, false);
        self.title.clear();
        self.status.clear();
        write(ENTER)
    }

    /// Ctrl+Z: give the terminal back until the shell's `fg`.
    pub fn suspend(&mut self) -> io::Result<()> {
        restore();
        // SAFETY: stops this process like the shell would.
        unsafe { libc::raise(libc::SIGTSTP) };
        self.enter()
    }

    /// Take the terminal anew, after somebody else may have used it.
    pub fn renew(&mut self) -> io::Result<()> {
        restore();
        self.enter()
    }

    /// Give the terminal to another program until `take_back`. Not if whodo's own reader does not let go of it.
    pub fn lend(&mut self) -> bool {
        restore();
        let mut loan = loan();
        loan.lent = true;
        // SAFETY: filled by the call before it is read.
        loan.modes = unsafe {
            let mut modes = std::mem::zeroed();
            (libc::tcgetattr(libc::STDIN_FILENO, &mut modes) == 0).then_some(modes)
        };
        // The reader waits for a key. A sign for a new size wakes it, and it sees that it has to stand still.
        // SAFETY: only sends a signal to this process, which listens to it.
        unsafe { libc::kill(libc::getpid(), libc::SIGWINCH) };
        let end = Instant::now() + Duration::from_secs(1);
        while !loan.still && Instant::now() < end {
            loan = LOAN.1.wait_timeout(loan, Duration::from_millis(100)).unwrap_or_else(|broken| broken.into_inner()).0;
        }
        loan.still
    }

    pub fn take_back(&mut self) -> io::Result<()> {
        tidy("")?;
        self.renew()?;
        // SAFETY: forgets what was typed before whodo had it back, which was not meant for whodo.
        unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };
        loan().lent = false;
        LOAN.1.notify_all();
        Ok(())
    }

    /// Draw everything anew next time.
    pub fn forget(&mut self) {
        self.drawn = None;
    }

    /// The background may be another one by now: the theme was changed, or an app of Paseo shows the terminal only now and
    /// tells what nobody knew at the start.
    pub fn doubt(&mut self) {
        self.doubts = true;
    }

    /// Ask for the background again where that is due, and at most once a second. Only a terminal that told it before.
    pub fn ask(&mut self) -> io::Result<()> {
        let knows = matches!(self.colors, Colors::Many(Some(_)));
        if !self.doubts || !knows || self.asked.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return Ok(());
        }
        (self.doubts, self.asked) = (false, Some(Instant::now()));
        ASKED.store(true, Ordering::Release);
        write("\x1b]11;?\x1b\\")
    }

    /// What it answered.
    pub fn set_light(&mut self, light: bool) {
        if self.colors != Colors::Many(Some(light)) {
            self.colors = Colors::Many(Some(light));
            self.forget();
        }
    }

    /// (lines, columns)
    pub fn size() -> (i32, i32) {
        terminal::size().map_or((24, 80), |(w, h)| (h.min(1000) as i32, w.min(2000) as i32))
    }

    /// The title of the tab.
    pub fn set_title(&mut self, title: &str) -> io::Result<()> {
        if self.title == title {
            return Ok(());
        }
        self.title = title.into();
        write(&format!("\x1b]2;{title}\x07"))
    }

    /// Tell the terminal whether whodo waits for the user, for its tabs: the Program Status Protocol of Rex, which Tern knows
    /// too and others ignore. https://www.superlogical.com/rex/docs/build/program-status
    pub fn set_status(&mut self, calls: Option<(&str, String)>) -> io::Result<()> {
        let status = match calls {
            Some((kind, text)) => {
                let kind = if kind.is_empty() { String::new() } else { format!(":kind={kind}") };
                let mut text = crate::text::clip(&crate::text::visible(&text), 200).into_owned();
                while text.len() > 1000 {
                    text.pop(); // signs that take no room take bytes, and a longer report is thrown away
                }
                format!("state=blocked{kind}:app=whodo:msg={}", base64(text.as_bytes()))
            }
            None => "state=idle:app=whodo".into(),
        };
        if self.status == status {
            return Ok(());
        }
        write(&format!("\x1b]7501;{status}\x07"))?;
        self.status = status;
        Ok(())
    }

    /// Ask for taps or not: with the mouse asked for, a terminal selects text less easily.
    pub fn set_touch(&mut self, touch: bool) -> io::Result<()> {
        if self.touch == touch {
            return Ok(());
        }
        self.touch = touch;
        write(if touch { "\x1b[?1000h\x1b[?1006h" } else { "\x1b[?1006l\x1b[?1000l" })
    }

    /// Draw the cells that changed, at once so that nothing flickers.
    pub fn show(&mut self, grid: &Grid) -> io::Result<()> {
        let same = self.drawn.as_ref().filter(|drawn| (drawn.h, drawn.w) == (grid.h, grid.w));
        let changes = changes(same, grid, self.colors);
        if !changes.is_empty() {
            write(&format!("\x1b[?2026h{changes}\x1b[0m\x1b[?2026l"))?;
        }
        self.drawn = Some(grid.clone());
        Ok(())
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        restore();
    }
}

/// What to write so that a terminal that shows `old` shows `new`.
fn changes(old: Option<&Grid>, new: &Grid, colors: Colors) -> String {
    let mut out = String::new();
    if old.is_none() {
        out += "\x1b[0m\x1b[2J";
    }
    let blank = Grid::new(1, new.w);
    let mut style = None;
    for y in 0..new.h {
        let (before, now) = (old.map_or(blank.row(0), |old| old.row(y)), new.row(y));
        let mut at = None; // the column the cursor is in
        let mut x = 0;
        while x < now.len() {
            let is_wide = now.get(x + 1).is_some_and(|next| next.sign[0] == '\0');
            let end = x + 1 + usize::from(is_wide);
            if before[x..end] == now[x..end] {
                x = end;
                continue;
            }
            if at != Some(x) {
                out += &format!("\x1b[{};{}H", y + 1, x + 1);
            }
            let cell: Cell = now[x];
            if style != Some(cell.style) {
                out += &colors.codes(cell.style);
                style = Some(cell.style);
            }
            // Without colors a full block is as bright as a light; a dark window must not look like one.
            let dark = colors == Colors::None && cell.style.color == Color::Window;
            out.extend(cell.sign.into_iter().filter(|c| *c != '\0').map(|c| if dark && c == '█' { '░' } else { c }));
            // After signs on whose width terminals may disagree the cursor is put anew; whodo's own lines and graphs are fine.
            let own = cell.style.color != Color::Plain && matches!(cell.sign[0], '\u{2500}'..='\u{28ff}');
            at = (cell.sign[1] == '\0' && (cell.sign[0].is_ascii() || own)).then_some(end);
            x = end;
        }
    }
    out
}

/// Whether the terminal's background is light; None when it does not say.
fn light_background() -> Option<bool> {
    let mut tty = std::fs::File::options().read(true).write(true).open("/dev/tty").ok()?;
    let fd = tty.as_raw_fd();
    let mut reply = vec![];
    // SAFETY: the descriptor stays open for all of this, and the settings are put back.
    unsafe {
        let mut before = std::mem::zeroed::<libc::termios>();
        if libc::tcgetattr(fd, &mut before) != 0 {
            return None;
        }
        let mut quiet = before;
        quiet.c_lflag &= !(libc::ICANON | libc::ECHO);
        // Reading waits for a fifth of a second at most. macOS cannot `poll` this file.
        (quiet.c_cc[libc::VMIN], quiet.c_cc[libc::VTIME]) = (0, 2);
        if libc::tcsetattr(fd, libc::TCSANOW, &quiet) != 0 {
            return None; // it would be waited for in vain
        }
        // Every terminal answers the second question, so its answer ends the wait even if the first is ignored. Over a slow
        // line it takes a while, and one that comes later would be taken for keys.
        if tty.write_all(b"\x1b]11;?\x1b\\\x1b[c").is_ok() {
            let end = Instant::now() + Duration::from_secs(2);
            while !answered(&reply) && Instant::now() < end {
                let mut buffer = [0; 256];
                let Ok(n) = tty.read(&mut buffer) else { break };
                reply.extend_from_slice(&buffer[..n]);
            }
        }
        // What was typed after the answer is for whodo.
        libc::tcsetattr(fd, if answered(&reply) { libc::TCSADRAIN } else { libc::TCSAFLUSH }, &before);
    }
    light(&String::from_utf8_lossy(&reply)).or_else(light_tmux)
}

/// The same from tmux itself, which knows it since 3.6: in a window that it lays over others it leaves that question unanswered.
fn light_tmux() -> Option<bool> {
    env::var_os("TMUX").filter(|tmux| !tmux.is_empty())?;
    match run::output("tmux", &["display-message", "-p", "#{client_theme}"]).trim() {
        "light" => Some(true),
        "dark" => Some(false),
        _ => None,
    }
}

/// `ESC [ ? 62 ; 22 c`
fn answered(reply: &[u8]) -> bool {
    let Some(at) = reply.windows(3).rposition(|three| three == b"\x1b[?") else { return false };
    let rest = &reply[at + 3..];
    let numbers = rest.iter().take_while(|b| b.is_ascii_digit() || **b == b';').count();
    rest.get(numbers) == Some(&b'c')
}

/// From `rgb:ffff/ffff/ffff`.
fn light(reply: &str) -> Option<bool> {
    let mut parts = reply.split_once("rgb:")?.1.splitn(3, '/').map(|part| {
        let hex: String = part.chars().take_while(char::is_ascii_hexdigit).take(8).collect();
        Some(u32::from_str_radix(&hex, 16).ok()? as f64 / (16f64.powi(hex.len() as i32) - 1.0))
    });
    let (red, green, blue) = (parts.next()??, parts.next()??, parts.next()??);
    Some(0.299 * red + 0.587 * green + 0.114 * blue > 0.5)
}

/// What came from the keyboard.
pub enum Input {
    Key(Key),
    /// The terminal has a light background, or a dark one.
    Light(bool),
    /// Ctrl+C.
    Quit,
    /// Ctrl+Z.
    Suspend,
}

/// Wait for the next key.
pub fn read() -> io::Result<Input> {
    loop {
        let mut loan = loan();
        while loan.lent {
            loan.still = true;
            LOAN.1.notify_all();
            loan = LOAN.1.wait(loan).unwrap_or_else(|broken| broken.into_inner());
        }
        loan.still = false;
        drop(loan);
        let event = event::read()?;
        let input = if letter(&event) == Some((']', true)) && ASKED.swap(false, Ordering::AcqRel) {
            // The parts of an answer may come one after another over a slow line.
            let next = || (!is_lent() && event::poll(Duration::from_millis(500)).ok()?).then(event::read)?.ok();
            light(&told(std::iter::from_fn(next))).map(Input::Light)
        } else {
            input_of(event)
        };
        if let Some(input) = input {
            return Ok(input);
        }
    }
}

/// The rest of `ESC ] 11 ; rgb:ffff/ffff/ffff ESC \`, which crossterm takes for keys: Alt+], letters, and Alt+\ or Ctrl+G.
fn told(events: impl Iterator<Item = Event>) -> String {
    let keys = events.filter(|event| matches!(event, Event::Key(_))); // a new size shows at the next look at it
    keys.map_while(|event| letter(&event).filter(|(_, special)| !special)).map(|(c, _)| c).collect()
}

/// The letter of a key, and whether Alt or Ctrl was pressed with it.
fn letter(event: &Event) -> Option<(char, bool)> {
    let Event::Key(key) = event else { return None };
    let KeyCode::Char(c) = key.code else { return None };
    Some((c, key.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::CONTROL)))
}

fn input_of(event: Event) -> Option<Input> {
    let key = match event {
        Event::Resize(..) => Key::Resize,
        Event::FocusGained => Key::Look,
        Event::Paste(text) => Key::Paste(text),
        Event::Mouse(mouse) => match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => Key::Tap(mouse.column as i32, mouse.row as i32),
            MouseEventKind::ScrollDown => Key::Wheel(1),
            MouseEventKind::ScrollUp => Key::Wheel(-1),
            _ => return None,
        },
        Event::Key(key) if key.kind != KeyEventKind::Release => {
            let control = key.modifiers.contains(KeyModifiers::CONTROL);
            match key.code {
                KeyCode::Char('c') if control => return Some(Input::Quit),
                KeyCode::Char('z') if control => return Some(Input::Suspend),
                KeyCode::Char('w') if control => Key::DeleteWord,
                KeyCode::Char('u') if control => Key::DeleteAll,
                KeyCode::Char('j' | 'm') if control => Key::Enter,
                KeyCode::Char('h') if control => Key::Backspace,
                // With Ctrl or Alt it is not the letter: no shortcut of a terminal may act on an agent.
                KeyCode::Char(_) if control || key.modifiers.contains(KeyModifiers::ALT) => return None,
                KeyCode::Char(c) => Key::Char(c),
                KeyCode::Enter => Key::Enter,
                KeyCode::Esc => Key::Esc,
                KeyCode::Backspace => Key::Backspace,
                KeyCode::Up => Key::Up,
                KeyCode::Down => Key::Down,
                KeyCode::Left => Key::Left,
                KeyCode::Right => Key::Right,
                KeyCode::Tab => Key::Next,
                KeyCode::BackTab => Key::Previous,
                KeyCode::PageUp => Key::PageUp,
                KeyCode::PageDown => Key::PageDown,
                KeyCode::Home => Key::Home,
                KeyCode::End => Key::End,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Input::Key(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;

    /// A terminal that knows just enough to follow `changes`.
    fn play(screen: &mut Grid, codes: &str) {
        let (mut y, mut x) = (0, 0);
        let mut rest = codes.chars().peekable();
        while let Some(c) = rest.next() {
            if c != '\x1b' {
                let width = crate::text::width_of(c);
                let at = (y * screen.w + x) as usize;
                if width == 0 {
                    let cell = screen.cells[..at].iter_mut().rfind(|cell| cell.sign[0] != '\0').unwrap();
                    *cell.sign.iter_mut().find(|c| **c == '\0').unwrap() = c;
                    continue;
                }
                screen.cells[at].sign = [c, '\0', '\0'];
                if width == 2 {
                    screen.cells[at + 1].sign = ['\0'; 3];
                }
                x += width as i32;
                continue;
            }
            rest.next();
            let mut spec = String::new();
            for c in rest.by_ref() {
                spec.push(c);
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
            if let Some(place) = spec.strip_suffix('H') {
                let (line, column) = place.split_once(';').unwrap();
                (y, x) = (line.parse::<i32>().unwrap() - 1, column.parse::<i32>().unwrap() - 1);
            } else if spec == "2J" {
                *screen = Grid::new(screen.h, screen.w);
            }
        }
    }

    #[test]
    fn only_changes_are_written_and_they_are_enough() {
        let draw = |lines: &[&str]| {
            let mut c = Canvas::new(3, 20);
            lines.iter().enumerate().for_each(|(y, line)| c.put(y as i32, 0, line, Color::Plain));
            c.grid
        };
        let grids = [
            draw(&["one two", "店舗 e\u{301}x"]),
            draw(&["one 店 two", "x店舗e\u{301}"]),
            draw(&["", "", "three"]),
            draw(&["one two", "店 x"]),
        ];
        let mut shown = Grid::new(3, 20);
        let mut old: Option<&Grid> = None;
        for grid in &grids {
            play(&mut shown, &changes(old, grid, Colors::None));
            let text = |g: &Grid| (0..3).map(|y| g.text(y)).collect::<Vec<_>>();
            assert_eq!(text(&shown), text(grid));
            old = Some(grid);
        }
        assert_eq!(changes(Some(&grids[0]), &grids[0], Colors::None), "");
    }

    #[test]
    fn without_colors_a_dark_window_is_no_light() {
        let mut c = Canvas::new(1, 4);
        c.put(0, 0, "█", Color::Window);
        c.put(0, 1, "▄", Color::Eyes);
        c.put(0, 2, " ", Color::Cat);
        let drawn = changes(None, &c.grid, Colors::None);
        assert!(drawn.ends_with("\x1b[0;2m░\x1b[0m▄\x1b[0;7m "), "{drawn:?}");
        assert!(changes(None, &c.grid, Colors::Few).contains('█'));
    }

    #[test]
    fn backgrounds() {
        assert_eq!(light("\x1b]11;rgb:ffff/ffff/ffff\x1b\\"), Some(true));
        assert_eq!(light("\x1b]11;rgb:0f/11/17\x07"), Some(false));
        for wrong in ["", "rgb:", "rgb:1/2", "rgb:x/y/z"] {
            assert_eq!(light(wrong), None);
        }
        assert!(answered(b"\x1b]11;rgb:0/0/0\x07\x1b[?62;22c"));
        assert!(!answered(b"\x1b[?62;2") && !answered(b"abc"));
        // Asked again, it comes as keys, up to Alt+\ or Ctrl+G, and what follows is for whodo.
        for (last, with) in [('\\', KeyModifiers::ALT), ('g', KeyModifiers::CONTROL)] {
            let press = |c, with| Event::Key(crossterm::event::KeyEvent::new(KeyCode::Char(c), with));
            let mut events: Vec<Event> = "11;rgb:ffff/ffff/ffff".chars().map(|c| press(c, KeyModifiers::NONE)).collect();
            events.insert(9, Event::Resize(80, 24));
            events.extend([press(last, with), press('y', KeyModifiers::NONE)]);
            let mut events = events.into_iter();
            assert_eq!(light(&told(events.by_ref())), Some(true));
            assert_eq!(events.count(), 1);
        }
    }

    #[test]
    fn who_shows_every_color() {
        let shows = |set: &[(&str, &str)]| shows_all(|name| set.iter().find(|(key, _)| *key == name).map_or("", |(_, value)| value).into());
        assert!(shows(&[("COLORTERM", "truecolor")]) && shows(&[("TERM", "xterm-ghostty")]));
        assert!(shows(&[("TERM", "xterm-256color"), ("TERM_PROGRAM", "kitty")])); // a terminal of Paseo
        assert!(!shows(&[("TERM", "xterm-256color"), ("TERM_PROGRAM", "Apple_Terminal")]) && !shows(&[]));
    }

    #[test]
    fn a_shortcut_is_not_a_letter() {
        let press = |code, modifiers| input_of(Event::Key(crossterm::event::KeyEvent::new(code, modifiers)));
        assert!(press(KeyCode::Char('x'), KeyModifiers::ALT).is_none());
        assert!(press(KeyCode::Char('a'), KeyModifiers::CONTROL).is_none());
        assert!(matches!(press(KeyCode::Char('X'), KeyModifiers::SHIFT), Some(Input::Key(Key::Char('X')))));
        assert!(matches!(press(KeyCode::Char('c'), KeyModifiers::CONTROL), Some(Input::Quit)));
    }

    #[test]
    fn words_for_the_tab() {
        for (text, code) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("Apply 3 to add", "QXBwbHkgMyB0byBhZGQ="), ("ş", "xZ8=")] {
            assert_eq!(base64(text.as_bytes()), code);
        }
    }
}
