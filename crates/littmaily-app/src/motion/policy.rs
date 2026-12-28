//! Modes are presets over knobs — never `if animation_mode` at call sites.
//! Every effect queries policy AT SPAWN TIME. Reduced-motion clamps this table.
use crate::motion::power::RunMode;
use std::time::Duration;

pub mod timing {
    use std::time::Duration;
    pub const CALM_FADE: Duration = Duration::from_millis(120);
    pub const LIVELY_SPRING: Duration = Duration::from_millis(250);
    pub const SETTLE: Duration = Duration::from_millis(200);
    pub const WAKE_CROSSFADE: Duration = Duration::from_millis(300);
    pub const FIRST_RUN_FLOURISH: Duration = Duration::from_millis(2000);
    pub const AMBIENT_LIVELY: Duration = Duration::from_millis(33);
    pub const INTERACTING: Duration = Duration::from_millis(16);
    pub const FROZEN_REFRESH: Duration = Duration::from_secs(600);
    pub const AUTO_SWITCH_IDLE_GATE: Duration = Duration::from_millis(1000);
    pub const UNDO_WINDOW: Duration = Duration::from_secs(5);
    pub const EFFECT_CAP: Duration = Duration::from_millis(300);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ambient {
    Off,
    FrozenFrame,
    Live,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Springs {
    Instant,
    Live,
} // Instant = 120ms fade, NOT a hard cut
#[derive(Clone, Copy, PartialEq)]
pub enum Particles {
    Off,
    Sparse,
    Full,
}

#[derive(Clone, Copy)]
pub struct FxPolicy {
    pub ambient: Ambient,
    pub springs: Springs,
    pub particles: Particles,
    pub cadence: Option<Duration>,
    pub toast_motion: bool,
    pub audio: bool,
}

impl FxPolicy {
    pub const CALM: Self = Self {
        ambient: Ambient::FrozenFrame,
        springs: Springs::Instant,
        particles: Particles::Off,
        cadence: None,
        toast_motion: true,
        audio: true,
    };
    pub const LIVELY: Self = Self {
        ambient: Ambient::Live,
        springs: Springs::Live,
        particles: Particles::Full,
        cadence: Some(timing::AMBIENT_LIVELY),
        toast_motion: true,
        audio: true,
    };

    pub fn for_mode(mode: RunMode, reduced_motion: bool) -> Self {
        let p = match mode {
            RunMode::Calm => Self::CALM,
            RunMode::Lively => Self::LIVELY,
        };
        if reduced_motion {
            p.reduced_motion()
        } else {
            p
        }
    }

    /// Accessibility clamp. Fades survive; real motion does not.
    pub fn reduced_motion(self) -> Self {
        Self {
            ambient: Ambient::FrozenFrame,
            springs: Springs::Instant,
            particles: Particles::Off,
            cadence: None,
            toast_motion: false,
            ..self
        }
    }

    pub fn state_change(self) -> Duration {
        match self.springs {
            Springs::Instant => timing::CALM_FADE,
            Springs::Live => timing::LIVELY_SPRING,
        }
    }

    pub fn particle_count(self, full: usize) -> usize {
        match self.particles {
            Particles::Off => 0,
            Particles::Sparse => full / 3,
            Particles::Full => full,
        }
    }
}
