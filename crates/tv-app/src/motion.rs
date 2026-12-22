//! Movement on screen. Navigation never waits for it. From CatTube (MIT, see
//! `LICENSE-CatTube.txt`).

/// How fast the highlight follows the focus, in seconds.
pub const FOCUS: f32 = 0.24;

/// Preserve velocity when a held arrow changes the destination again.
#[derive(Clone, Copy)]
pub struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
    at: f64,
}

impl Spring {
    pub fn new(value: f32, now: f64) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            at: now,
        }
    }

    pub fn sample(
        &mut self,
        target: f32,
        now: f64,
        response: f32,
        damping: f32,
    ) -> (f32, f32, bool) {
        let gap = (now - self.at).max(0.0);
        self.at = now;
        let k = (std::f32::consts::TAU / response.max(0.05)).powi(2);
        let drag = 2.0 * damping * k.sqrt();
        // A hidden window resumes at rest, without replaying old movement.
        let mut dt = if gap > 0.25 {
            (self.value, self.velocity) = (self.target, 0.0);
            0.0
        } else {
            gap as f32
        };
        while dt > 0.0 {
            let h = dt.min(1.0 / 240.0);
            self.velocity += (-k * (self.value - self.target) - drag * self.velocity) * h;
            self.value += self.velocity * h;
            dt -= h;
        }
        self.target = target;
        let scale = target.abs().max(1.0);
        let moving =
            (self.value - target).abs() > 1e-3 * scale || self.velocity.abs() > 1e-2 * scale;
        if !moving {
            (self.value, self.velocity) = (target, 0.0);
        }
        (self.value, self.velocity, moving)
    }
}
