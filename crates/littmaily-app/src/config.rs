//! Non-sensitive prefs. Plain JSON next to app.db (mail data stays encrypted).
use crate::motion::power::PowerPlan;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub power_plan: PowerPlan,
    pub reduced_motion: bool,
    #[serde(default = "default_true")]
    pub sender_icons: bool,
    #[serde(default = "default_true")]
    pub avatar_services: bool,
    pub first_run_done: bool,
    pub nudge_shown: bool,
    pub show_debug: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            power_plan: PowerPlan::Auto,
            reduced_motion: false,
            sender_icons: true,
            avatar_services: true,
            first_run_done: false,
            nudge_shown: false,
            show_debug: false,
        }
    }
}

pub fn path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("littmaily")
        .join("config.json")
}

pub fn load() -> Config {
    std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(cfg: &Config) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(cfg) {
        if let Err(e) = std::fs::write(&p, bytes) {
            tracing::warn!("config save failed: {e}");
        }
    }
}
