//! Presentation timing shared by both themes. No navigation waits for motion.

pub const FOCUS: f32 = 0.24;
pub const PAGE: f32 = 0.24;
pub const SHEET: f32 = 0.22;
/// From one background picture to the next.
pub const PICTURE: f32 = 0.6;

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// A content change starts a fresh entrance; focus changes keep it running.
#[derive(Clone)]
pub struct Entrance<K> {
    key: K,
    since: f64,
}

impl<K: PartialEq> Entrance<K> {
    pub fn settled(key: K, now: f64, seconds: f32) -> Self {
        Self {
            key,
            since: now - f64::from(seconds),
        }
    }

    pub fn sample(&mut self, key: K, now: f64, seconds: f32) -> f32 {
        if self.key != key {
            self.key = key;
            self.since = now;
        }
        ease_out(((now - self.since) / f64::from(seconds.max(0.001))) as f32)
    }
}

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

/// Every picture is a big texture, so no more than this many at once.
const PICTURES: usize = 4;

/// Pictures that fade into each other, and into nothing. Each one has a share
/// of what is seen, and every change starts from the shares at that moment.
#[derive(Clone, Default)]
pub struct Crossfade {
    /// From the bottom up: the picture and its share when the fade started.
    pictures: Vec<(String, f32)>,
    /// The picture that fades in or stays. The others fade out.
    target: Option<String>,
    since: f64,
}

impl Crossfade {
    /// What to draw, from the bottom up, each with its alpha, and whether it
    /// still moves. `opacity` is the alpha of a picture on its own. `load`
    /// gives a picture once it is there. Until then the last one stays.
    pub fn sample<T>(
        &mut self,
        wanted: Option<&str>,
        now: f64,
        opacity: f32,
        load: impl Fn(&str) -> Option<T>,
    ) -> (Vec<(T, f32)>, bool) {
        let mut k = self.progress(now);
        // Pictures that have faded out, or are no longer in memory. One of
        // those fades in again when it is back.
        let target = self.target.take();
        self.pictures.retain(|(name, from)| {
            let stays = target.as_ref() == Some(name) || from * (1.0 - k) > 0.0;
            stays && load(name).is_some()
        });
        self.target = target.filter(|t| self.has(t));
        let next = match wanted {
            Some(w) if load(w).is_some() && (self.has(w) || self.pictures.len() < PICTURES) => {
                wanted
            }
            Some(_) => self.target.as_deref(),
            None => None,
        }
        .map(str::to_string);
        if next != self.target {
            for i in 0..self.pictures.len() {
                self.pictures[i].1 = self.share(i, k);
            }
            if let Some(name) = next.as_ref().filter(|n| !self.has(n)) {
                self.pictures.push((name.clone(), 0.0));
            }
            (self.target, self.since, k) = (next, now, 0.0);
        }
        // A picture covers a part of those below it. They get more alpha for
        // that, or the screen would turn darker halfway.
        let mut above = 0.0f32;
        let mut drawn = Vec::new();
        for (i, (name, _)) in self.pictures.iter().enumerate().rev() {
            let share = self.share(i, k) * opacity;
            let alpha = (share / (1.0 - above).max(f32::EPSILON)).min(1.0);
            above += share;
            drawn.extend(load(name).map(|picture| (picture, alpha)));
        }
        drawn.reverse();
        (drawn, k < 1.0 && !self.pictures.is_empty())
    }

    fn has(&self, name: &str) -> bool {
        self.pictures.iter().any(|(n, _)| n == name)
    }

    fn progress(&self, now: f64) -> f32 {
        let t = ((now - self.since) / f64::from(PICTURE)).clamp(0.0, 1.0) as f32;
        1.0 - (1.0 - t).powi(2)
    }

