//! A plan, not a mode. Auto default; manual choice overrides forever.
//! Probe: Linux sysfs (verifiable with `cat`). Other platforms return NoBattery
//! until we swap in starship-battery — isolated to `probe()` on purpose.

use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum PowerPlan {
    Calm,
    Lively,
    #[default]
    Auto,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunMode {
    Calm,
    Lively,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PowerState {
    OnAC,
    OnBattery,
    NoBattery,
}

pub const POWER_POLL_SECS: u64 = 30;

pub fn resolve(plan: PowerPlan, power: PowerState) -> RunMode {
    match plan {
        PowerPlan::Calm => RunMode::Calm,
        PowerPlan::Lively => RunMode::Lively,
        PowerPlan::Auto => match power {
            PowerState::OnAC | PowerState::NoBattery => RunMode::Lively,
            PowerState::OnBattery => RunMode::Calm,
        },
    }
}

#[cfg(target_os = "linux")]
fn probe() -> PowerState {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return PowerState::NoBattery;
    };
    let mut saw_battery = false;
    let mut mains_online: Option<bool> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        let kind = kind.trim();
        if kind.eq_ignore_ascii_case("Battery") {
            saw_battery = true;
            let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
            match status.trim() {
                "Discharging" => return PowerState::OnBattery,
                "Charging" | "Full" | "Not charging" => return PowerState::OnAC,
                _ => {}
            }
        } else if kind.eq_ignore_ascii_case("Mains") {
            if let Ok(v) = std::fs::read_to_string(p.join("online")) {
                mains_online = Some(v.trim() == "1");
            }
        }
    }
    if !saw_battery {
        return PowerState::NoBattery;
    }
    match mains_online {
        Some(true) => PowerState::OnAC,
        Some(false) => PowerState::OnBattery,
        None => PowerState::NoBattery,
    }
}

#[cfg(not(target_os = "linux"))]
fn probe() -> PowerState {
    // TODO(step 1b): starship-battery manager for macOS/Windows.
    PowerState::NoBattery
}

/// Background poller. Pushes only on CHANGE and wakes the UI once per change —
/// event-driven, never a per-frame poll.
pub fn spawn_poller(ctx: egui::Context) -> std::sync::mpsc::Receiver<PowerState> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("power-probe".into())
        .spawn(move || {
            let mut last = probe();
            if tx.send(last).is_err() {
                return;
            }
            loop {
                std::thread::sleep(Duration::from_secs(POWER_POLL_SECS));
                let now = probe();
                if now != last {
                    last = now;
                    if tx.send(now).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            }
        });
    rx
}
