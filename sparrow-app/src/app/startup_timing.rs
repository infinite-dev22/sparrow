//! Opt-in timestamps for measuring startup without capturing window contents.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
    time::Instant,
};

#[derive(Clone, Copy)]
pub(super) enum Stage {
    ConfigLoaded,
    SplashLayout,
    LogoAnimated,
    HandoffRequested,
    WorkbenchPainted,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::ConfigLoaded => "config_loaded",
            Self::SplashLayout => "splash_layout",
            Self::LogoAnimated => "logo_animated",
            Self::HandoffRequested => "handoff_requested",
            Self::WorkbenchPainted => "workbench_painted",
        }
    }
}

struct Timing {
    start: Instant,
    seen: AtomicU8,
}

static TIMING: OnceLock<Timing> = OnceLock::new();

pub(super) fn enable(start: Instant) {
    if std::env::var_os("SPARROW_STARTUP_TIMING").is_some_and(|value| value == "1") {
        let _ = TIMING.set(Timing {
            start,
            seen: AtomicU8::new(0),
        });
    }
}

pub(super) fn mark(stage: Stage) {
    if let Some(timing) = TIMING.get()
        && let Some(ms) = timing.record(stage, Instant::now())
    {
        eprintln!("SPARROW_STARTUP_TIMING {} {ms:.3}ms", stage.name());
    }
}

pub(super) fn workbench_surface(scale: f64, width: u32, height: u32) {
    if TIMING.get().is_some() {
        eprintln!("SPARROW_STARTUP_SURFACE {scale:.2} {width}x{height}");
    }
}

impl Timing {
    fn record(&self, stage: Stage, now: Instant) -> Option<f64> {
        let bit = 1 << stage as u8;
        if self.seen.fetch_or(bit, Ordering::Relaxed) & bit != 0 {
            return None;
        }
        Some(now.saturating_duration_since(self.start).as_secs_f64() * 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn startup_timing_records_observed_stages_once_without_inventing_missing_milestones()
     {
        let start = Instant::now();
        let recorder = Timing {
            start,
            seen: AtomicU8::new(0),
        };
        assert_eq!(
            recorder.record(Stage::ConfigLoaded, start + Duration::from_millis(4)),
            Some(4.0)
        );
        assert_eq!(
            recorder.record(Stage::SplashLayout, start + Duration::from_millis(8)),
            Some(8.0)
        );
        assert_eq!(
            recorder.record(Stage::SplashLayout, start + Duration::from_millis(9)),
            None
        );
        assert_eq!(
            recorder
                .record(Stage::WorkbenchPainted, start + Duration::from_millis(40)),
            Some(40.0)
        );
        assert_eq!(
            recorder.seen.load(Ordering::Relaxed)
                & (1 << Stage::HandoffRequested as u8),
            0
        );
    }
}
