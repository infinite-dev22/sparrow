//! Connect the shared motion engine to a reactive view without animating layout.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use floem::{
    IntoView, View, ViewId,
    action::{TimerToken, exec_after},
    context::PaintCx,
    peniko::Color,
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate},
};
use sparrow_motion::{Clock, MotionPhase, MotionProfile, MotionSettings, Spring};

pub(crate) use sparrow_motion::MotionToken;

const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy)]
enum Transition {
    Still(f64),
    Spring(Spring),
    Fade {
        from: f64,
        to: f64,
        start: f64,
        duration: f64,
    },
}

impl Transition {
    fn sample(&mut self, clock: &impl Clock) -> (f64, f64, bool) {
        match *self {
            Self::Still(position) => (position, 0.0, true),
            Self::Spring(ref mut spring) => {
                let state = spring.tick(clock).expect("monotonic UI clock");
                (state.position, state.velocity, state.is_settled)
            }
            Self::Fade {
                from,
                to,
                start,
                duration,
            } => {
                let fraction =
                    ((clock.now_seconds() - start) / duration).clamp(0.0, 1.0);
                if fraction == 1.0 {
                    return (to, 0.0, true);
                }
                (from + (to - from) * fraction, 0.0, false)
            }
        }
    }

    fn reorient(
        &mut self,
        token: MotionToken,
        active: bool,
        reduced: bool,
        clock: &impl Clock,
    ) {
        let (position, velocity, _) = self.sample(clock);
        let phase = if active {
            MotionPhase::Enter
        } else {
            MotionPhase::Exit
        };
        let target = f64::from(active);
        let settings = MotionSettings {
            app_reduce_motion: reduced,
            ..MotionSettings::default()
        };
        *self = match token.profile_for(phase, settings) {
            MotionProfile::Spring(config) => Self::Spring(
                Spring::with_velocity(config, position, velocity, target, clock)
                    .expect("validated UI motion settings"),
            ),
            MotionProfile::ReducedFade { duration_seconds } => {
                let from = position.clamp(0.0, 1.0);
                if from == target {
                    Self::Still(target)
                } else {
                    Self::Fade {
                        from,
                        to: target,
                        start: clock.now_seconds(),
                        duration: duration_seconds,
                    }
                }
            }
        };
    }
}

#[derive(Clone, Copy)]
struct UiClock(Instant);

impl Clock for UiClock {
    fn now_seconds(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

struct Playback {
    clock: UiClock,
    state: Cell<Transition>,
    timer: Cell<Option<TimerToken>>,
    output: RwSignal<f64>,
}

impl Playback {
    fn tick(self: &Rc<Self>) {
        let mut transition = self.state.get();
        let (position, _, settled) = transition.sample(&self.clock);
        self.state.set(transition);
        let position = position.clamp(0.0, 1.0);
        let Some(previous) = self.output.try_get_untracked() else {
            return;
        };
        if position != previous {
            self.output.set(position);
        }
        if !settled && self.timer.get().is_none() {
            let playback = Rc::downgrade(self);
            self.timer.set(Some(exec_after(FRAME, move |_| {
                if let Some(playback) = playback.upgrade() {
                    playback.timer.set(None);
                    playback.tick();
                }
            })));
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.cancel();
        }
    }
}

/// The progress is visual only. Use the active condition for input and focus.
pub(crate) fn motion_progress(
    token: MotionToken,
    active: impl Fn() -> bool + 'static,
    initial: bool,
) -> ReadSignal<f64> {
    motion_progress_while(token, active, initial, || true)
}

/// Snap to the active value during direct manipulation.
pub(crate) fn motion_progress_while(
    token: MotionToken,
    active: impl Fn() -> bool + 'static,
    initial: bool,
    animate: impl Fn() -> bool + 'static,
) -> ReadSignal<f64> {
    let scope = Scope::current();
    let progress = scope.create_rw_signal(f64::from(initial));
    let playback = Rc::new(Playback {
        clock: UiClock(Instant::now()),
        state: Cell::new(Transition::Still(f64::from(initial))),
        timer: Cell::new(None),
        output: progress,
    });
    scope.create_effect(move |previous| {
        let enabled = active();
        let reduced = crate::system_motion::workbench_reduces_motion();
        let animate = animate();
        let condition = (enabled, reduced, animate);
        if previous == Some(condition) {
            return condition;
        }
        let transition = if animate {
            let mut transition = playback.state.get();
            transition.reorient(token, enabled, reduced, &playback.clock);
            transition
        } else {
            if let Some(timer) = playback.timer.take() {
                timer.cancel();
            }
            Transition::Still(f64::from(enabled))
        };
        playback.state.set(transition);
        playback.tick();
        condition
    });
    progress.read_only()
}

struct SurfaceMotion {
    id: ViewId,
    progress: ReadSignal<f64>,
    distance: f64,
    reduce: ReadSignal<bool>,
}

impl View for SurfaceMotion {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let distance = if self.reduce.get_untracked() {
            0.0
        } else {
            self.distance * (1.0 - self.progress.get_untracked())
        };
        if distance == 0.0 {
            cx.paint_children(self.id);
            return;
        }
        cx.save();
        cx.offset((0.0, -distance));
        cx.paint_children(self.id);
        cx.restore();
    }
}

/// Paint the small approach separately from the layout and pointer coordinates.
pub(crate) fn motion_surface(
    view: impl IntoView + 'static,
    progress: ReadSignal<f64>,
    distance: f64,
) -> impl View {
    let scope = Scope::current();
    let reduce = scope.create_rw_signal(false);
    let id = ViewId::new();
    id.set_children([view]);
    scope.create_effect(move |_| {
        reduce.set(crate::system_motion::workbench_reduces_motion());
        progress.get();
        id.request_paint();
    });
    SurfaceMotion {
        id,
        progress,
        distance,
        reduce: reduce.read_only(),
    }
}

/// Dissolve an entry accent into the exact settled border from the theme.
pub(crate) fn surface_border(border: Color, accent: Color, progress: f64) -> Color {
    if progress == 1.0 {
        border
    } else {
        border.lerp_rect(accent, (0.25 * (1.0 - progress)) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_motion::ManualClock;

    #[test]
    fn reversing_uses_the_exit_spring_without_resetting_velocity() {
        let mut clock = ManualClock::default();
        let mut transition = Transition::Still(0.0);
        transition.reorient(MotionToken::Standard, true, false, &clock);
        clock.advance_by(0.05).unwrap();
        let (position, velocity, _) = transition.sample(&clock);
        assert!(position > 0.0 && position < 1.0 && velocity > 0.0);
        transition.reorient(MotionToken::Standard, false, false, &clock);
        assert_eq!(transition.sample(&clock), (position, velocity, false));
        clock.advance_by(1.0).unwrap();
        assert_eq!(transition.sample(&clock), (0.0, 0.0, true));
    }

    #[test]
    fn reduced_fade_retargets_at_the_current_color_and_settles_exactly() {
        let mut clock = ManualClock::default();
        let mut transition = Transition::Still(0.0);
        transition.reorient(MotionToken::Emphasized, true, true, &clock);
        clock.advance_by(0.05).unwrap();
        assert_eq!(transition.sample(&clock), (0.5, 0.0, false));
        transition.reorient(MotionToken::Emphasized, false, true, &clock);
        assert_eq!(transition.sample(&clock), (0.5, 0.0, false));
        clock.advance_by(0.08).unwrap();
        assert_eq!(transition.sample(&clock), (0.0, 0.0, true));
    }
}
