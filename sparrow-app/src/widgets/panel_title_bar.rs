use std::sync::Arc;

use floem::{
    AnyView, View, ViewId,
    context::PaintCx,
    event::EventListener,
    reactive::{
        Memo, ReadSignal, SignalGet, SignalUpdate, create_effect, create_memo,
        create_rw_signal,
    },
    text::Weight,
    unit::Px,
    views::{Decorators, label, stack, stack_from_iter},
};

use super::motion::{MotionToken, motion_progress};
use crate::config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons};

/// Retain the actions' layout space while suppressing hidden paint.
struct HeaderActions {
    id: ViewId,
    hovered: ReadSignal<bool>,
    always_show: bool,
    reveal: ReadSignal<f64>,
    reduced: Memo<bool>,
}

impl View for HeaderActions {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let reduced = self.reduced.get_untracked();
        let progress = self.reveal.get_untracked();
        if !(self.always_show
            || self.hovered.get_untracked()
            || !reduced && progress > 0.0)
        {
            return;
        }
        if self.always_show || reduced || progress == 1.0 {
            cx.paint_children(self.id);
        } else {
            cx.save();
            cx.offset((4.0 * (1.0 - progress), 0.0));
            cx.paint_children(self.id);
            cx.restore();
        }
    }
}

pub(crate) struct PanelTitleBarParams<Content, Close, TitleView> {
    pub(crate) title: &'static str,
    pub(crate) subtitle: Option<&'static str>,
    pub(crate) content: Content,
    pub(crate) actions: Option<AnyView>,
    pub(crate) close: Close,
    pub(crate) config: ReadSignal<Arc<SparrowConfig>>,
    pub(crate) always_show_actions: bool,
    pub(crate) title_view: TitleView,
    pub(crate) compact_hide: bool,
}

/// Panel tabs and other persistent content stay visible as the action group
/// animates. Reserving space for the group keeps tab widths stable on hover.
pub fn panel_title_bar(
    title: &'static str,
    subtitle: Option<&'static str>,
    content: impl View + 'static,
    actions: Option<AnyView>,
    close: impl Fn() + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    panel_title_bar_with_visibility(PanelTitleBarParams {
        title,
        subtitle,
        content,
        actions,
        close,
        config,
        always_show_actions: false,
        title_view: label(move || title).style(|s| s.font_weight(Weight(600))),
        compact_hide: false,
    })
}

pub(crate) fn panel_title_bar_with_visibility<Content, Close, TitleView>(
    params: PanelTitleBarParams<Content, Close, TitleView>,
) -> impl View
where
    Content: View + 'static,
    Close: Fn() + 'static,
    TitleView: View + 'static,
{
    let PanelTitleBarParams {
        title,
        subtitle,
        content,
        actions,
        close,
        config,
        always_show_actions,
        title_view,
        compact_hide,
    } = params;
    let hovered = create_rw_signal(false);
    let reveal = motion_progress(
        MotionToken::Micro,
        move || always_show_actions || hovered.get(),
        always_show_actions,
    );
    let reduced = create_memo(|_| crate::system_motion::workbench_reduces_motion());
    let actions = stack((
        stack_from_iter(actions),
        super::icon_button(
            || SparrowIcons::WINDOW_MINIMIZE,
            move || format!("Hide {title}"),
            config,
            move || super::IconButtonStyle {
                foreground: compact_hide.then(|| {
                    config
                        .get()
                        .color(SparrowColor::PANEL_FOREGROUND)
                        .multiply_alpha(0.52)
                }),
                ..Default::default()
            },
        )
        .on_click_stop(move |_| close())
        .style(move |s| s.apply_if(compact_hide, |s| s.translate_y(Px(-1.0)))),
    ))
    .disabled(move || !always_show_actions && !hovered.get())
    .style(move |s| {
        s.items_center()
            .gap(2.0)
            .apply_if(!always_show_actions && !hovered.get(), |s| {
                s.pointer_events_none()
            })
    });
    let action_group_id = ViewId::new();
    action_group_id.set_children([actions]);
    create_effect(move |_| {
        reveal.get();
        hovered.get();
        reduced.get();
        action_group_id.request_paint();
    });
    let actions = HeaderActions {
        id: action_group_id,
        hovered: hovered.read_only(),
        always_show: always_show_actions,
        reveal,
        reduced,
    }
    .style(|s| s.flex_shrink(0.0_f32));

    stack((
        stack((
            title_view
                .style(move |s| s.min_width(0.0).text_ellipsis().selectable(false)),
            stack_from_iter(subtitle.map(|subtitle| {
                label(move || subtitle).style(move |s| {
                    s.min_width(0.0).text_ellipsis().selectable(false).color(
                        config.get().color(SparrowColor::PANEL_FOREGROUND_DIM),
                    )
                })
            }))
            .style(move |s| {
                s.min_width(0.0).apply_if(subtitle.is_none(), |s| s.hide())
            }),
            content.style(|s| s.min_width(0.0)),
        ))
        .style(|s| s.items_center().flex_grow(1.0_f32).min_width(0.0).gap(8.0)),
        actions,
    ))
    .on_event_cont(EventListener::PointerEnter, move |_| hovered.set(true))
    .on_event_cont(EventListener::PointerLeave, move |_| hovered.set(false))
    .style(move |s| {
        let config = config.get();
        let border = config.color(SparrowColor::SPARROW_BORDER);
        let border = if reduced.get() {
            let progress = reveal.get() as f32;
            border.lerp_rect(
                config.color(SparrowColor::SPARROW_ICON_ACTIVE),
                0.72 * progress * (1.0 - progress),
            )
        } else {
            border
        };
        s.height(config.ui.header_height().max(config.ui.icon_size() + 12) as f64)
            .font_size(13.0)
            .width_full()
            .min_width(0.0)
            .items_center()
            .padding_horiz(8.0)
            .apply_if(always_show_actions, |s| s.padding_left(13.0))
            .gap(4.0)
            .flex_shrink(0.0_f32)
            .border_bottom(1.0)
            .border_color(border)
    })
}
