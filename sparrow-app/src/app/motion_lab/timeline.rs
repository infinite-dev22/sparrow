use sparrow_motion::{
    Clock, ManualClock, MotionPhase, MotionProfile, MotionSettings, MotionToken,
    Spring,
};

pub(super) const TOKENS: [MotionToken; 3] = [
    MotionToken::Micro,
    MotionToken::Standard,
    MotionToken::Emphasized,
];
pub(super) const INSPECTION_LIMIT: f64 = 2.0;
pub(super) const STEP_SECONDS: f64 = 0.05;

pub(super) fn profile(
    token: MotionToken,
    phase: MotionPhase,
    reduced: bool,
) -> MotionProfile {
    token.profile_for(
        phase,
        MotionSettings {
            app_reduce_motion: reduced,
            ..MotionSettings::default()
        },
    )
}

#[derive(Clone, Copy)]
struct Fade {
    from: f64,
    target: f64,
    started: f64,
    duration: f64,
}

impl Fade {
    fn value(self, now: f64) -> f64 {
        let progress = ((now - self.started) / self.duration).clamp(0.0, 1.0);
        self.from + (self.target - self.from) * progress
    }

    fn settled(self, now: f64) -> bool {
        self.from == self.target || now >= self.started + self.duration
    }
}

#[derive(Clone, Copy)]
enum Track {
    Spring(Spring),
    Fade(Fade),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sample {
    pub(super) amount: f64,
    pub(super) spatial_position: f64,
    pub(super) velocity: f64,
    pub(super) settled: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Timeline {
    clock: ManualClock,
    tracks: [Track; 3],
    phase: MotionPhase,
    reduced: bool,
    target: f64,
}

impl Timeline {
    pub(super) fn new(phase: MotionPhase, reduced: bool) -> Self {
        let clock = ManualClock::default();
        let target = match phase {
            MotionPhase::Enter => 1.0,
            MotionPhase::Exit => 0.0,
        };
        let from = 1.0 - target;
        let tracks = TOKENS.map(|token| match profile(token, phase, reduced) {
            MotionProfile::Spring(config) => Track::Spring(
                Spring::new(config, from, target, &clock)
                    .expect("motion lab uses finite unit-range endpoints"),
            ),
            MotionProfile::ReducedFade { duration_seconds } => Track::Fade(Fade {
                from,
                target,
                started: clock.now_seconds(),
                duration: duration_seconds,
            }),
        });
        Self {
            clock,
            tracks,
            phase,
            reduced,
            target,
        }
    }

    pub(super) fn phase(self) -> MotionPhase {
        self.phase
    }

    pub(super) fn reduced(self) -> bool {
        self.reduced
    }

    pub(super) fn target(self) -> f64 {
        self.target
    }

    pub(super) fn time(self) -> f64 {
        self.clock.now_seconds()
    }

    pub(super) fn sample(self, index: usize) -> Sample {
        match self.tracks[index] {
            Track::Spring(spring) => {
                let state = spring.state();
                Sample {
                    amount: state.position,
                    spatial_position: state.position,
                    velocity: state.velocity,
                    settled: state.is_settled,
                }
            }
            Track::Fade(fade) => Sample {
                amount: fade.value(self.time()),
                spatial_position: 1.0,
                velocity: 0.0,
                settled: fade.settled(self.time()),
            },
        }
    }

    pub(super) fn settled(self) -> bool {
        self.tracks
            .iter()
            .enumerate()
            .all(|(index, _)| self.sample(index).settled)
    }

    pub(super) fn advance_by(&mut self, elapsed: f64) {
        self.clock
            .advance_by(elapsed)
            .expect("elapsed playback time is monotonic");
        for track in &mut self.tracks {
            if let Track::Spring(spring) = track {
                spring
                    .tick(&self.clock)
                    .expect("engine uses the shared playback clock");
            }
        }
    }

    pub(super) fn reverse(&mut self) {
        self.target = 1.0 - self.target;
        let phase = if self.target > 0.0 {
            MotionPhase::Enter
        } else {
            MotionPhase::Exit
        };
        let now = self.time();
        for (index, track) in self.tracks.iter_mut().enumerate() {
            match track {
                Track::Spring(spring) => {
                    spring.retarget(self.target, &self.clock).expect(
                        "reverse preserves the playback clock and unit target",
                    );
                }
                Track::Fade(fade) => {
                    let MotionProfile::ReducedFade { duration_seconds } =
                        profile(TOKENS[index], phase, true)
                    else {
                        unreachable!("reduced profiles contain no springs")
                    };
                    *fade = Fade {
                        from: fade.value(now),
                        target: self.target,
                        started: now,
                        duration: duration_seconds,
                    };
                }
            }
        }
    }

    /// Fixed-time inspection always starts from the selected phase's origin.
    pub(super) fn seek(self, time: f64) -> Self {
        let mut sample = Self::new(self.phase, self.reduced);
        let snapped = (time / STEP_SECONDS).round() * STEP_SECONDS;
        sample.advance_by(snapped.clamp(0.0, INSPECTION_LIMIT));
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_steps_are_repeatable_after_playback_and_reversal() {
        let initial = Timeline::new(MotionPhase::Enter, false);
        let fixed = initial.seek(0.2);
        let mut playback = initial;
        playback.advance_by(0.31);
        playback.reverse();
        playback.advance_by(0.13);
        let resampled = playback.seek(0.2);
        assert_eq!(fixed.time(), resampled.time());
        for index in 0..TOKENS.len() {
            assert_eq!(fixed.sample(index), resampled.sample(index));
            assert!(fixed.sample(index).amount > 0.0);
        }
        assert_eq!(initial.seek(-1.0).time(), 0.0);
        assert_eq!(initial.seek(3.0).time(), INSPECTION_LIMIT);
    }

    #[test]
    fn reversing_springs_preserves_velocity_and_settles_at_the_new_target() {
        let mut lab = Timeline::new(MotionPhase::Enter, false);
        lab.advance_by(0.05);
        let before = [lab.sample(0), lab.sample(1), lab.sample(2)];
        lab.reverse();
        for (index, sample) in before.into_iter().enumerate() {
            let reversed = lab.sample(index);
            assert!(sample.velocity > 0.0);
            assert_eq!(reversed.amount, sample.amount);
            assert_eq!(reversed.velocity, sample.velocity);
        }
        assert_eq!(lab.target(), 0.0);
        lab.advance_by(INSPECTION_LIMIT);
        assert!(lab.settled());
        assert_eq!(lab.sample(2).amount, 0.0);
    }

    #[test]
    fn reduced_motion_changes_color_progress_without_spatial_movement() {
        let mut lab = Timeline::new(MotionPhase::Exit, true);
        let start = lab.sample(0);
        lab.advance_by(0.035);
        let half = lab.sample(0);
        assert_eq!(start.spatial_position, half.spatial_position);
        assert_eq!(half.spatial_position, 1.0);
        assert_eq!(half.velocity, 0.0);
        assert!((half.amount - 0.5).abs() < 1e-9);
        lab.reverse();
        assert_eq!(lab.sample(0), half);
        lab.advance_by(0.1);
        assert!(lab.settled());
        assert_eq!(lab.sample(0).amount, 1.0);
    }
}
