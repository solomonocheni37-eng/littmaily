//! THE most important file in the battery story. One clock for the whole app.
//!
//! Contract:
//! - Everything wanting a future frame registers a deadline; we request the MIN.
//! - Calm + no effects + no timers ⇒ request NOTHING ⇒ the app sleeps.
//! - Lively: 33ms ambient, 16ms while interacting; frozen behavior on focus loss.
//! - Acceptance test: calm + idle ⇒ zero repaints (debug log goes silent).

use crate::motion::policy::{FxPolicy, timing};
use crate::motion::power::RunMode;
use std::time::{Duration, Instant};

pub struct RepaintGovernor {
    deadlines: Vec<Instant>,
    frames: u64,
    window_start: Instant,
    pub frames_per_min: f32,
    pub last_request: Option<Duration>,
    pub show_debug: bool,
}

impl Default for RepaintGovernor {
    fn default() -> Self {
        Self {
            deadlines: Vec::new(),
            frames: 0,
            window_start: Instant::now(),
            frames_per_min: 0.0,
            last_request: None,
            show_debug: false,
        }
    }
}

impl RepaintGovernor {
    pub fn begin_frame(&mut self) {
        self.deadlines.clear();
        self.frames += 1;
        let elapsed = self.window_start.elapsed().as_secs_f32();
        if elapsed >= 5.0 {
            self.frames_per_min = self.frames as f32 * 60.0 / elapsed;
            self.frames = 0;
            self.window_start = Instant::now();
        }
    }

    pub fn at(&mut self, when: Instant) {
        self.deadlines.push(when);
    }
    pub fn in_(&mut self, d: Duration) {
        self.at(Instant::now() + d);
    }
    pub fn maybe(&mut self, when: Option<Instant>) {
        if let Some(w) = when {
            self.at(w);
        }
    }

    pub fn finish(
        &mut self,
        ctx: &egui::Context,
        mode: RunMode,
        policy: FxPolicy,
        interacting: bool,
        focused: bool,
    ) {
        let now = Instant::now();
        let mut next = self.deadlines.iter().copied().min();

        if mode == RunMode::Lively && focused {
            if let Some(cadence) = policy.cadence {
                let step = if interacting {
                    timing::INTERACTING
                } else {
                    cadence
                };
                let ambient = now + step;
                next = Some(next.map_or(ambient, |n| n.min(ambient)));
            }
        }

        self.last_request = next.map(|n| n.saturating_duration_since(now));
        match self.last_request {
            Some(d) => {
                tracing::debug!(target: "governor", in_ms = d.as_millis(), "repaint");
                ctx.request_repaint_after(d);
            }
            None => {
                // Nothing requested. The app is asleep until the OS sends input.
            }
        }
    }

    pub fn debug_line(&self, mode: RunMode, fx: usize) -> String {
        let (rate, next) = match self.last_request {
            Some(d) => (
                format!("{:.0} f/min", self.frames_per_min),
                format!("{}ms", d.as_millis()),
            ),
            None => ("idle".to_string(), "sleep".to_string()),
        };
        format!("{:?} · fx {fx} · {rate} · next {next}", mode)
    }
}
