//! Persistent settings and recent-repository state.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Add a Signed-off-by trailer to commits.
    pub signoff: bool,
    /// `git pull --autostash` before updating.
    pub auto_stash: bool,
    /// "merge", "rebase" or "ff-only".
    pub pull_mode: String,
    /// Number of commits loaded into the log graph.
    pub log_limit: usize,
    /// Ask before destructive actions such as hard reset or force branch deletion.
    pub confirm_destructive: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            signoff: false,
            auto_stash: true,
            pull_mode: "merge".into(),
            log_limit: 1000,
            confirm_destructive: true,
        }
    }
}

impl Settings {
    pub fn pull_mode_enum(&self) -> crate::git::PullMode {
        match self.pull_mode.as_str() {
            "rebase" => crate::git::PullMode::Rebase,
            "ff-only" => crate::git::PullMode::FfOnly,
            _ => crate::git::PullMode::Merge,
        }
    }

    pub fn cycle_pull_mode(&mut self) {
        self.pull_mode = match self.pull_mode.as_str() {
            "merge" => "rebase".into(),
            "rebase" => "ff-only".into(),
            _ => "merge".into(),
        };
    }

    pub fn cycle_log_limit(&mut self) {
        self.log_limit = match self.log_limit {
            n if n < 2000 => 2000,
            n if n < 5000 => 5000,
            _ => 1000,
        };
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PersistedState {
    #[serde(default)]
    pub recent_repos: Vec<String>,
    #[serde(default)]
    pub last_repo: Option<String>,
    #[serde(default)]
    pub settings: Settings,
}

pub fn state_path() -> PathBuf {
    if let Ok(p) = std::env::var("GITCHARM_STATE") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("GitCharm Desktop")
        .join("state.json")
}

pub fn load_state() -> PersistedState {
    match std::fs::read_to_string(state_path()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => PersistedState::default(),
    }
}

pub fn save_state(state: &PersistedState) {
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(s) = serde_json::to_string_pretty(state) {
        let _ = std::fs::write(path, s);
    }
}
