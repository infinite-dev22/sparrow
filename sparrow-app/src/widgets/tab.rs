use std::{cell::RefCell, rc::Rc, sync::Arc};

use floem::{
    IntoView, View, ViewId,
    kurbo::Rect,
    reactive::{
        ReadSignal, RwSignal, SignalGet, SignalTrack, SignalUpdate, create_effect,
        create_rw_signal, untrack,
    },
    views::{Decorators, Scroll},
};

use crate::config::{SparrowConfig, color::SparrowColor};

use super::motion::{MotionToken, motion_progress};

/// A selectable tab label. The caller owns selection and switches the content.
pub fn tab_button(
    content: impl IntoView + 'static,
    selected: impl Fn() -> bool + 'static,
    select: impl FnMut() + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let select = Rc::new(RefCell::new(select));
    let selected = Rc::new(selected);
    let active = selected.clone();
    let progress = motion_progress(
        MotionToken::Micro,
        move || active(),
        untrack(|| selected()),
    );
    super::M3Button::with_content(content)
        .text()
        .colors(move || super::m3_from_config(config))
        .on_click(move || (select.borrow_mut())())
        .into_view()
        .style(move |s| {
            let config = config.get();
            let selected = selected();
            let progress = progress.get() as f32;
            super::selectable_row_style(
                s.height(24.0)
                    .items_center()
                    .padding_horiz(7.0)
                    .margin_right(4.0)
                    .flex_shrink(0.0_f32)
                    .border_radius(4.0)
                    .border(1.0)
                    .border_color(
                        config
                            .color(SparrowColor::EDITOR_LINK)
                            .multiply_alpha(progress),
                    ),
                &config,
                selected,
            )
            .background(
                config
                    .color(SparrowColor::PANEL_SELECTION_BACKGROUND)
                    .multiply_alpha(progress),
            )
            .focus_visible(|s| {
                s.border_color(config.color(SparrowColor::EDITOR_CARET))
            })
        })
}

/// Close affordance for compact tab strips. Use the same glyph size and hit
/// target across tools while keeping it inside a 24-pixel tab.
pub(crate) fn tab_close_button(
    close: impl Fn() + 'static,
    tooltip: &'static str,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    super::icon_button(
        || crate::config::icon::SparrowIcons::CLOSE,
        move || tooltip,
        config,
        || super::IconButtonStyle {
            size: Some(20.0),
            icon_size: Some(14.0),
            ..Default::default()
        },
    )
    .on_click_stop(move |_| close())
}

#[derive(Clone, Copy)]
pub struct TabStrip {
    active: RwSignal<Option<(ViewId, Rect)>>,
}

impl TabStrip {
    pub fn tab(
        self,
        content: impl IntoView + 'static,
        selected: impl Fn() -> bool + Clone + 'static,
        select: impl FnMut() + 'static,
        config: ReadSignal<Arc<SparrowConfig>>,
    ) -> impl View {
        self.item(
            tab_button(content, selected.clone(), select, config),
            selected,
        )
    }

    /// Register a tab that is a direct child of the strip's content row.
    pub fn item<V: View + 'static>(
        self,
        view: V,
        selected: impl Fn() -> bool + 'static,
    ) -> V {
        self.item_with_bounds(view, selected, create_rw_signal(Rect::ZERO))
    }

    pub(crate) fn item_with_bounds<V: View + 'static>(
        self,
        view: V,
        selected: impl Fn() -> bool + 'static,
        bounds: RwSignal<Rect>,
    ) -> V {
        let id = view.id();
        let clear = move || {
            if self
                .active
                .try_get_untracked()
                .flatten()
                .is_some_and(|(active, _)| active == id)
            {
                self.active.set(None);
            }
        };
        create_effect(move |_| {
            if selected() {
                let rect = bounds.get();
                let target = Some((id, Rect::new(rect.x0, 0.0, rect.x1, 0.0)));
                if rect.width() > 0.0 && self.active.get_untracked() != target {
                    self.active.set(target);
                }
            } else {
                clear();
            }
        });
        view.style(|s| s.flex_shrink(0.0_f32))
            .on_resize(move |rect| bounds.set(rect))
            .on_cleanup(clear)
    }
}

/// Scrolls an intrinsic-width row only when it exceeds the available width.
/// Active tabs are fully revealed on selection, layout changes, and viewport resize.
pub fn tab_strip<V: View + 'static>(build: impl FnOnce(TabStrip) -> V) -> Scroll {
    tab_strip_with_callback(build, |_| {})
}

pub(crate) fn tab_strip_with_callback<V: View + 'static>(
    build: impl FnOnce(TabStrip) -> V,
    on_scroll: impl Fn(Rect) + 'static,
) -> Scroll {
    let active = create_rw_signal(None);
    let width = create_rw_signal(0.0);
    let content = build(TabStrip { active });
    super::sparrow_scroll::horizontal_scroll_with_callback(
        content.style(|s| s.items_center()),
        on_scroll,
    )
    .scroll_style(|s| s.handle_thickness(3).track_thickness(3))
    .ensure_visible(move || {
        width.track();
        active.get().map_or(Rect::ZERO, |(_, bounds)| bounds)
    })
    .on_resize(move |rect| {
        if width.get_untracked() != rect.width() {
            width.set(rect.width());
        }
    })
    .style(|s| s.min_width(0.0).flex_shrink(1.0_f32))
}
