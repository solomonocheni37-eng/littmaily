//! The battery heart. One policy table, one clock, bounded effects.
pub mod fx;
pub mod governor;
pub mod policy;
pub mod power;
pub mod spring;

use policy::timing;
use std::time::{Duration, Instant};

/// Mode-switch theater. Sleep = settle then freeze; Wake = crossfade.
/// The scene texture arrives at Step 3; the timing/settle contract lives here now.
#[derive(Clone, Copy, PartialEq)]
pub enum TheaterKind {
    Sleep,
    Wake,
}

pub struct Theater {
    pub kind: TheaterKind,
    pub started: Instant,
}

impl Theater {
    pub fn new(kind: TheaterKind) -> Self {
        Self {
            kind,
            started: Instant::now(),
        }
    }
    pub fn duration(&self) -> Duration {
        match self.kind {
            TheaterKind::Sleep => timing::SETTLE,
            TheaterKind::Wake => timing::WAKE_CROSSFADE,
        }
    }
    pub fn progress(&self, now: Instant) -> f32 {
        (now - self.started).as_secs_f32() / self.duration().as_secs_f32().max(0.001)
    }
    pub fn done(&self, now: Instant) -> bool {
        self.progress(now) >= 1.0
    }
    pub fn ends_at(&self) -> Instant {
        self.started + self.duration()
    }
}
