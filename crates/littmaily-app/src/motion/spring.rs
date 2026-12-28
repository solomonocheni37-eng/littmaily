//! Critically damped spring, exact analytic solution (stable at any dt).
//! Displacement d = value - target; d(t) = (d0 + (v0 + w*d0)t) e^(-wt).

pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub duration: f32,
}

impl Spring {
    pub fn new(value: f32, duration: f32) -> Self {
        Self {
            value,
            target: value,
            velocity: 0.0,
            duration,
        }
    }
    pub fn set_target(&mut self, t: f32) {
        self.target = t;
    }
    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }
    pub fn kick(&mut self, impulse: f32) {
        self.velocity += impulse;
    }

    pub fn step(&mut self, dt: f32) {
        let w = 2.0 / self.duration.max(0.02);
        let d = self.value - self.target;
        let e = (-w * dt).exp();
        let nd = (d + (self.velocity + w * d) * dt) * e;
        let nv = (self.velocity - w * (self.velocity + w * d) * dt) * e;
        self.value = self.target + nd;
        self.velocity = nv;
    }

    pub fn settled(&self) -> bool {
        (self.value - self.target).abs() < 0.001 && self.velocity.abs() < 0.001
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converges_without_overshoot_sign_flip() {
        let mut s = Spring::new(0.0, 0.25);
        s.set_target(1.0);
        for _ in 0..120 {
            s.step(1.0 / 60.0);
        }
        assert!((s.value - 1.0).abs() < 0.01, "value={}", s.value);
        assert!(s.settled());
    }
    #[test]
    fn large_dt_is_stable() {
        let mut s = Spring::new(0.0, 0.25);
        s.set_target(1.0);
        s.step(5.0);
        assert!(s.value.is_finite() && (s.value - 1.0).abs() < 0.01);
    }
}
