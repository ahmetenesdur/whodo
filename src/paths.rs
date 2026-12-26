//! Where things are.

use std::env;
use std::path::PathBuf;
use std::sync::LazyLock;

pub static HOME: LazyLock<PathBuf> = LazyLock::new(|| env::home_dir().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| "/".into()));

/// The folders of the programs that whodo reads.
#[derive(Clone, Debug)]
pub struct Folders {
    pub home: PathBuf,
    pub paseo: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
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
        }
    }

    /// Those of omp: its own and one for every profile.
    pub fn omp(&self) -> Vec<PathBuf> {
        let mut found = vec![self.home.join(".omp/agent")];
        found.extend(entries(self.home.join(".omp/profiles")).into_iter().map(|p| p.join("agent")));
        found.retain(|p| p.is_dir());
        found
    }
}

/// whodo's folder under an XDG base directory; the standard says to ignore relative paths.
pub fn base(variable: &str, default: &str) -> PathBuf {
    let path = env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute());
    path.unwrap_or_else(|| HOME.join(default)).join("whodo")
}

/// The files and folders in a folder, by name; nothing if it cannot be read.
pub fn entries(folder: impl AsRef<std::path::Path>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
    found.sort();
    found
}

/// The last part of a path, as text.
pub fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
