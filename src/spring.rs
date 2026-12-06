//! Damped spring used for the expand/collapse animation.

/// 1-D spring. `x` goes from 0 (collapsed) to 1 (expanded) with slight overshoot.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
}

impl Spring {
    pub fn new(x: f32) -> Self {
        Self { x, v: 0.0, target: x }
    }

    /// Advances by `dt` seconds (sub-stepped for stability). `k` = stiffness, `c` = damping.
    pub fn step(&mut self, dt: f32, k: f32, c: f32) {
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let a = -k * (self.x - self.target) - c * self.v;
            self.v += a * h;
            self.x += self.v * h;
            left -= h;
        }
        if self.settled() {
            self.x = self.target;
            self.v = 0.0;
        }
    }

    /// True when position and velocity are negligible.
    pub fn settled(&self) -> bool {
        (self.x - self.target).abs() < 5e-4 && self.v.abs() < 5e-3
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settles_in_under_a_second() {
        let mut s = Spring::new(0.0);
        s.target = 1.0;
        let mut t = 0.0;
        while !s.settled() && t < 2.0 {
            s.step(1.0 / 60.0, 320.0, 23.0);
            t += 1.0 / 60.0;
        }
        assert!(s.settled());
        assert!(t < 1.0, "took {t}s");
        assert_eq!(s.x, 1.0);
    }
}
