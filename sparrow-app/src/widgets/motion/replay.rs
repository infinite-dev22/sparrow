use std::{cell::Cell, rc::Rc, time::Instant};

use floem::{
    IntoView, Renderer, View, ViewId,
    context::PaintCx,
    peniko::Color,
    reactive::{ReadSignal, Scope, SignalGet},
};

use super::{MotionToken, Playback, Transition, UiClock};

/// Fade a live view through its background when its content identity changes.
pub(crate) fn reveal_on_change<K: PartialEq + 'static>(
    content: impl IntoView + 'static,
    identity: impl Fn() -> Option<K> + 'static,
    background: impl Fn() -> Color + 'static,
) -> impl View {
    let id = ViewId::new();
    id.set_children([content]);
    let scope = Scope::current();
    let progress = scope.create_rw_signal(1.0);
    let playback = Rc::new(Playback {
        clock: UiClock(Instant::now()),
        state: Cell::new(Transition::Still(1.0)),
        timer: Cell::new(None),
        output: progress,
    });
    scope.create_effect(move |previous: Option<(Option<K>, bool)>| {
        let key = identity();
        let reduced = crate::system_motion::workbench_reduces_motion();
        if let Some((previous, previous_reduced)) = previous {
            if key.is_none() {
                playback.state.set(Transition::Still(1.0));
                playback.tick();
            } else if key != previous || reduced != previous_reduced {
                // Rapid navigation replaces the latest reveal instead of queuing stale pages.
                let mut transition = if key != previous {
                    let current = progress.get_untracked();
                    Transition::Still(if current == 1.0 {
                        0.0
                    } else {
                        current.min(0.5)
                    })
                } else {
                    playback.state.get()
                };
                transition.reorient(
                    MotionToken::Standard,
                    true,
                    reduced,
                    &playback.clock,
                );
                playback.state.set(transition);
                playback.tick();
            }
        }
        (key, reduced)
    });
    scope.create_effect(move |_| {
        progress.get();
        id.request_paint();
    });
    PageReveal {
        id,
        progress: progress.read_only(),
        background,
    }
}

struct PageReveal<F> {
    id: ViewId,
    progress: ReadSignal<f64>,
    background: F,
}

impl<F: Fn() -> Color> View for PageReveal<F> {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        cx.paint_children(self.id);
        let opacity = (1.0 - self.progress.get_untracked()) as f32;
        if opacity > 0.0
            && let Some(size) = self.id.get_size()
        {
            // Brush alpha works on Vger, whose layer opacity is a no-op.
            cx.fill(
                &size.to_rect(),
                (self.background)().multiply_alpha(opacity * 0.75),
                0.0,
            );
        }
    }
}
