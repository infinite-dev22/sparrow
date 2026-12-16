use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use floem::{
    IntoView, View, ViewId,
    action::{TimerToken, exec_after},
    kurbo::{Point, Rect},
    peniko::{Brush, Color},
    reactive::SignalGet,
    style::{Background, CursorStyle, Style, StyleClass, Transition},
    style_class,
    views::{
        Decorators, Scroll, scroll,
        scroll::{Handle, Track},
    },
};

use super::motion::PopupAppearance;

const LINGER: Duration = Duration::from_millis(750);
const FADE: Duration = Duration::from_millis(170);
const IDLE_ALPHA: f32 = 0.35;

style_class!(IdleScrollbar);
style_class!(ActiveScrollbar);

/// Set the thumb palette on a window root so its scroll views can inherit it.
pub(crate) fn scrollbar_theme(style: Style, color: Color) -> Style {
    let reduce_motion = crate::system_motion::workbench_reduces_motion();
    style
        .class(Handle, |s| s.background(color))
        .class(ActiveScrollbar, |s| {
            s.class(Handle, |s| s.background(color))
        })
        .class(IdleScrollbar, |s| {
            s.class(Handle, |s| {
                if reduce_motion {
                    return s.background(color);
                }

                // Floem paints these selectors using its own thumb hover and
                // capture state. The idle color never changes the hit area.
                s.background(color.multiply_alpha(IDLE_ALPHA))
                    .hover(|s| s.background(color))
                    .active(|s| s.background(color))
                    .transition(Background, Transition::ease_in_out(FADE))
            })
        })
}

/// Let the popup drive the handle and track opacity while its input is disabled.
pub(crate) fn popup_scrollbar_style(
    style: Style,
    appearance: PopupAppearance,
) -> Style {
    let color = match style.clone().apply_class(Handle).get(Background) {
        Some(Brush::Solid(color)) => color,
        _ if appearance.open.get() => return style,
        _ => Color::from_rgba8(166, 166, 166, 140),
    };
    let track = Color::from_rgba8(166, 166, 166, 30);
    let (color, track) = if appearance.open.get() {
        (color, track)
    } else {
        (appearance.color(color), appearance.color(track))
    };
    style
        .class(Handle, |s| {
            s.background(color)
                .hover(|s| s.background(color))
                .active(|s| s.background(color))
        })
        .class(Track, |s| s.hover(|s| s.background(track)))
}

struct ScrollActivity {
    id: ViewId,
    origin: Cell<Point>,
    last_scroll: Cell<Option<Instant>>,
    timer: Cell<Option<TimerToken>>,
}

impl ScrollActivity {
    fn scrolled(self: &Rc<Self>, viewport: Rect) {
        let origin = viewport.origin();
        if self.origin.replace(origin) == origin
            || crate::system_motion::workbench_reduces_motion()
        {
            return;
        }

        if self.last_scroll.replace(Some(Instant::now())).is_none() {
            self.id.remove_class(IdleScrollbar::class_ref());
            self.id.add_class(ActiveScrollbar::class_ref());
            self.id.request_paint();
            self.schedule_fade(LINGER);
        }
    }

    fn schedule_fade(self: &Rc<Self>, wait: Duration) {
        let activity = Rc::downgrade(self);
        self.timer.set(Some(exec_after(wait, move |_| {
            let Some(activity) = activity.upgrade() else {
                return;
            };
            activity.timer.take();
            let wait = LINGER.saturating_sub(
                activity
                    .last_scroll
                    .get()
                    .map_or(LINGER, |last| last.elapsed()),
            );
            if !wait.is_zero() {
                activity.schedule_fade(wait);
                return;
            }
            activity.last_scroll.take();
            activity.id.remove_class(ActiveScrollbar::class_ref());
            activity.id.add_class(IdleScrollbar::class_ref());
            activity.id.request_paint();
        })));
    }
}

impl Drop for ScrollActivity {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.cancel();
        }
    }
}

/// A Floem scroll view with Sparrow's scrollbar defaults.
pub fn sparrow_scroll(child: impl IntoView + 'static) -> Scroll {
    sparrow_scroll_with_callback(child, |_| {})
}

/// Use a viewport callback without replacing scrollbar activity tracking.
pub(crate) fn sparrow_scroll_with_callback(
    child: impl IntoView + 'static,
    on_scroll: impl Fn(Rect) + 'static,
) -> Scroll {
    let scroll = scroll(child)
        .class(IdleScrollbar)
        .scroll_style(|s| {
            s.handle_thickness(8)
                .handle_rounded(true)
                .track_thickness(8)
                .track_rounded(true)
        })
        .style(|s| s.cursor(CursorStyle::Pointer));
    let activity = Rc::new(ScrollActivity {
        id: scroll.id(),
        origin: Cell::new(Point::ZERO),
        last_scroll: Cell::new(None),
        timer: Cell::new(None),
    });
    scroll.on_scroll(move |viewport| {
        activity.scrolled(viewport);
        on_scroll(viewport);
    })
}

/// Scroll an intrinsic-width row with horizontal gestures or a vertical wheel.
pub fn horizontal_scroll(child: impl IntoView + 'static) -> Scroll {
    horizontal_scroll_with_callback(child, |_| {})
}

pub(crate) fn horizontal_scroll_with_callback(
    child: impl IntoView + 'static,
    on_scroll: impl Fn(Rect) + 'static,
) -> Scroll {
    sparrow_scroll_with_callback(
        child.into_view().style(|s| s.flex_shrink(0.0_f32)),
        on_scroll,
    )
    .scroll_style(|s| s.vertical_scroll_as_horizontal(true))
    .style(|s| s.min_width(0.0))
}
