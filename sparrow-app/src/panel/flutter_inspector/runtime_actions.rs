//! Inspector runtime controls.

use std::sync::Arc;

use floem::{
    Renderer, View,
    kurbo::{BezPath, Circle, Line, Rect, Stroke},
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate},
    views::{Decorators, canvas, empty, stack},
};
use serde_json::json;

use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    dart::vm_service::{FlutterInspectorData, InspectorState},
    widgets::{
        IconButtonStyle, M3Button, icon_button, interactive_row_style,
        m3_from_config,
        popup_menu::{Menu, MenuItem, PopupMenuExt},
        tooltip_label,
    },
};

pub(super) fn toggle_bar(
    data: &FlutterInspectorData,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View + use<> {
    let state = data.state.read_only();
    let switches = data.runtime_switches;
    let client = data.client.clone();
    let settings = inspector_settings(data, config, true);
    let toggles = stack((
        runtime_toggle(
            data,
            SparrowIcons::INSPECTOR_SLOW_ANIMATIONS,
            switches.slow_animations,
            "Run animations 5 times slower to help fine-tune them",
            "ext.flutter.timeDilation",
            config,
        ),
        runtime_toggle(
            data,
            SparrowIcons::INSPECTOR_GUIDELINES,
            switches.debug_paint,
            "Overlay guidelines to assist with fixing layout issues",
            "ext.flutter.debugPaint",
            config,
        ),
        runtime_toggle(
            data,
            SparrowIcons::INSPECTOR_BASELINES,
            switches.baselines,
            "Show baselines to check if text is aligned",
            "ext.flutter.debugPaintBaselinesEnabled",
            config,
        ),
        runtime_toggle(
            data,
            SparrowIcons::SYMBOL_COLOR,
            switches.repaint_rainbow,
            "Show borders that change color when elements repaint",
            "ext.flutter.repaintRainbow",
            config,
        ),
        runtime_toggle(
            data,
            SparrowIcons::INSPECTOR_IMAGE,
            switches.oversized_images,
            "Highlight oversized images by inverting their colors and flipping them",
            "ext.flutter.invertOversizedImages",
            config,
        ),
    ))
    .style(move |s| {
        s.items_center()
            .border_radius(13.0)
            .border(1.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    });

    let implementation_widgets = RwSignal::new(false);
    stack((
        runtime_toggle(
            data,
            SparrowIcons::FLUTTER_INSPECTOR,
            switches.select_widget,
            "Select a widget on the device",
            "ext.flutter.inspector.show",
            config,
        ),
        toolbar_button(
            SparrowIcons::INSPECTOR_IMPLEMENTATION,
            move || {
                implementation_widgets.update(|enabled| {
                    *enabled = !*enabled;
                    client.show_implementation_widgets(*enabled);
                })
            },
            move || implementation_widgets.get(),
            move || state.get() != InspectorState::Connected,
            "Show implementation widgets",
            config,
        )
        .style(|s| s.margin_left(10.0)),
        empty().style(|s| s.flex_grow(1.0_f32)),
        toggles,
        settings.style(|s| s.margin_left(8.0)),
    ))
    .style(|s| {
        s.width_full()
            .height(39.0)
            .padding_bottom(6.0)
            .flex_shrink(0.0_f32)
            .items_center()
            .padding_horiz(6.0)
            .gap(6.0)
    })
}

pub(super) fn inspector_settings(
    data: &FlutterInspectorData,
    config: ReadSignal<Arc<SparrowConfig>>,
    outlined: bool,
) -> impl View + use<> {
    let client = data.client.clone();
    let overlay = data.runtime_switches.performance_overlay;
    icon_button(
        || SparrowIcons::SETTINGS,
        || "Inspector options",
        config,
        || IconButtonStyle {
            size: Some(26.0),
            icon_size: Some(13.0),
            radius: Some(13.0),
            ..Default::default()
        },
    )
    .style(move |s| {
        s.apply_if(outlined, |s| {
            s.border(1.0)
                .border_radius(13.0)
                .border_color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
        })
    })
    .ide_popout_menu(move || {
        let client = client.clone();
        Menu::new("").entry(
            MenuItem::new(if overlay.get_untracked() {
                "Hide Performance Overlay"
            } else {
                "Show Performance Overlay"
            })
            .action(move || {
                overlay.update(|enabled| {
                    *enabled = !*enabled;
                    client.set_performance_overlay(None, *enabled);
                });
            }),
        )
    })
}

fn runtime_toggle(
    data: &FlutterInspectorData,
    icon: &'static str,
    flag: RwSignal<bool>,
    tooltip: &'static str,
    method: &'static str,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View + use<> {
    let state = data.state.read_only();
    let client = data.client.clone();
    toolbar_button(
        icon,
        move || {
            flag.update(|enabled| {
                *enabled = !*enabled;
                let params = if method == "ext.flutter.timeDilation" {
                    json!({ "timeDilation": if *enabled { "5.0" } else { "1.0" } })
                } else {
                    json!({ "enabled": enabled.to_string() })
                };
                client.call_service_extension(method, params);
            })
        },
        move || flag.get(),
        move || state.get() != InspectorState::Connected,
        tooltip,
        config,
    )
}

fn toolbar_button(
    icon: &'static str,
    action: impl Fn() + 'static,
    active: impl Fn() -> bool + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    tooltip: &'static str,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let separate = matches!(
        icon,
        SparrowIcons::FLUTTER_INSPECTOR | SparrowIcons::INSPECTOR_IMPLEMENTATION
    );
    let glyph = canvas(move |cx, _| {
        let c = config.get();
        let foreground = c
            .color(SparrowColor::PANEL_FOREGROUND)
            .multiply_alpha(if disabled() { 0.45 } else { 1.0 });
        let stroke = Stroke::new(1.25);
        let line = |cx: &mut floem::context::PaintCx, x0, y0, x1, y1| {
            cx.stroke(&Line::new((x0, y0), (x1, y1)), foreground, &stroke);
        };
        match icon {
            SparrowIcons::FLUTTER_INSPECTOR => {
                cx.stroke(&Circle::new((7.0, 7.0), 2.25), foreground, &stroke);
                for (x0, y0, x1, y1) in [
                    (7., 1., 7., 4.),
                    (7., 10., 7., 13.),
                    (1., 7., 4., 7.),
                    (10., 7., 13., 7.),
                ] {
                    line(cx, x0, y0, x1, y1);
                }
            }
            SparrowIcons::INSPECTOR_IMPLEMENTATION => {
                line(cx, 4.5, 4.0, 1.5, 7.0);
                line(cx, 1.5, 7.0, 4.5, 10.0);
                line(cx, 9.5, 4.0, 12.5, 7.0);
                line(cx, 12.5, 7.0, 9.5, 10.0);
            }
            SparrowIcons::INSPECTOR_SLOW_ANIMATIONS => {
                cx.stroke(&Circle::new((7.0, 8.25), 4.25), foreground, &stroke);
                line(cx, 5.25, 1.5, 8.75, 1.5);
                line(cx, 7.0, 1.5, 7.0, 4.0);
                line(cx, 7.0, 5.5, 7.0, 8.5);
            }
            SparrowIcons::INSPECTOR_GUIDELINES => {
                line(cx, 2.0, 3.5, 2.0, 10.5);
                line(cx, 12.0, 3.5, 12.0, 10.5);
                line(cx, 2.0, 7.0, 12.0, 7.0);
                line(cx, 5.0, 5.5, 5.0, 8.5);
                line(cx, 9.0, 5.5, 9.0, 8.5);
            }
            SparrowIcons::INSPECTOR_BASELINES => {
                line(cx, 0.5, 11.75, 13.5, 11.75);
                line(cx, 1.0, 9.5, 4.25, 2.0);
                line(cx, 4.25, 2.0, 7.5, 9.5);
                line(cx, 2.5, 7.0, 6.0, 7.0);
                line(cx, 8.0, 9.5, 10.5, 4.5);
                line(cx, 10.5, 4.5, 13.0, 9.5);
            }
            SparrowIcons::SYMBOL_COLOR => {
                line(cx, 2.0, 10.0, 10.0, 2.0);
                line(cx, 4.0, 12.0, 12.0, 4.0);
                line(cx, 9.0, 3.0, 11.0, 5.0);
                cx.stroke(&Circle::new((10.5, 10.5), 1.75), foreground, &stroke);
            }
            _ => {
                cx.fill(
                    &Rect::new(2.0, 2.5, 12.0, 11.5).to_rounded_rect(1.0),
                    foreground,
                    0.0,
                );
                let mut mountain = BezPath::new();
                mountain.move_to((3.5, 10.0));
                mountain.line_to((6.0, 7.0));
                mountain.line_to((7.25, 8.65));
                mountain.line_to((9.0, 6.5));
                mountain.line_to((11.0, 10.0));
                mountain.close_path();
                cx.fill(&mountain, c.color(SparrowColor::PANEL_BACKGROUND), 0.0);
            }
        }
    })
    .style(|s| s.size(14.0, 14.0));
    tooltip_label(
        config,
        M3Button::with_content(glyph)
            .text()
            .colors(move || m3_from_config(config))
            .disabled(disabled)
            .into_view()
            .style(move |s| {
                let c = config.get();
                interactive_row_style(
                    s.size(26.0, 24.0)
                        .padding(0.0)
                        .flex_shrink(0.0_f32)
                        .items_center()
                        .justify_center()
                        .apply_if(separate, |s| s.border(1.0).border_radius(12.0))
                        .apply_if(
                            !separate && icon != SparrowIcons::INSPECTOR_IMAGE,
                            |s| s.border_right(1.0),
                        )
                        .border_color(c.color(SparrowColor::SPARROW_BORDER))
                        .apply_if(active(), |s| {
                            s.background(
                                c.color(SparrowColor::PANEL_SELECTION_BACKGROUND),
                            )
                        }),
                    &c,
                )
            })
            .on_click_stop(move |_| {
                if !disabled() {
                    action();
                }
            }),
        move || tooltip,
    )
}
