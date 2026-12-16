//! Shared tool-window title bar, used by the reference layout.
use super::{kind::PanelKind, position::PanelPosition};
use crate::widgets::popup_menu::PopupMenuExt;
use crate::widgets::popup_menu::{Menu, MenuItem};
use crate::{
    config::{color::SparrowColor, icon::SparrowIcons},
    widgets::{
        IconButtonStyle, PanelTitleBarParams, icon_button,
        panel_title_bar_with_visibility,
    },
    window_tab::WindowTabData,
};
use floem::{
    AnyView, IntoView, View,
    reactive::SignalGet,
    text::Weight,
    unit::Px,
    views::{Decorators, label, stack},
};
use std::rc::Rc;
pub(super) const PANEL_FONT: &str = "Roboto, sans-serif";
pub(super) const PANEL_HEADING_FONT: &str = "Roboto, sans-serif";

pub fn header(
    window: Rc<WindowTabData>,
    kind: PanelKind,
    title: &'static str,
    tabs: impl View + 'static,
) -> impl View {
    header_with_actions(window, kind, title, tabs, None)
}

pub(super) fn header_with_actions(
    window: Rc<WindowTabData>,
    kind: PanelKind,
    title: &'static str,
    tabs: impl View + 'static,
    actions: Option<AnyView>,
) -> impl View {
    let config = window.common.config;
    let hide = window.panel.clone();
    let menu_panel = window.panel.clone();
    let maximize = window.panel.clone();
    let structure = kind == PanelKind::DartOutline;
    let inspector = kind == PanelKind::FlutterInspector;
    let title_style = move |s: floem::style::Style| {
        s.font_weight(Weight(if structure || inspector { 400 } else { 600 }))
    };
    let title_view = label(move || title).style(title_style).into_any();
    #[cfg(outline_lcd)]
    let title_view = if structure || inspector {
        super::outline_text::outline_text(
            title.to_owned(),
            config,
            SparrowColor::PANEL_FOREGROUND,
            super::outline_text::LcdFont::Title,
            || false,
        )
        .style(title_style)
        .into_any()
    } else {
        title_view
    };
    let actions = stack((
        floem::views::stack_from_iter(actions),
        icon_button(
            || SparrowIcons::WINDOW_MORE,
            || "Tool Window Options",
            config,
            move || IconButtonStyle {
                foreground: structure.then(|| {
                    config
                        .get()
                        .color(SparrowColor::PANEL_FOREGROUND)
                        .multiply_alpha(0.80)
                }),
                ..Default::default()
            },
        )
        .style(move |s| s.apply_if(structure, |s| s.translate_x(Px(1.0))))
        .ide_popout_menu(move || {
            let left = menu_panel.clone();
            let right = menu_panel.clone();
            let bottom = menu_panel.clone();
            let close = menu_panel.clone();
            Menu::new("")
                .entry(MenuItem::new("Move to Left").action(move || {
                    left.move_panel_to_position(kind, &PanelPosition::LeftTop)
                }))
                .entry(MenuItem::new("Move to Right").action(move || {
                    right.move_panel_to_position(kind, &PanelPosition::RightTop)
                }))
                .entry(MenuItem::new("Move to Bottom").action(move || {
                    bottom.move_panel_to_position(kind, &PanelPosition::BottomLeft)
                }))
                .separator()
                .entry(MenuItem::new("Hide").action(move || close.hide_panel(&kind)))
        }),
    ))
    .style(move |s| {
        s.items_center()
            .gap(2.0)
            .apply_if(kind == PanelKind::DartOutline, |s| {
                s.translate_x(Px(1.0)).translate_y(Px(-1.0))
            })
    });
    panel_title_bar_with_visibility(PanelTitleBarParams {
        title,
        subtitle: None,
        content: tabs,
        actions: Some(actions.into_any()),
        close: move || hide.hide_panel(&kind),
        config,
        always_show_actions: structure || inspector,
        title_view,
        compact_hide: structure,
    })
    .style(move |s| {
        s.apply_if(
            matches!(kind, PanelKind::DartOutline | PanelKind::FlutterInspector),
            |s| s.font_family(PANEL_FONT.to_string()).font_size(12.0),
        )
        .apply_if(kind == PanelKind::FlutterInspector, |s| {
            s.padding_left(13.0)
        })
        .apply_if(kind == PanelKind::DartOutline, |s| {
            let ui = &config.get().ui;
            s.height(ui.header_height().max(ui.icon_size() + 12) as f64 - 1.0)
                .padding_left(13.0)
                .padding_right(11.0)
                .border_bottom(0.0)
        })
    })
    .on_double_click_stop(move |_| maximize.toggle_maximize(&kind))
}
