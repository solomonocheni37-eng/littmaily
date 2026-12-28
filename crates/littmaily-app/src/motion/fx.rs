//! Bounded 2D effects. Every effect obeys EFFECT_CAP or is a fade.
//! `kill_at` lets settle() fast-forward in-flight effects when going to sleep.

use crate::motion::policy::{FxPolicy, timing};
use crate::theme;
use egui::{Color32, Painter, Pos2, Rect, Vec2};
use rand::Rng;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum EffectKind {
    Puff,
    Float,
    Flash,
}

pub struct Effect {
    pub kind: EffectKind,
    pub born: Instant,
    pub ends_at: Instant,
    pub kill_at: Option<Instant>,
    pub pos: Pos2,
    pub vel: Vec2,
    pub text: String,
    pub color: Color32,
    pub size: f32,
}

#[derive(Default)]
pub struct Fx {
    items: Vec<Effect>,
}

impl Fx {
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn push(&mut self, e: Effect) {
        if self.items.len() < 400 {
            self.items.push(e);
        }
    }

    /// Calm: one 120ms fade instead of motion. Lively: a real puff.
    pub fn puff(&mut self, pos: Pos2, color: Color32, policy: &FxPolicy, now: Instant) {
        let n = policy.particle_count(18);
        if n == 0 {
            self.push(Effect {
                kind: EffectKind::Flash,
                born: now,
                ends_at: now + timing::CALM_FADE,
                kill_at: Some(now + timing::CALM_FADE),
                pos,
                vel: Vec2::ZERO,
                text: String::new(),
                color,
                size: 26.0,
            });
            return;
        }
        let mut r = rand::thread_rng();
        for _ in 0..n {
            let a = r.gen_range(0.0..std::f32::consts::TAU);
            let sp = r.gen_range(60.0..190.0);
            let ttl = r.gen_range(180..300);
            self.push(Effect {
                kind: EffectKind::Puff,
                born: now,
                ends_at: now + Duration::from_millis(ttl),
                kill_at: Some(now + timing::SETTLE),
                pos,
                vel: egui::vec2(a.cos() * sp, a.sin() * sp - 40.0),
                text: String::new(),
                color,
                size: r.gen_range(2.0..4.5),
            });
        }
    }

    pub fn float(
        &mut self,
        pos: Pos2,
        text: &str,
        color: Color32,
        policy: &FxPolicy,
        now: Instant,
    ) {
        let ttl = if policy.toast_motion {
            timing::LIVELY_SPRING * 3
        } else {
            timing::CALM_FADE
        };
        self.push(Effect {
            kind: EffectKind::Float,
            born: now,
            ends_at: now + ttl,
            kill_at: Some(now + timing::SETTLE),
            pos,
            vel: egui::vec2(0.0, -34.0),
            text: text.to_string(),
            color,
            size: 15.0,
        });
    }

    /// Golden-hour placeholder until the wgpu desk scene lands (Step 3).
    pub fn flash(&mut self, color: Color32, policy: &FxPolicy, now: Instant) {
        let ttl = policy.state_change() * 2;
        self.push(Effect {
            kind: EffectKind::Flash,
            born: now,
            ends_at: now + ttl,
            kill_at: Some(now + timing::SETTLE),
            pos: Pos2::ZERO,
            vel: Vec2::ZERO,
            text: String::new(),
            color,
            size: 1.0,
        });
    }

    pub fn tick(&mut self, dt: f32, now: Instant) {
        for e in &mut self.items {
            match e.kind {
                EffectKind::Puff => {
                    e.vel.y += 260.0 * dt;
                    e.vel *= 1.0 - 1.6 * dt;
                    e.pos += e.vel * dt;
                }
                EffectKind::Float => {
                    e.pos += e.vel * dt;
                }
                EffectKind::Flash => {}
            }
        }
        self.items.retain(|e| now < e.ends_at);
    }

    /// Go-to-sleep: fast-forward everything to its kill point.
    pub fn settle(&mut self, now: Instant) {
        for e in &mut self.items {
            if let Some(k) = e.kill_at {
                e.ends_at = e.ends_at.min(k);
            }
        }
        self.items.retain(|e| now < e.ends_at);
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.items.iter().map(|e| e.ends_at).min()
    }

    pub fn draw(&self, painter: &Painter, now: Instant, screen: Rect) {
        for e in &self.items {
            let total = (e.ends_at - e.born).as_secs_f32().max(0.001);
            let t = ((now - e.born).as_secs_f32() / total).clamp(0.0, 1.0);
            let alpha = 1.0 - t * t;
            let c = e.color.gamma_multiply(alpha);
            match e.kind {
                EffectKind::Puff => {
                    painter.circle_filled(e.pos, e.size * (1.0 - t * 0.5), c);
                }
                EffectKind::Float => {
                    painter.text(
                        e.pos,
                        egui::Align2::CENTER_CENTER,
                        &e.text,
                        egui::FontId::proportional(e.size),
                        c,
                    );
                }
                EffectKind::Flash => {
                    if e.pos == Pos2::ZERO {
                        painter.rect_filled(screen, 0.0, c.gamma_multiply(0.22));
                    } else {
                        painter.circle_filled(e.pos, e.size * (1.0 + t), c.gamma_multiply(0.5));
                    }
                }
            }
        }
    }
}

pub fn warm() -> Color32 {
    theme::GOLD
}
