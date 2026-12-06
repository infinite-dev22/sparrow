//! Status bar summary and animation clock for active tasks.

use crate::window_tab::WindowTabData;
use floem::{
    View,
    reactive::{
        Memo, RwSignal, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_memo,
    },
    views::{Decorators, label, stack},
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use super::activity::activities;
use crate::widgets::progress_bar;

pub fn status(window: Rc<WindowTabData>) -> impl View {
    let config = window.common.config;
    let tasks = window.common.background_tasks.clone();
    let open = tasks.open;
    let items = activities(window);
    let phase = tasks.phase;
    let sweeping = create_memo(move |_| {
        let reduced = crate::system_motion::workbench_reduces_motion();
        items.with(|items| {
            needs_sweep(
                items.iter().map(|item| item.percentage),
                open.get(),
                reduced,
            )
        })
    });
    let generation = Rc::new(Cell::new(0));
    create_effect(move |previous| {
        let should_sweep = sweeping.get();
        if previous != Some(should_sweep) {
            generation.set(generation.get() + 1);
            if should_sweep {
                phase.set(0.0);
                animate(
                    phase,
                    sweeping,
                    generation.clone(),
                    generation.get(),
                    Instant::now(),
                );
            }
        }
        should_sweep
    });
    create_effect(move |_| {
        if items.with(Vec::is_empty) {
            open.set(false);
        }
    });
    stack((
        label(move || {
            items.with(|items| {
                items
                    .first()
                    .map(|item| {
                        let title = if item.message.is_empty() {
                            item.title.clone()
                        } else {
                            format!("{}: {}", item.title, item.message)
                        };
                        if items.len() > 1 {
                            format!("{title} (+{})", items.len() - 1)
                        } else {
                            title
                        }
                    })
                    .unwrap_or_default()
            })
        })
        .style(|s| s.min_width(0.0).max_width(260.0).text_ellipsis()),
        progress_bar(
            move || {
                items.with(|items| items.first().and_then(|item| item.percentage))
            },
            phase,
            config,
        )
        .style(|s| s.width(100.0).height(4.0).flex_shrink(0.0_f32)),
        label(move || {
            items.with(|items| {
                items
                    .first()
                    .and_then(|item| item.percentage)
                    .map(|percent| format!("{percent}%"))
                    .unwrap_or_default()
            })
        })
        .style(move |s| {
            s.min_width(30.0).flex_shrink(0.0_f32).apply_if(
                items.with(|items| {
                    items.first().and_then(|item| item.percentage).is_none()
                }),
                |s| s.hide(),
            )
        }),
        label(|| "⌃"),
    ))
    .on_click_stop(move |_| open.update(|value| *value = !*value))
    .style(move |s| {
        s.height_full()
            .min_width(0.0)
            .max_width(390.0)
            .items_center()
            .gap(8.0)
            .padding_horiz(10.0)
            .cursor(floem::style::CursorStyle::Pointer)
            .apply_if(items.with(|items| items.is_empty()), |s| s.hide())
    })
}

fn needs_sweep(
    percentages: impl Iterator<Item = Option<u32>>,
    details_open: bool,
    reduced: bool,
) -> bool {
    !reduced
        && percentages
            .take(if details_open { usize::MAX } else { 1 })
            .any(|value| value.is_none())
}

fn animate(
    phase: RwSignal<f64>,
    sweeping: Memo<bool>,
    generation: Rc<Cell<u64>>,
    ticket: u64,
    started: Instant,
) {
    floem::action::exec_after(Duration::from_millis(16), move |_| {
        if generation.get() == ticket && sweeping.try_get_untracked() == Some(true) {
            phase.set(started.elapsed().as_secs_f64());
            animate(phase, sweeping, generation, ticket, started);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_runs_only_for_visible_indeterminate_tasks_with_motion_enabled() {
        let tasks = [Some(50), None];
        assert!(!needs_sweep(tasks.into_iter(), false, false));
        assert!(needs_sweep(tasks.into_iter(), true, false));
        assert!(!needs_sweep(tasks.into_iter(), true, true));
        assert!(needs_sweep([None].into_iter(), false, false));
        assert!(!needs_sweep([Some(100)].into_iter(), true, false));
        assert!(!needs_sweep([].into_iter(), true, false));
    }
}
