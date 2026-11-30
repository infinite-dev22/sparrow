//! UI-independent motion primitives for deterministic animation.

use std::{
    error::Error,
    f64::consts::{PI, TAU},
    fmt,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringConfig {
    response_seconds: f64,
    damping_ratio: f64,
    position_epsilon: f64,
    velocity_epsilon: f64,
}

impl SpringConfig {
    pub fn new(
        response_seconds: f64,
        damping_ratio: f64,
        position_epsilon: f64,
        velocity_epsilon: f64,
    ) -> Result<Self, MotionError> {
        for (name, value) in [
            ("response_seconds", response_seconds),
            ("damping_ratio", damping_ratio),
            ("position_epsilon", position_epsilon),
            ("velocity_epsilon", velocity_epsilon),
        ] {
            if !value.is_finite() {
                return Err(MotionError::NonFinite(name));
            }
        }
        if response_seconds <= 0.0 {
            return Err(MotionError::MustBePositive("response_seconds"));
        }
        if damping_ratio <= 0.0 {
            return Err(MotionError::MustBePositive("damping_ratio"));
        }
        if position_epsilon <= 0.0 {
            return Err(MotionError::MustBePositive("position_epsilon"));
        }
        if velocity_epsilon <= 0.0 {
            return Err(MotionError::MustBePositive("velocity_epsilon"));
        }

        Ok(Self {
            response_seconds,
            damping_ratio,
            position_epsilon,
            velocity_epsilon,
        })
    }

    pub fn response_seconds(self) -> f64 {
        self.response_seconds
    }

    pub fn damping_ratio(self) -> f64 {
        self.damping_ratio
    }

    pub fn position_epsilon(self) -> f64 {
        self.position_epsilon
    }

    pub fn velocity_epsilon(self) -> f64 {
        self.velocity_epsilon
    }

    /// Returns the mass-1 stiffness from the configured response.
    pub fn stiffness(self) -> f64 {
        (TAU / self.response_seconds).powi(2)
    }

    /// Returns the mass-1 damping coefficient from the configured response.
    pub fn damping_coefficient(self) -> f64 {
        4.0 * PI * self.damping_ratio / self.response_seconds
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringState {
    pub position: f64,
    pub velocity: f64,
    pub target: f64,
    pub is_settled: bool,
}

/// A monotonic clock in seconds from any chosen origin.
pub trait Clock {
    fn now_seconds(&self) -> f64;
}

/// A deterministic clock for tests and offline frame evaluation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ManualClock {
    now_seconds: f64,
}

impl ManualClock {
    pub fn at(now_seconds: f64) -> Result<Self, MotionError> {
        validate_time(now_seconds)?;
        Ok(Self { now_seconds })
    }

    pub fn set(&mut self, now_seconds: f64) -> Result<(), MotionError> {
        validate_time(now_seconds)?;
        self.now_seconds = now_seconds;
        Ok(())
    }

    pub fn advance_by(&mut self, seconds: f64) -> Result<(), MotionError> {
        if !seconds.is_finite() {
            return Err(MotionError::NonFinite("seconds"));
        }
        if seconds < 0.0 {
            return Err(MotionError::MustBeNonNegative("seconds"));
        }
        self.set(self.now_seconds + seconds)
    }
}

impl Clock for ManualClock {
    fn now_seconds(&self) -> f64 {
        self.now_seconds
    }
}

/// One-dimensional analytic damped spring, advanced only when its clock is sampled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    config: SpringConfig,
    position: f64,
    velocity: f64,
    target: f64,
    last_time: f64,
    settled: bool,
}

impl Spring {
    pub fn new<C: Clock>(
        config: SpringConfig,
        position: f64,
        target: f64,
        clock: &C,
    ) -> Result<Self, MotionError> {
        Self::with_velocity(config, position, 0.0, target, clock)
    }

    pub fn with_velocity<C: Clock>(
        config: SpringConfig,
        position: f64,
        velocity: f64,
        target: f64,
        clock: &C,
    ) -> Result<Self, MotionError> {
        validate_finite("position", position)?;
        validate_finite("velocity", velocity)?;
        validate_finite("target", target)?;
        let last_time = clock.now_seconds();
        validate_time(last_time)?;
        let settled =
            position == target && velocity.abs() <= config.velocity_epsilon;
        Ok(Self {
            config,
            position,
            velocity,
            target,
            last_time,
            settled,
        })
    }

    /// Advances to the injected clock's current time and returns the motion state.
    pub fn tick<C: Clock>(&mut self, clock: &C) -> Result<SpringState, MotionError> {
        self.advance_to(clock.now_seconds())?;
        Ok(self.state())
    }

    /// Changes the target after advancing, preserving the current position and velocity.
    pub fn retarget<C: Clock>(
        &mut self,
        target: f64,
        clock: &C,
    ) -> Result<SpringState, MotionError> {
        validate_finite("target", target)?;
        self.advance_to(clock.now_seconds())?;
        self.target = target;
        self.settled = self.position == target
            && self.velocity.abs() <= self.config.velocity_epsilon;
        Ok(self.state())
    }

    pub fn state(self) -> SpringState {
        SpringState {
            position: self.position,
            velocity: self.velocity,
            target: self.target,
            is_settled: self.settled,
        }
    }

    pub fn needs_frame(self) -> bool {
        !self.settled
    }

    fn advance_to(&mut self, now: f64) -> Result<(), MotionError> {
        validate_time(now)?;
        if now < self.last_time {
            return Err(MotionError::ClockMovedBackwards);
        }
        let elapsed = now - self.last_time;
        self.last_time = now;
        if self.settled || elapsed == 0.0 {
            return Ok(());
        }

        let displacement = self.position - self.target;
        let (displacement, velocity) =
            solve(self.config, displacement, self.velocity, elapsed);
        self.position = self.target + displacement;
        self.velocity = velocity;
        if displacement.abs() <= self.config.position_epsilon
            && velocity.abs() <= self.config.velocity_epsilon
        {
            self.position = self.target;
            self.velocity = 0.0;
            self.settled = true;
        }
        Ok(())
    }
}

fn solve(
    config: SpringConfig,
    displacement: f64,
    velocity: f64,
    elapsed: f64,
) -> (f64, f64) {
    let response = config.response_seconds;
    let damping = config.damping_ratio;
    let omega = TAU / response;

    if (damping - 1.0).abs() <= 1e-6 {
        let coefficient = velocity + omega * displacement;
        let decay = (-omega * elapsed).exp();
        let position = decay * (displacement + coefficient * elapsed);
        let velocity =
            decay * (coefficient - omega * (displacement + coefficient * elapsed));
        return (position, velocity);
    }

    if damping < 1.0 {
        let damped_omega = omega * (1.0 - damping * damping).sqrt();
        let sine_coefficient =
            (velocity + damping * omega * displacement) / damped_omega;
        let angle = damped_omega * elapsed;
        let cosine = angle.cos();
        let sine = angle.sin();
        let envelope = (-damping * omega * elapsed).exp();
        let wave = displacement * cosine + sine_coefficient * sine;
        let position = envelope * wave;
        let velocity = envelope
            * (-damping * omega * wave - displacement * damped_omega * sine
                + sine_coefficient * damped_omega * cosine);
        return (position, velocity);
    }

    let root = (damping * damping - 1.0).sqrt();
    let first_root = -omega * (damping - root);
    let second_root = -omega * (damping + root);
    let first_coefficient =
        (velocity - second_root * displacement) / (first_root - second_root);
    let second_coefficient =
        (first_root * displacement - velocity) / (first_root - second_root);
    let first = first_coefficient * (first_root * elapsed).exp();
    let second = second_coefficient * (second_root * elapsed).exp();
    (first + second, first_root * first + second_root * second)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionToken {
    Micro,
    Standard,
    Emphasized,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionPhase {
    Enter,
    Exit,
}

const EXIT_PHASE_SCALE: f64 = 0.7;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SystemMotionPreference {
    Reduce,
    NoPreference,
    #[default]
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MotionSettings {
    pub system_preference: SystemMotionPreference,
    pub app_reduce_motion: bool,
}

impl MotionSettings {
    pub fn reduce_motion(self) -> bool {
        self.system_preference == SystemMotionPreference::Reduce
            || self.app_reduce_motion
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MotionProfile {
    Spring(SpringConfig),
    /// Reduced motion is a short opacity/color dissolve; it contains no spatial motion.
    ReducedFade {
        duration_seconds: f64,
    },
}

impl MotionToken {
    pub fn profile(self, settings: MotionSettings) -> MotionProfile {
        self.profile_for(MotionPhase::Enter, settings)
    }

    pub fn profile_for(
        self,
        phase: MotionPhase,
        settings: MotionSettings,
    ) -> MotionProfile {
        let phase_scale = match phase {
            MotionPhase::Enter => 1.0,
            MotionPhase::Exit => EXIT_PHASE_SCALE,
        };

        if settings.reduce_motion() {
            return MotionProfile::ReducedFade {
                duration_seconds: 0.1 * phase_scale,
            };
        }

        let (response_seconds, damping_ratio) = match self {
            Self::Micro => (0.14, 1.0),
            Self::Standard => (0.28, 1.0),
            Self::Emphasized => (0.36, 0.9),
        };
        MotionProfile::Spring(SpringConfig {
            response_seconds: response_seconds * phase_scale,
            damping_ratio,
            position_epsilon: 0.001,
            velocity_epsilon: 0.01,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MotionError {
    NonFinite(&'static str),
    MustBePositive(&'static str),
    MustBeNonNegative(&'static str),
    ClockMovedBackwards,
}

impl fmt::Display for MotionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFinite(name) => write!(formatter, "{name} must be finite"),
            Self::MustBePositive(name) => {
                write!(formatter, "{name} must be greater than zero")
            }
            Self::MustBeNonNegative(name) => {
                write!(formatter, "{name} must not be negative")
            }
            Self::ClockMovedBackwards => {
                formatter.write_str("motion clock moved backwards")
            }
        }
    }
}

impl Error for MotionError {}

fn validate_finite(name: &'static str, value: f64) -> Result<(), MotionError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(MotionError::NonFinite(name))
    }
}

fn validate_time(time: f64) -> Result<(), MotionError> {
    validate_finite("time", time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(response: f64, damping: f64) -> SpringConfig {
        SpringConfig::new(response, damping, 0.0001, 0.001).unwrap()
    }

    #[test]
    fn spring_coefficients_match_documented_apple_vector() {
        let config = config(0.5, 0.7);
        assert!((config.stiffness() - 157.9).abs() < 0.1);
        assert!((config.damping_coefficient() - 17.6).abs() < 0.1);
    }

    #[test]
    fn critically_damped_spring_does_not_overshoot() {
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(config(0.4, 1.0), 0.0, 1.0, &clock).unwrap();
        let mut previous = 0.0;
        for _ in 0..300 {
            tick_after(&mut spring, &mut clock, 0.01);
            let position = spring.state().position;
            assert!(position >= previous - 1e-12);
            assert!(position <= 1.0 + 1e-12);
            previous = position;
        }
    }

    #[test]
    fn underdamped_peak_matches_the_expected_overshoot() {
        let damping = 0.3;
        let config = config(0.5, damping);
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(config, 0.0, 1.0, &clock).unwrap();
        let omega = TAU / config.response_seconds();
        let peak_time = PI / (omega * (1.0 - damping * damping).sqrt());
        clock.set(peak_time).unwrap();
        let peak = spring.tick(&clock).unwrap().position;
        let expected_overshoot =
            (-damping * PI / (1.0 - damping * damping).sqrt()).exp();
        assert!((peak - (1.0 + expected_overshoot)).abs() < 1e-10);
    }

    #[test]
    fn overdamped_spring_converges_without_overshooting() {
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(config(0.4, 1.5), 0.0, 1.0, &clock).unwrap();
        let mut previous = 0.0;
        for _ in 0..1_000 {
            tick_after(&mut spring, &mut clock, 0.01);
            let position = spring.state().position;
            assert!(position >= previous - 1e-12);
            assert!(position <= 1.0 + 1e-12);
            previous = position;
        }
        assert!(spring.state().is_settled);
    }

    #[test]
    fn retargeting_preserves_position_and_velocity() {
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(config(0.3, 0.8), 0.0, 10.0, &clock).unwrap();
        clock.set(0.17).unwrap();
        let before = spring.tick(&clock).unwrap();
        let after = spring.retarget(-5.0, &clock).unwrap();
        assert_eq!(after.position, before.position);
        assert_eq!(after.velocity, before.velocity);
        assert_eq!(after.target, -5.0);

        clock.advance_by(0.000_001).unwrap();
        let next = spring.tick(&clock).unwrap();
        assert!(
            (next.position - before.position - before.velocity * 0.000_001).abs()
                < 1e-6
        );
    }

    #[test]
    fn spring_settles_and_stops_requesting_frames() {
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(config(0.3, 1.0), 0.0, 1.0, &clock).unwrap();
        for _ in 0..1_000 {
            tick_after(&mut spring, &mut clock, 0.01);
            if !spring.needs_frame() {
                break;
            }
        }
        let settled = spring.state();
        assert!(settled.is_settled);
        assert!(!spring.needs_frame());
        assert_eq!(settled.position, settled.target);
        assert_eq!(settled.velocity, 0.0);

        clock.advance_by(1.0).unwrap();
        assert_eq!(spring.tick(&clock).unwrap(), settled);
    }

    #[test]
    fn reduced_motion_profiles_use_a_fade_instead_of_a_spring() {
        for token in [
            MotionToken::Micro,
            MotionToken::Standard,
            MotionToken::Emphasized,
        ] {
            assert!(matches!(
                token.profile(MotionSettings {
                    system_preference: SystemMotionPreference::Reduce,
                    app_reduce_motion: false,
                }),
                MotionProfile::ReducedFade { .. }
            ));
            for system_preference in [
                SystemMotionPreference::NoPreference,
                SystemMotionPreference::Unavailable,
            ] {
                assert!(matches!(
                    token.profile(MotionSettings {
                        system_preference,
                        app_reduce_motion: false,
                    }),
                    MotionProfile::Spring(_)
                ));
                assert!(matches!(
                    token.profile(MotionSettings {
                        system_preference,
                        app_reduce_motion: true,
                    }),
                    MotionProfile::ReducedFade { .. }
                ));
            }
            assert!(matches!(
                token.profile(MotionSettings {
                    system_preference: SystemMotionPreference::Reduce,
                    app_reduce_motion: true,
                }),
                MotionProfile::ReducedFade { .. }
            ));
            assert_eq!(
                MotionSettings::default().system_preference,
                SystemMotionPreference::Unavailable
            );
        }
    }

    #[test]
    fn entry_token_profiles_keep_their_documented_values() {
        let settings = MotionSettings::default();
        for (token, response_seconds, damping_ratio) in [
            (MotionToken::Micro, 0.14, 1.0),
            (MotionToken::Standard, 0.28, 1.0),
            (MotionToken::Emphasized, 0.36, 0.9),
        ] {
            let MotionProfile::Spring(profile) = token.profile(settings) else {
                panic!("normal motion should use a spring");
            };

            assert_eq!(profile.response_seconds(), response_seconds);
            assert_eq!(profile.damping_ratio(), damping_ratio);
        }
    }

    #[test]
    fn emphasized_token_has_only_a_tiny_analytic_overshoot() {
        let MotionProfile::Spring(profile) =
            MotionToken::Emphasized.profile(MotionSettings::default())
        else {
            panic!("normal motion should use a spring");
        };
        let damping = profile.damping_ratio();
        let omega = TAU / profile.response_seconds();
        let peak_time = PI / (omega * (1.0 - damping * damping).sqrt());
        let expected_overshoot =
            (-damping * PI / (1.0 - damping * damping).sqrt()).exp();
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(profile, 0.0, 1.0, &clock).unwrap();

        clock.set(peak_time).unwrap();
        let peak = spring.tick(&clock).unwrap().position;
        let overshoot = peak - 1.0;

        assert!(overshoot > 0.0);
        assert!(overshoot < 0.002);
        assert!((overshoot - expected_overshoot).abs() < 1e-10);
    }

    #[test]
    fn exit_profiles_are_faster_than_enter_profiles() {
        let settings = MotionSettings::default();
        for token in [
            MotionToken::Micro,
            MotionToken::Standard,
            MotionToken::Emphasized,
        ] {
            let MotionProfile::Spring(enter) =
                token.profile_for(MotionPhase::Enter, settings)
            else {
                panic!("normal motion should use a spring");
            };
            let MotionProfile::Spring(exit) =
                token.profile_for(MotionPhase::Exit, settings)
            else {
                panic!("normal motion should use a spring");
            };

            assert!(exit.response_seconds() < enter.response_seconds());
            assert_eq!(exit.damping_ratio(), enter.damping_ratio());
            assert_eq!(token.profile(settings), MotionProfile::Spring(enter));
        }
    }

    #[test]
    fn reduced_motion_exit_fade_is_faster_than_enter_fade() {
        let settings = MotionSettings {
            system_preference: SystemMotionPreference::Reduce,
            app_reduce_motion: false,
        };
        let MotionProfile::ReducedFade {
            duration_seconds: enter,
        } = MotionToken::Standard.profile_for(MotionPhase::Enter, settings)
        else {
            panic!("reduced motion should use a fade");
        };
        let MotionProfile::ReducedFade {
            duration_seconds: exit,
        } = MotionToken::Standard.profile_for(MotionPhase::Exit, settings)
        else {
            panic!("reduced motion should use a fade");
        };

        assert!(exit < enter);
        assert!((enter - 0.1).abs() < f64::EPSILON);
        assert!((exit - 0.07).abs() < f64::EPSILON);
    }

    #[test]
    fn clock_reversal_and_invalid_config_are_rejected() {
        let mut clock = ManualClock::default();
        let mut spring = Spring::new(config(0.3, 1.0), 0.0, 1.0, &clock).unwrap();
        clock.set(0.1).unwrap();
        spring.tick(&clock).unwrap();
        clock.set(0.05).unwrap();
        assert_eq!(spring.tick(&clock), Err(MotionError::ClockMovedBackwards));
        assert!(matches!(
            SpringConfig::new(0.0, 1.0, 0.001, 0.001),
            Err(MotionError::MustBePositive("response_seconds"))
        ));
    }

    fn tick_after(spring: &mut Spring, clock: &mut ManualClock, seconds: f64) {
        clock.advance_by(seconds).unwrap();
        spring.tick(clock).unwrap();
    }
}