    fn share(&self, i: usize, k: f32) -> f32 {
        let (name, from) = &self.pictures[i];
        let to = f32::from(self.target.as_ref() == Some(name));
        from + (to - from) * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much of each of the pictures `a` to `f` is seen in the end.
    fn seen(drawn: &[(char, f32)]) -> [f32; 6] {
        let mut seen = [0.0; 6];
        for (name, alpha) in drawn {
            for s in &mut seen {
                *s *= 1.0 - alpha;
            }
            seen[*name as usize - 'a' as usize] += alpha;
        }
        seen
    }

    /// Play `(from when, wanted)` at 100 frames a second and check that
    /// nothing jumps. Gives what is seen in every frame.
    fn play(opacity: f32, seconds: f64, steps: &[(f64, Option<&str>)]) -> Vec<[f32; 6]> {
        let mut fade = Crossfade::default();
        let mut frames = Vec::<[f32; 6]>::new();
        for frame in 0..=(seconds * 100.0) as u32 {
            let now = 5.0 + f64::from(frame) / 100.0;
            let step = steps.iter().rfind(|s| now - 5.0 >= s.0 - 1e-6);
            let (drawn, _) = fade.sample(step.unwrap().1, now, opacity, |n| n.chars().next());
            assert!(drawn.len() <= PICTURES);
            let new = seen(&drawn);
            assert!(new.iter().sum::<f32>() <= opacity + 1e-3);
            for (old, new) in frames.last().unwrap_or(&[0.0; 6]).iter().zip(&new) {
                assert!((old - new).abs() < 0.04, "{old} to {new} in frame {frame}");
            }
            frames.push(new);
        }
        frames
    }

    #[test]
    fn a_picture_fades_out_when_nothing_is_selected() {
        for opacity in [150.0 / 255.0, 1.0] {
            let frames = play(opacity, 2.0, &[(0.0, Some("a")), (1.0, None)]);
            assert!((frames[100][0] - opacity).abs() < 1e-3);
            assert!(frames[120][0] > 0.2 * opacity && frames[120][0] < 0.8 * opacity);
            assert_eq!(frames[170][0], 0.0);
        }
    }

    #[test]
    fn pictures_fade_into_each_other_without_a_dark_moment() {
        for opacity in [150.0 / 255.0, 1.0] {
            let steps = [(0.0, Some("a")), (1.0, Some("b")), (1.2, Some("c"))];
            for frame in &play(opacity, 2.0, &steps)[100..] {
                assert!((frame.iter().sum::<f32>() - opacity).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn the_selection_can_change_in_the_middle_of_a_fade() {
        let steps = [
            (0.0, Some("a")),
            (0.3, None),
            (0.5, Some("a")),
            (0.6, Some("b")),
            (0.7, Some("a")),
            (0.8, None),
            (0.9, Some("c")),
        ];
        let last = play(1.0, 2.0, &steps).pop().unwrap();
        assert_eq!(last, [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        // Faster than the pictures can fade.
        let names = ["a", "b", "c", "d", "e", "f"];
        let steps: Vec<_> = (0..60)
            .map(|i| (f64::from(i) * 0.05, Some(names[i as usize % 6])))
            .collect();
        let last = play(1.0, 5.0, &steps).pop().unwrap();
        assert_eq!(last, [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_picture_stays_until_the_next_one_is_loaded() {
        let mut fade = Crossfade::default();
        let only = |there: &'static str| move |n: &str| there.contains(n).then(|| n.to_string());
        let a = || vec![("a".to_string(), 1.0)];
        fade.sample(Some("a"), 1.0, 1.0, only("a"));
        assert_eq!(fade.sample(Some("a"), 2.0, 1.0, only("a")), (a(), false));
        assert_eq!(fade.sample(Some("b"), 3.0, 1.0, only("a")), (a(), false));
        assert_eq!(fade.sample(Some("b"), 4.0, 1.0, only("ab")).0[0], a()[0]);
        fade.sample(Some("b"), 5.0, 1.0, only("ab"));
        // Out of memory, and back.
        assert_eq!(fade.sample(Some("b"), 6.0, 1.0, only("a")), (vec![], false));
        let (drawn, moves) = fade.sample(Some("b"), 7.0, 1.0, only("b"));
        assert_eq!((drawn[0].1, moves), (0.0, true));
        assert_eq!(fade.sample(Some("b"), 8.0, 1.0, only("b")).0[0].1, 1.0);
    }

    #[test]
    fn entrances_restart_for_content_and_settle() {
        let mut entry = Entrance::settled("home", 0.0, PAGE);
        assert_eq!(entry.sample("home", 0.0, PAGE), 1.0);
        assert_eq!(entry.sample("settings", 1.0, PAGE), 0.0);
        let halfway = entry.sample("settings", 1.12, PAGE);
        assert!(halfway > 0.5 && halfway < 1.0);
        assert_eq!(entry.sample("settings", 1.3, PAGE), 1.0);
        assert_eq!(entry.sample("home", 1.31, PAGE), 0.0);
    }

    #[test]
    fn rapid_retargeting_preserves_position_and_velocity() {
        let mut spring = Spring::new(0.0, 0.0);
        spring.sample(1.0, 0.0, FOCUS, 1.0);
        let (value, velocity, _) = spring.sample(1.0, 0.06, FOCUS, 1.0);
        assert!(value > 0.0 && value < 1.0 && velocity > 0.0);
        let (redirected, speed, _) = spring.sample(0.0, 0.06, FOCUS, 1.0);
        assert_eq!((value, velocity), (redirected, speed));
        for frame in 1..=60 {
            spring.sample(0.0, 0.06 + f64::from(frame) / 60.0, FOCUS, 1.0);
        }
        assert_eq!(spring.sample(0.0, 1.1, FOCUS, 1.0), (0.0, 0.0, false));
    }

    #[test]
    fn focus_does_not_overshoot_and_stops_requesting_frames() {
        for fps in [30, 60, 120] {
            let mut spring = Spring::new(0.0, 0.0);
            spring.sample(1.0, 0.0, FOCUS, 1.0);
            let mut previous = 0.0;
            for frame in 1..=fps {
                let (value, _, _) =
                    spring.sample(1.0, f64::from(frame) / f64::from(fps), FOCUS, 1.0);
                assert!(value >= previous && value <= 1.0);
                previous = value;
            }
            assert_eq!(spring.sample(1.0, 1.1, FOCUS, 1.0), (1.0, 0.0, false));
        }
    }

    #[test]
    fn waking_does_not_replay_motion_or_skip_the_next_change() {
        let mut spring = Spring::new(0.0, 0.0);
        spring.sample(1.0, 0.0, FOCUS, 1.0);
        spring.sample(1.0, 0.03, FOCUS, 1.0);
        assert_eq!(spring.sample(1.0, 20.0, FOCUS, 1.0), (1.0, 0.0, false));
        assert_eq!(spring.sample(0.0, 40.0, FOCUS, 1.0), (1.0, 0.0, true));
        let (value, _, _) = spring.sample(0.0, 40.016, FOCUS, 1.0);
        assert!(value > 0.0 && value < 1.0);
    }
}
