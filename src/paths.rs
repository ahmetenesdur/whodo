//! Where things are.

use std::env;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub static HOME: LazyLock<PathBuf> = LazyLock::new(|| env::home_dir().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| "/".into()));

/// The folders of the programs that whodo reads.
#[derive(Clone, Debug)]
pub struct Folders {
    pub home: PathBuf,
    pub paseo: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
    /// Where OpenCode keeps its states, and its settings.
    pub opencode: PathBuf,
    pub opencode_config: PathBuf,
    /// The settings of Paseo's app, which has its daemon in the folder above.
    pub app: PathBuf,
}

impl Folders {
    /// Those of this user.
    pub fn own() -> Folders {
        let set = |variable: &str, default: &str| {
            env::var_os(variable).filter(|v| !v.is_empty()).map_or_else(|| HOME.join(default), PathBuf::from)
        };
        Folders {
            home: HOME.clone(),
            paseo: set("PASEO_HOME", ".paseo"),
            claude: set("CLAUDE_CONFIG_DIR", ".claude"),
            codex: set("CODEX_HOME", ".codex"),
            opencode: xdg(&HOME, "XDG_STATE_HOME", ".local/state").join("opencode"),
            opencode_config: xdg(&HOME, "XDG_CONFIG_HOME", ".config").join("opencode"),
            app: if crate::sys::MAC { HOME.join("Library/Application Support") } else { xdg(&HOME, "XDG_CONFIG_HOME", ".config") }
                .join("Paseo/desktop-settings.json"),
        }
    }

    /// Those of omp: its own and one for every profile, also where `omp config init-xdg` or a variable puts them.
    pub fn omp(&self) -> Vec<PathBuf> {
        let mut found = vec![self.home.join(".omp/agent")];
        found.extend(entries(self.home.join(".omp/profiles")).into_iter().map(|p| p.join("agent")));
        for (variable, default) in [("XDG_DATA_HOME", ".local/share"), ("XDG_STATE_HOME", ".local/state"), ("XDG_CONFIG_HOME", ".config")] {
            let base = xdg(&self.home, variable, default);
            found.push(base.join("omp"));
            found.extend(entries(base.join("omp/profiles")));
        }
        found.extend(env::var_os("PI_CODING_AGENT_DIR").map(PathBuf::from));
        found.retain(|p| p.is_dir());
        found.sort();
        found.dedup();
        found
    }
}

/// Whether a folder has a Git repository in it, or is a worktree, where `.git` is a file. An empty `.git` is none: on Linux the
/// sandbox of Codex makes such folders, also in /tmp itself.
pub fn is_repository(folder: &Path) -> bool {
    let git = folder.join(".git");
    git.join("HEAD").exists() || git.is_file()
}

/// An XDG base directory; the standard says to ignore relative paths.
fn xdg(home: &Path, variable: &str, default: &str) -> PathBuf {
    env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(default))
}

/// whodo's folder under such a directory.
pub fn base(variable: &str, default: &str) -> PathBuf {
    xdg(&HOME, variable, default).join("whodo")
}

/// The files and folders in a folder, by name; nothing if it cannot be read.
pub fn entries(folder: impl AsRef<std::path::Path>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    found.sort();
    found
}

/// The text of a settings file. Others may write to its folder, and what has that name there may be a pipe or a device, which
/// never ends.
pub fn settings(path: impl AsRef<Path>) -> Option<String> {
    let file = File::options().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let mut text = String::new();
    (file.metadata().ok()?.is_file() && file.take(1_000_000).read_to_string(&mut text).is_ok()).then_some(text)
}

/// The last part of a path, as text.
pub fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
