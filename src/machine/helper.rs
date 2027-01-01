//! The program that whodo brings to another computer: itself, built small, for the system over there.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, OnceLock};

/// whodo for other systems, as `uname -sm` calls them, with the SHA-256 of each, unpacked.
static PARTS: &[(&str, &str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/far.rs"));

/// The SHA-256 of the input, with whatever a system has for that.
macro_rules! sum {
    () => {
        "{ sha256sum || shasum -a 256 || openssl dgst -sha256 -r; } 2>/dev/null"
    };
}

/// Where it is over there, and where it was until 1.14: agents in a sandbox are often allowed to write into the cache, and whatever
/// they put in its place would have run without one.
macro_rules! places {
    () => {
        r#"d="${XDG_DATA_HOME:-$HOME/.local/share}/whodo"; o="${XDG_CACHE_HOME:-$HOME/.cache}/whodo"; "#
    };
}

/// Runs over there: use the program that is there or take it from the input, then start it. Before that it asks for what it
/// needs with a line of JSON; whatever a server prints at a login is no such line, and may have no end of its own. Which program
/// it is tells its SHA-256, not its name. Nobody has used for 30 days what is that old.
pub const START: &str = concat!(
    "echo; unset WHODO_ASKED; ", // whoever sends all of his variables would send `ssh::ASKED`, too
    places!(),
    r#"k=$(uname -sm | tr " " -); f="$d/far-$1-$k"; s=$([ -x "$f" ] && "#,
    sum!(),
    r#" < "$f"); case " $4 " in *" $k=${s%% *} "*) touch "$f" ;; "#,
    r#"*) echo "{\"far\":\"$(uname -sm)\"}"; read n || exit 1; umask 077; "#,
    r#"mkdir -p "$d" && head -c "$n" | gzip -dc > "$f.$$" && chmod 700 "$f.$$" && mv -f "$f.$$" "$f" || { rm -f "$f.$$"; exit 73; } ;; esac; "#,
    r#"{ find "$d" "$o" -name "far-*" -mtime +30 -exec rm -f {} + ; rmdir "$o"; } 2>/dev/null; "#,
    r#"echo "{\"far\":\"ready\"}"; WHODO_LANG="$2" TZ="$3" exec "$f" --far"#
);

/// Shows the terminal of an agent over there to the user, with the same program. It is there, for it has told of the agent.
pub const VISIT: &str = concat!(
    places!(),
    r#"k=$(uname -sm | tr " " -); f="$d/far-$1-$k"; s=$([ -x "$f" ] && "#,
    sum!(),
    r#" < "$f"); case " $4 " in *" $k=${s%% *} "*) WHODO_LANG="$2" exec "$f" --visit "$3" "$5" ;; esac; exit 72"#
);

/// Takes all of it away again, and nothing else; ends well if nothing is left.
pub const CLEAN: &str = concat!(
    places!(),
    r#"for p in "$d" "$o"; do rm -f "$p"/far-*; rmdir "$p"; done 2>/dev/null; "#,
    r#"for f in "$d"/far-* "$o"/far-*; do [ ! -e "$f" ] || exit 1; done"#
);

/// Where this program is, if the running one is another, as in tests.
pub static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

fn program() -> Option<PathBuf> {
    PROGRAM.get().cloned().or_else(|| std::env::current_exe().ok())
}

/// Which program this is: another version or build gets its own place over there.
pub static BUILD: LazyLock<String> = LazyLock::new(|| {
    let mut all = DefaultHasher::new();
    PARTS.hash(&mut all);
    if PARTS.is_empty() {
        program().and_then(|path| std::fs::read(path).ok()).hash(&mut all);
    }
    format!("{}-{:016x}", env!("CARGO_PKG_VERSION"), all.finish())
});

/// What `uname -sm` says here.
const OWN: &str = match (std::env::consts::OS.as_bytes(), std::env::consts::ARCH.as_bytes()) {
    (b"macos", b"aarch64") => "Darwin arm64",
    (b"macos", _) => "Darwin x86_64",
    (_, b"aarch64") => "Linux aarch64",
    _ => "Linux x86_64",
};

/// The programs that may run over there, each as `SYSTEM=SHA-256`.
pub static SUMS: LazyLock<String> = LazyLock::new(|| {
    let mut all: Vec<(&str, String)> = PARTS.iter().map(|(kind, sum, _)| (*kind, (*sum).to_owned())).collect();
    if !all.iter().any(|(kind, _)| *kind == OWN)
        && let Some(own) = program().and_then(|path| std::fs::File::open(path).ok())
        && let Ok(done) = Command::new("sh").args(["-c", sum!()]).stdin(own).output()
    {
        all.extend(String::from_utf8_lossy(&done.stdout).split_whitespace().next().map(|sum| (OWN, sum.to_owned())));
    }
    all.iter().map(|(kind, sum)| format!("{}={sum}", kind.replace(' ', "-"))).collect::<Vec<_>>().join(" ")
});

/// The program for a system, packed with gzip.
pub fn part_for(kind: &str) -> Option<Vec<u8>> {
    if let Some((.., part)) = PARTS.iter().find(|(name, ..)| *name == kind) {
        return Some(part.to_vec());
    }
    // A build from source has no parts, but itself.
    let program = program().filter(|_| kind == OWN)?;
    let packed = Command::new("gzip").arg("-c").arg(program).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    packed.status.success().then_some(packed.stdout)
}
