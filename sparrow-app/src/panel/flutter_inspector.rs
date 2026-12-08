//! Live widget inspector for the current Flutter debug session.

use std::{rc::Rc, sync::Arc};

use floem::{
    IntoView, View,
    peniko::Color,
    reactive::{ReadSignal, SignalGet, SignalWith},
    style::{CursorStyle, Style},
    unit::Px,
    views::{Decorators, empty, label, scroll::ScrollCustomStyle, stack},
};

use super::{kind::PanelKind, position::PanelPosition};
use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    dart::vm_service::InspectorState,
    widgets::{IconButtonStyle, clickable_icon, icon_button, tooltip_label},
    window_tab::WindowTabData,
};

const INSPECTOR_DOCS: &str = "https://docs.flutter.dev/tools/devtools/inspector";

mod glyphs;
mod hierarchy;
mod properties;
mod runtime_actions;

pub fn flutter_inspector_panel(
    window: Rc<WindowTabData>,
    _position: PanelPosition,
) -> impl View {
    let data = window.flutter_inspector.clone();
    let config = window.common.config;
    let device = window.flutter_hot_reload.selected_device;
    let state = data.state;
    let refresh_inspector = data.clone();
    let run_output = window.clone();
    let header = super::chrome::header_with_actions(
        window,
        PanelKind::FlutterInspector,
        PanelKind::FlutterInspector.title(),
        empty(),
        Some(
            clickable_icon(
                || SparrowIcons::LOGCAT_REFRESH,
                move || refresh_inspector.refresh(),
                || false,
                move || state.get() != InspectorState::Connected,
                || "Refresh Widget Tree",
                config,
            )
            .into_any(),
        ),
    );
    let toolbar = runtime_actions::toggle_bar(&data, config);
    let footer = stack((
        footer_link(
            "Docs",
            ('\u{e377}', SparrowIcons::FILE),
            INSPECTOR_DOCS,
            config,
        ),
        label(|| "·"),
        footer_link(
            "Tutorial",
            ('\u{e457}', SparrowIcons::START),
            "https://docs.flutter.dev/learn/pathway/tutorial/devtools",
            config,
        ),
        label(|| "·"),
        label(move || {
            device.with(|device| {
                device
                    .as_ref()
                    .map(|device| match device.target_platform.as_deref() {
                        Some("linux-x64") => "x64 (64 bit) linux".to_string(),
                        Some("linux-arm64") => "arm64 (64 bit) linux".to_string(),
                        Some("windows-x64") => "x64 (64 bit) windows".to_string(),
                        _ => device.name.clone(),
                    })
                    .unwrap_or_default()
            })
        })
        .style(|s| {
            s.min_width(0.0)
                .text_ellipsis()
                .margin_left(18.0)
                .translate_x(Px(2.0))
                .translate_y(Px(1.0))
        }),
        empty().style(|s| s.flex_grow(1.0_f32)),
        stack((
            runtime_actions::inspector_settings(&data, config, false),
            icon_button(
                || SparrowIcons::DEBUG,
                || "Show Flutter run output",
                config,
                || IconButtonStyle {
                    size: Some(26.0),
                    icon_size: Some(13.0),
                    ..Default::default()
                },
            )
            .on_click_stop(move |_| run_output.show_panel(PanelKind::FlutterRun)),
            tooltip_label(
                config,
                label(|| "?")
                    .style(move |s| {
                        s.size(14.0, 14.0)
                            .items_center()
                            .justify_center()
                            .font_bold()
                            .font_size(10.0)
                            .border(1.0)
                            .border_radius(7.0)
                            .margin_horiz(6.0)
                            .cursor(CursorStyle::Pointer)
                            .border_color(
                                config.get().color(SparrowColor::PANEL_FOREGROUND),
                            )
                    })
                    .on_click_stop(|_| open_link(INSPECTOR_DOCS)),
                || "Inspector help",
            ),
        ))
        .style(|s| s.items_center().gap(20.0).flex_shrink(0.0_f32)),
    ))
    .style(move |s| {
        let config = config.get();
        s.width_full()
            .height(29.0)
            .flex_shrink(0.0_f32)
            .items_center()
            .gap(8.0)
            .padding_horiz(12.0)
            .font_size(12.0)
            .border_top(1.0)
            .border_color(
                config
                    .color(SparrowColor::SPARROW_BORDER)
                    .lerp_rect(config.color(SparrowColor::PANEL_FOREGROUND), 0.13),
            )
    });

    stack((
        header,
        toolbar,
        hierarchy::tree_and_properties_view(&data, config),
        footer,
    ))
    .style(move |s| {
        s.size_full()
            .flex_col()
            .font_family(super::chrome::PANEL_FONT.to_string())
            .color(text_color(&config.get()))
    })
    .debug_name("Flutter Inspector Panel")
}

