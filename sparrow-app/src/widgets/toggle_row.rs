use std::{cell::Cell, rc::Rc, sync::Arc};

use floem::{
    Renderer, View, ViewId,
    context::PaintCx,
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
    kurbo::{Circle, Point},
    reactive::{
        Memo, ReadSignal, RwSignal, SignalGet, SignalUpdate, create_effect,
        create_memo,
    },
    style::{CursorStyle, Foreground},
    views::{Decorators, label, stack, toggle_button},
};

use super::motion::{MotionToken, motion_progress_while};
use crate::config::{SparrowConfig, color::SparrowColor};

const SWITCH_WIDTH: f64 = 32.0;
const SWITCH_HEIGHT: f64 = 16.0;
const THUMB_RADIUS: f64 = 5.0;
const THUMB_INSET: f64 = 2.0;

fn thumb_x(width: f64, progress: f64) -> f64 {
    let inset = THUMB_RADIUS + THUMB_INSET;
    inset + progress * (width - 2.0 * inset)
}

struct ToggleThumb {
    id: ViewId,
    paint_native: Memo<bool>,
    progress: ReadSignal<f64>,
    config: ReadSignal<Arc<SparrowConfig>>,
}

impl View for ToggleThumb {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        if self.paint_native.get_untracked() {
            return;
        }
        let Some(size) = self.id.get_size() else {
            return;
        };
        let center = Point::new(
            thumb_x(size.width, self.progress.get_untracked()),
            size.height / 2.0,
        );
        let color = self
            .config
            .get_untracked()
            .color(SparrowColor::PANEL_FOREGROUND);
        cx.fill(&Circle::new(center, THUMB_RADIUS), color, 0.0);
    }
}

/// A labeled Floem switch with an optional description.
pub fn toggle_row(
    title: &'static str,
    description: Option<&'static str>,
    checked: RwSignal<bool>,
    on_change: impl Fn(bool) + Clone + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let change = move |value| {
        checked.set(value);
        on_change(value);
    };
    let change_from_label = change.clone();
    let change_from_keyboard = change.clone();
    let held = Rc::new(Cell::new(false));
    let dragging = RwSignal::new(false);
    let paint_native = create_memo(move |_| {
        dragging.get() || crate::system_motion::workbench_reduces_motion()
    });
    let progress = motion_progress_while(
        MotionToken::Micro,
        move || checked.get(),
        checked.get_untracked(),
        move || !dragging.get(),
    );
    let thumb_id = ViewId::new();
    create_effect(move |_| {
        paint_native.get();
        progress.get();
        config.get();
        thumb_id.request_paint();
    });

    let switch = toggle_button(move || checked.get())
        .on_toggle(change)
        .toggle_style(|s| s.handle_inset(THUMB_INSET).circle_rad(THUMB_RADIUS))
        .on_event_cont(EventListener::PointerDown, {
            let held = held.clone();
            move |_| held.set(true)
        })
        .on_event_cont(EventListener::PointerMove, {
            let held = held.clone();
            move |_| {
                if held.get() && !dragging.get_untracked() {
                    dragging.set(true);
                }
            }
        })
        .on_event_cont(EventListener::PointerUp, {
            let held = held.clone();
            move |_| {
                held.set(false);
                dragging.set(false);
            }
        })
        .on_event_cont(EventListener::FocusLost, move |_| {
            held.set(false);
            dragging.set(false);
        })
        .on_event(EventListener::KeyDown, move |event| {
            if let Event::KeyDown(key) = event {
                if key.key.physical_key == PhysicalKey::Code(KeyCode::Space)
                    && key.modifiers.is_empty()
                {
                    if !key.key.repeat {
                        change_from_keyboard(!checked.get_untracked());
                    }
                    return EventPropagation::Stop;
                }
                // Floem handles Enter before invoking this listener.
                if key.key.logical_key == Key::Named(NamedKey::Enter) {
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        })
        .style(move |s| {
            let config = config.get();
            let track = config
                .color(SparrowColor::PANEL_HOVERED_ACTIVE_BACKGROUND)
                .lerp_rect(
                    config.color(SparrowColor::SPARROW_BUTTON_PRIMARY_BACKGROUND),
                    progress.get() as f32,
                );
            let foreground = paint_native
                .get()
                .then(|| config.color(SparrowColor::PANEL_FOREGROUND).into());
            s.size(SWITCH_WIDTH, SWITCH_HEIGHT)
                .padding(0.0)
                .flex_shrink(0.0_f32)
                .border_radius(8.0)
                .border(1.0)
                .border_color(config.color(SparrowColor::SPARROW_BORDER))
                .background(track)
                .set(Foreground, foreground)
                .focus_visible(|s| {
                    s.outline(1.0)
                        .outline_color(config.color(SparrowColor::EDITOR_CARET))
                })
        });
    let switch_id = switch.id();
    let thumb = ToggleThumb {
        id: thumb_id,
        paint_native,
        progress,
        config,
    }
    .style(|s| s.absolute().inset(0.0).size_full().pointer_events_none());
    let switch = stack((switch, thumb))
        .style(|s| s.size(SWITCH_WIDTH, SWITCH_HEIGHT).flex_shrink(0.0_f32));
    let labels = stack((
        label(move || title).style(|s| s.font_size(12.0).selectable(false)),
        label(move || description.unwrap_or_default()).style(move |s| {
            s.font_size(10.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
                .selectable(false)
                .apply_if(description.is_none(), |s| s.hide())
        }),
    ))
    .style(|s| s.flex_col().flex_grow(1.0_f32).min_width(0.0))
    .on_click_stop(move |_| {
        change_from_label(!checked.get_untracked());
        switch_id.request_focus();
    });

    stack((labels, switch)).style(move |s| {
        s.items_center()
            .gap(8.0)
            .padding_horiz(12.0)
            .padding_vert(8.0)
            .cursor(CursorStyle::Pointer)
            .hover(|s| {
                s.background(
                    config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                )
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_settles_at_floems_native_track_endpoints() {
        assert_eq!(thumb_x(SWITCH_WIDTH, 0.0), 7.0);
        assert_eq!(thumb_x(SWITCH_WIDTH, 0.5), 16.0);
        assert_eq!(thumb_x(SWITCH_WIDTH, 1.0), 25.0);
    }
}
