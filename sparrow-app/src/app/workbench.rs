//! Workbench layout and tool window docking.

use std::rc::Rc;

use crate::{
    panel::{
        position::PanelContainerPosition,
        view::{panel_container_view, tool_window_stripe},
    },
    window_tab::{Focus, WindowTabData},
};
use floem::{
    IntoView, View, ViewId,
    context::EventCx,
    event::{Event, EventPropagation},
    kurbo::Point,
    reactive::{RwSignal, SignalGet, SignalUpdate, SignalWith, create_memo},
    views::{Decorators, stack},
};

use super::window_messages::window_message_view;

/// Release editor keyboard routing before an outside click reaches its target.
/// Panel controls can then establish their own focus during pointer dispatch.
pub(super) struct WorkbenchPointerFocus {
    id: ViewId,
    editor: ViewId,
    editor_origin: RwSignal<Point>,
    focus: RwSignal<Focus>,
}

impl WorkbenchPointerFocus {
    pub(super) fn new(
        child: impl IntoView + 'static,
        editor: ViewId,
        editor_origin: RwSignal<Point>,
        focus: RwSignal<Focus>,
    ) -> Self {
        let id = ViewId::new();
        id.set_children([child.into_view()]);
        Self {
            id,
            editor,
            editor_origin,
            focus,
        }
    }
}

impl View for WorkbenchPointerFocus {
    fn id(&self) -> ViewId {
        self.id
    }

    fn event_before_children(
        &mut self,
        _cx: &mut EventCx,
        event: &Event,
    ) -> EventPropagation {
        if let Event::PointerDown(pointer) = event
            && self.focus.get_untracked() == Focus::Workbench
            && !self.editor.get_size().is_some_and(|size| {
                size.to_rect()
                    .with_origin(self.editor_origin.get_untracked())
                    .contains(pointer.pos)
            })
        {
            self.focus.set(Focus::None);
        }
        EventPropagation::Continue
    }
}

pub(super) fn workbench(
    window_tab_data: Rc<WindowTabData>,
    editor: impl View + 'static,
) -> impl View {
    let workbench_size = window_tab_data.common.workbench_size;
    let main_split_width = window_tab_data.main_split.width;
    let panel = window_tab_data.panel.clone();
    let dock_width_scale = {
        let panel = panel.clone();
        let config = window_tab_data.common.config;
        create_memo(move |_| {
            let available = panel.available_size.get().width
                - 2.0 * config.get().ui.tool_window_stripe_width() as f64
                - 6.0;
            let shown_docks = panel.size.with(|size| {
                [
                    (PanelContainerPosition::Left, size.left),
                    (PanelContainerPosition::Right, size.right),
                ]
                .map(|(position, width)| {
                    if panel.is_container_shown(&position, true) {
                        width.max(0.0)
                    } else {
                        0.0
                    }
                })
            });
            // Saved dimensions can exceed the current window after reopening or docking.
            fit_side_docks(available, shown_docks)
        })
    };
    stack((
        tool_window_stripe(window_tab_data.clone(), true),
        stack((
            stack((
                panel_container_view(
                    window_tab_data.clone(),
                    PanelContainerPosition::Left,
                    dock_width_scale,
                ),
                editor.on_resize(move |rect| {
                    let width = rect.width();
                    if main_split_width.get_untracked() != width {
                        main_split_width.set(width);
                    }
                }),
                panel_container_view(
                    window_tab_data.clone(),
                    PanelContainerPosition::Right,
                    dock_width_scale,
                ),
            ))
            .style(move |s| {
                let bottom_maximized = panel.panel_bottom_maximized(true)
                    && panel
                        .is_container_shown(&PanelContainerPosition::Bottom, true);
                s.width_full()
                    .flex_grow(1.0_f32)
                    .flex_basis(0.0)
                    .min_height(0.0)
                    .gap(3.0)
                    .apply_if(bottom_maximized, |s| s.hide())
            }),
            panel_container_view(
                window_tab_data.clone(),
                PanelContainerPosition::Bottom,
                dock_width_scale,
            ),
        ))
        .style(|s| {
            s.height_full()
                .flex_col()
                .flex_grow(1.0_f32)
                .flex_basis(0.0)
                .min_width(0.0)
                .gap(3.0)
        }),
        tool_window_stripe(window_tab_data.clone(), false),
        window_message_view(window_tab_data.clone()),
    ))
    .on_resize(move |rect| {
        let size = rect.size();
        if size != workbench_size.get_untracked() {
            workbench_size.set(size);
        }
    })
    .style(move |s| s.size_full().gap(0.0).padding_bottom(2.0))
    .debug_name("Workbench")
}

fn fit_side_docks(available: f64, [left, right]: [f64; 2]) -> f64 {
    let editor_width = if left > 0.0 && right > 0.0 {
        (available * 0.4).clamp(0.0, 360.0)
    } else {
        (available / 3.0).clamp(0.0, 150.0)
    };
    ((available - editor_width).max(0.0) / (left + right).max(1.0)).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::fit_side_docks;

    #[test]
    fn large_saved_docks_leave_room_for_the_editor() {
        assert_eq!(fit_side_docks(725.0, [420.0, 0.0]), 1.0);
        let requested = 420.0 + 466.0;
        let docks = [420.0, 466.0];
        let editor_width = 725.0 - requested * fit_side_docks(725.0, docks);
        assert_eq!(editor_width, 290.0);
        assert_eq!(fit_side_docks(1920.0, docks), 1.0);
        assert_eq!(fit_side_docks(0.0, docks), 0.0);
    }
}