fn footer_link(
    title: &'static str,
    (glyph, fallback): (char, &'static str),
    url: &'static str,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let icon = if cfg!(feature = "vendored-fonts") {
        label(move || glyph.to_string())
            .style(move |s| {
                s.size(13.0, 13.0)
                    .items_center()
                    .justify_center()
                    .selectable(false)
                    .font_size(14.0)
                    .font_family("Material Icons".to_string())
                    .color(config.get().color(SparrowColor::PANEL_FOREGROUND))
            })
            .into_any()
    } else {
        floem::views::svg(move || config.get().ui_svg(fallback))
            .style(|s| s.size(13.0, 13.0))
            .into_any()
    };
    stack((
        icon,
        label(move || title).style(|s| {
            s.color(LINK_COLOR)
                .border_bottom(1.0)
                .border_color(LINK_COLOR.multiply_alpha(0.44))
        }),
    ))
    .on_click_stop(move |_| open_link(url))
    .style(|s| s.items_center().gap(4.0).cursor(CursorStyle::Pointer))
}

fn open_link(url: &str) {
    if let Err(error) = open::that(url) {
        tracing::warn!(%error, "Unable to open Flutter documentation");
    }
}

fn card_style(s: Style, config: ReadSignal<Arc<SparrowConfig>>) -> Style {
    let c = config.get();
    s.flex_col()
        .width_full()
        .flex_grow(1.0_f32)
        .flex_basis(0.0)
        .min_height(0.0)
        .border(1.0)
        .border_radius(14.0)
        .border_color(card_border(&c))
        .background(c.color(SparrowColor::PANEL_BACKGROUND))
}

fn card_border(config: &SparrowConfig) -> floem::peniko::Color {
    config
        .color(SparrowColor::SPARROW_BORDER)
        .lerp_rect(config.color(SparrowColor::PANEL_FOREGROUND), 0.025)
}

const LINK_COLOR: Color = Color::from_rgb8(73, 194, 245);

fn text_color(config: &SparrowConfig) -> Color {
    let foreground = config.color(SparrowColor::PANEL_FOREGROUND);
    if foreground.to_rgba8() == Color::from_rgb8(188, 190, 196).to_rgba8() {
        Color::from_rgb8(199, 198, 202)
    } else {
        foreground
    }
}

fn scrollbar_style(
    s: ScrollCustomStyle,
    config: &SparrowConfig,
) -> ScrollCustomStyle {
    let background = config.color(SparrowColor::PANEL_BACKGROUND);
    let thumb = if background.to_rgba8() == Color::from_rgb8(25, 26, 28).to_rgba8() {
        Color::from_rgb8(77, 78, 81)
    } else {
        background.lerp_rect(config.color(SparrowColor::PANEL_FOREGROUND), 0.32)
    };
    s.handle_thickness(8.0)
        .handle_rounded(true)
        .handle_background(thumb)
        .track_thickness(8.0)
        .vertical_track_inset(3.0)
        .horizontal_track_inset(0.5)
}
