use std::{rc::Rc, sync::Arc};

use floem::{
    IntoView, View,
    event::EventListener,
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate},
    style::CursorStyle,
    views::{Decorators, stack},
};

use crate::{
    config::{SparrowConfig, color::SparrowColor},
    widgets::tree_chevron,
};

pub(crate) fn tree_row(
    depth: usize,
    indent_per_level: f32,
    row_height: impl Fn() -> f32 + 'static,
    expanded: impl Fn() -> bool + 'static,
    has_children: impl Fn() -> bool + 'static,
    filtering: bool,
    on_toggle: impl Fn() + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
    hovered: RwSignal<bool>,
    is_selected: impl Fn() -> bool + 'static,
    interactive: bool,
    content: impl View + 'static,
    on_activate: impl Fn() + 'static,
) -> impl View {
    let can_expand = Rc::new(move || has_children() && !filtering);
    let initially_expandable = can_expand();
    let chevron_can_expand = Rc::clone(&can_expand);
    let chevron = tree_chevron(config, expanded, move || chevron_can_expand())
        .style(move |s| {
            s.margin_left(depth as f32 * indent_per_level)
                .margin_right(4.0)
        });
    let chevron = if initially_expandable {
        let click_can_expand = Rc::clone(&can_expand);
        chevron
            .on_click_stop(move |_| {
                if click_can_expand() {
                    on_toggle();
                }
            })
            .into_any()
    } else {
        chevron.into_any()
    };

    stack((chevron, content))
        .on_event_cont(EventListener::PointerEnter, move |_| hovered.set(true))
        .on_event_cont(EventListener::PointerLeave, move |_| hovered.set(false))
        .on_click_stop(move |_| {
            if interactive {
                on_activate();
            }
        })
        .style(move |s| {
            s.padding_left(5.0)
                .height(row_height())
                .items_center()
                .width_pct(100.0)
                .border_radius(4.0)
                .apply_if(interactive, |s| s.cursor(CursorStyle::Pointer))
                .font_size(13.0)
                .apply_if(is_selected(), |s| {
                    s.background(
                        config.get().color(SparrowColor::PANEL_CURRENT_BACKGROUND),
                    )
                })
                .apply_if(hovered.get() && !is_selected() && interactive, |s| {
                    s.background(
                        config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                    )
                })
        })
}
