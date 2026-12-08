//! Layout metrics and diagnostic properties for the selected widget.

use std::{path::PathBuf, sync::Arc};

use floem::{
    Renderer, View,
    kurbo::{BezPath, Line, Rect, Stroke},
    peniko::Color,
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate, SignalWith},
    style::CursorStyle,
    unit::Px,
    views::{
        Decorators, canvas, dyn_stack, empty, label, scroll, stack, stack_from_iter,
    },
};
use lsp_types::Position;
use serde_json::Value;

use crate::{
    command::InternalCommand,
    config::{SparrowConfig, color::SparrowColor},
    dart::vm_service::{FlutterInspectorData, InspectorSource},
    editor::location::{EditorLocation, EditorPosition},
};

const DIAGNOSTIC_FONT: &str = "JetBrains Mono, monospace";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Properties,
    Flex,
}

pub(super) fn property_inspector_view(
    data: &FlutterInspectorData,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View + use<> {
    let selected = data.selected_node;
    let details = data.widget_details;
    let layout = data.widget_layout;
    let command = data.common.internal_command;
    let tab = RwSignal::new(Tab::Properties);
    let source = move || {
        selected.with(|node| {
            node.and_then(|node| node.with(|data| data.node.source.clone()))
        })
    };
    let header = stack((
        tab_button("Widget properties", Tab::Properties, tab),
        tab_button("Flex explorer", Tab::Flex, tab),
        empty().style(|s| s.flex_grow(1.0_f32)),
        label(move || {
            source()
                .and_then(|source| {
                    let path = source_path(&source)?;
                    let file = path.file_name()?.to_str()?;
                    Some(format!("{file}:{}:{}", source.line, source.column))
                })
                .unwrap_or_default()
        })
        .on_click_stop(move |_| {
            if let Some(source) = source() {
                open_source(command, &source);
            }
        })
        .style(move |s| {
            s.font_size(12.0)
                .margin_right(4.0)
                .min_width(0.0)
                .text_ellipsis()
                .cursor(CursorStyle::Pointer)
                .color(super::LINK_COLOR)
                .border_bottom(1.0)
                .border_color(super::LINK_COLOR.multiply_alpha(0.44))
        }),
    ))
    .style(move |s| {
        s.width_full()
            .height(29.0)
            .flex_shrink(0.0_f32)
            .items_center()
            .gap(30.0)
            .padding_left(14.0)
            .border_bottom(1.0)
            .border_color(super::card_border(&config.get()))
    });

    let diagram = layout_diagram(layout, config);

    let rows = move || {
        if tab.get() == Tab::Flex {
            layout
                .with(flex_rows)
                .into_iter()
                .map(|(name, value)| (name, value, false))
                .collect::<Vec<_>>()
        } else {
            let properties = details.with(property_rows);
            if properties.is_empty() {
                selected.with(|node| {
                    node.map(|node| {
                        node.with(|data| {
                            data.node
                                .properties
                                .iter()
                                .map(|(name, value)| {
                                    (name.clone(), value.clone(), false)
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .unwrap_or_default()
                })
            } else {
                properties
            }
        }
    };
    let table = dyn_stack(
        move || rows().into_iter().enumerate().collect::<Vec<_>>(),
        |row| row.clone(),
        move |(index, (name, value, is_default))| {
            property_row(index, name, value, is_default, config)
        },
    )
    .style(|s| s.flex_col().width_full());
    let message = label(move || {
        if selected.get().is_none() {
            "Select a widget to inspect its properties"
        } else if tab.get() == Tab::Flex {
            "No flex layout for this widget"
        } else {
            "No widget properties to display"
        }
    })
    .style(move |s| {
        s.padding(10.0)
            .font_size(12.0)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            .apply_if(!rows().is_empty(), |s| s.hide())
    });
    let content = scroll(
        stack((diagram, table, message))
            .style(|s| s.flex_col().min_width_full().padding_bottom(4.0)),
    )
    .scroll_style(move |s| super::scrollbar_style(s, &config.get()))
    .style(|s| {
        s.flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(0.0)
            .width_full()
    });

    stack((header, content)).style(move |s| super::card_style(s, config))
}

fn tab_button(
    title: &'static str,
    target: Tab,
    current: RwSignal<Tab>,
) -> impl View {
    stack((label(move || title).style(move |s| {
        s.font_size(12.0)
            .font_family(super::super::chrome::PANEL_HEADING_FONT.to_string())
            .font_weight(floem::text::Weight(700))
            .translate_x(Px(if target == Tab::Properties { 1.0 } else { -1.0 }))
            .translate_y(Px(1.0))
            .text_clip()
            .selectable(false)
    }),))
    .on_click_stop(move |_| current.set(target))
    .style(move |s| {
        s.height_full()
            .items_center()
            .apply_if(target == Tab::Properties, |s| s.width(98.0))
            .padding_bottom(2.0)
            .selectable(false)
            .cursor(CursorStyle::Pointer)
            .border_bottom(3.0)
            .border_color(if current.get() == target {
                Color::from_rgb8(173, 195, 255)
            } else {
                floem::peniko::Color::TRANSPARENT
            })
    })
}

pub(super) fn open_source(
    command: crate::listener::Listener<InternalCommand>,
    source: &InspectorSource,
) {
    if let Some(path) = source_path(source) {
        command.send(InternalCommand::JumpToLocation {
            location: EditorLocation {
                path,
                position: Some(EditorPosition::Position(Position::new(
                    source.line.saturating_sub(1),
                    source.column.saturating_sub(1),
                ))),
                scroll_offset: None,
                ignore_unconfirmed: false,
                same_editor_tab: false,
            },
        });
    }
}

fn source_path(source: &InspectorSource) -> Option<PathBuf> {
    let path = PathBuf::from(&source.file);
    if path.is_absolute() {
        Some(path)
    } else {
        url::Url::parse(&source.file).ok()?.to_file_path().ok()
    }
}

fn layout_diagram(
    layout: RwSignal<Value>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    const TEXT: Color = Color::from_rgb8(14, 167, 224);
    const GREEN: Color = Color::from_rgb8(6, 172, 59);
    let has_parent_space =
        move || layout.with(|value| vertical_space(value).is_some());
    let accent = move || if has_parent_space() { GREEN } else { TEXT };

    let bounds = stack((
        label(move || layout.with(|value| diagram_name(value).to_owned())).style(
            move |s| {
                s.padding_horiz(5.0)
                    .height(19.0)
                    .items_center()
                    .font_size(12.0)
                    .background(accent())
                    .color(Color::from_rgb8(25, 26, 28))
            },
        ),
        label(move || {
            layout.with(|value| {
                let (width, height) = dimensions(value).unwrap_or_default();
                format!("h={height:.1}\nw={width:.1}")
            })
        })
        .style(move |s| {
            s.flex_grow(1.0_f32)
                .items_center()
                .justify_center()
                .translate_x(Px(3.0))
                .translate_y(Px(if has_parent_space() { 2.0 } else { 3.0 }))
                .margin_bottom(5.0)
                .line_height(1.0)
                .font_size(12.0)
                .font_family(DIAGNOSTIC_FONT.to_string())
                .color(TEXT)
        }),
    ))
    .style(move |s| {
        s.flex_col()
            .items_center()
            .width_full()
            .height(if has_parent_space() { 100.0 } else { 151.0 })
            .border(3.0)
            .border_color(accent())
            .background(Color::from_rgb8(37, 37, 39))
    });

    let spacing = canvas(|cx, size| {
        let rect = size.to_rect();
        cx.fill(&rect, Color::from_rgb8(34, 39, 41), 0.0);
        cx.save();
        cx.clip(&rect);
        let height = size.height;
        let mut x = 19.0;
        while x < size.width + height {
            let mut stripe = BezPath::new();
            stripe.move_to((x, 0.0));
            stripe.line_to((x + 26.0, 0.0));
            stripe.line_to((x + 26.0 - height, height));
            stripe.line_to((x - height, height));
            stripe.close_path();
            cx.fill(&stripe, Color::from_rgb8(45, 57, 62), 0.0);
            x += 57.5;
        }
        let x = (size.width * 0.59).round() + 0.5;
        let arrow = Color::from_rgb8(83, 115, 125);
        cx.stroke(
            &Line::new((x, 4.0), (x, height - 4.0)),
            arrow,
            &Stroke::new(1.0),
        );
        for (tip, base) in [(0.0, 6.0), (height, height - 6.0)] {
            let mut head = BezPath::new();
            head.move_to((x, tip));
            head.line_to((x - 4.0, base));
            head.line_to((x + 4.0, base));
            head.close_path();
            cx.fill(&head, arrow, 0.0);
        }
        cx.restore();
        cx.stroke(
            &Rect::new(0.5, 0.5, size.width - 0.5, height - 0.5),
            GREEN,
            &Stroke::new(1.0),
        );
    })
    .style(|s| s.absolute().inset(0.0));
    let parent = stack((
        spacing,
        label(move || {
            layout
                .with(|value| diagram_name(&value["parentRenderElement"]).to_owned())
        })
        .style(|s| {
            s.absolute()
                .inset_bottom(1.0)
                .inset_left(1.0)
                .height(19.0)
                .items_center()
                .padding_horiz(5.0)
                .font_size(12.0)
                .background(GREEN)
                .color(Color::from_rgb8(25, 26, 28))
        }),
        label(move || {
            layout.with(|value| {
                format!("{:.1}", vertical_space(value).unwrap_or_default())
            })
        })
        .style(|s| {
            s.absolute()
                .inset_left_pct(38.0)
                .inset_top(16.0)
                .font_size(12.0)
                .font_family(DIAGNOSTIC_FONT.to_string())
                .color(TEXT)
        }),
    ))
    .style(move |s| {
        s.height(51.0)
            .width_full()
            .apply_if(!has_parent_space(), |s| s.hide())
    });

    let measurements = stack_from_iter(
        ["height:", "width:", "bottom padding:"]
            .into_iter()
            .enumerate()
            .map(move |(index, name)| {
                stack((
                    label(move || name).style(move |s| {
                        s.font_size(12.0)
                            .font_family(
                                super::super::chrome::PANEL_HEADING_FONT.to_string(),
                            )
                            .color(property_caption_color(&config.get()))
                    }),
                    label(move || {
                        layout.with(|value| {
                            let (width, height) =
                                dimensions(value).unwrap_or_default();
                            let number = [
                                height,
                                width,
                                vertical_space(value).unwrap_or_default(),
                            ][index];
                            format!("{number:.1}")
                        })
                    })
                    .style(|s| {
                        s.font_size(11.0).font_family(DIAGNOSTIC_FONT.to_string())
                    }),
                ))
                .style(move |s| {
                    s.height(27.0)
                        .gap(3.0)
                        .items_center()
                        .apply_if(index == 2 && !has_parent_space(), |s| s.hide())
                })
            }),
    )
    .style(|s| {
        s.flex_col()
            .margin_left(37.0)
            .translate_y(Px(1.0))
            .min_width(0.0)
            .flex_grow(1.0_f32)
    });

    stack((
        stack((bounds, parent))
            .style(|s| s.flex_col().width(202.0).max_width_pct(49.0)),
        measurements,
    ))
    .style(move |s| {
        s.width_full()
            .items_center()
            .padding(15.0)
            .padding_left(15.0)
            .apply_if(layout.with(|value| dimensions(value).is_none()), |s| {
                s.hide()
            })
    })
}

fn property_caption_color(config: &SparrowConfig) -> Color {
    config
        .color(SparrowColor::PANEL_FOREGROUND_DIM)
        .lerp_rect(config.color(SparrowColor::PANEL_FOREGROUND), 0.52)
}

fn diagram_name(value: &Value) -> &str {
    value["description"]
        .as_str()
        .unwrap_or("Widget")
        .split(['(', ':'])
        .next()
        .unwrap_or("Widget")
}

fn dimensions(value: &Value) -> Option<(f64, f64)> {
    Some((
        value["size"]["width"].as_str()?.parse().ok()?,
        value["size"]["height"].as_str()?.parse().ok()?,
    ))
}

fn vertical_space(value: &Value) -> Option<f64> {
    let (_, height) = dimensions(value)?;
    let (_, parent_height) = dimensions(&value["parentRenderElement"])?;
    let remaining = parent_height - height;
    (remaining.is_finite() && remaining > 0.05).then_some(remaining)
}

fn flex_rows(layout: &Value) -> Vec<(String, String)> {
    let flex_properties = |node: &Value| {
        let mut rows = Vec::new();
        if let Some(factor) = node["flexFactor"].as_u64() {
            rows.push(format!("flex: {factor}"));
        }
        if let Some(fit) = node["flexFit"].as_str() {
            rows.push(format!("fit: {fit}"));
        }
        if let Some((width, height)) = dimensions(node) {
            rows.push(format!("{width} × {height}"));
        }
        rows.join("  ")
    };
    if layout["flexFactor"].is_number() {
        return vec![("Flex parent data".to_string(), flex_properties(layout))];
    }
    layout["children"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|child| child["flexFactor"].is_number())
        .map(|child| {
            let name = child["description"].as_str().unwrap_or("Widget").to_owned();
            (name, flex_properties(child))
        })
        .collect()
}

fn property_rows(value: &Value) -> Vec<(String, String, bool)> {
    let mut rows: Vec<_> = value["properties"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|property| {
            let name = property["name"].as_str()?;
            let description = property["description"].as_str()?;
            if name.is_empty() || property["level"] == "hidden" {
                return None;
            }
            Some((
                name.to_owned(),
                description.to_owned(),
                property["level"] == "fine",
            ))
        })
        .collect();
    // Flutter may report dependencies and state after the default arguments.
    // Keep the VM order within each group and show the live values first.
    rows.sort_by_key(|(_, _, is_default)| *is_default);
    rows
}

fn property_row(
    index: usize,
    name: String,
    value: String,
    is_default: bool,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    stack((
        label(move || name.clone()).style(move |s| {
            s.font_size(12.0)
                .width_pct(34.0)
                .min_width(70.0)
                .text_ellipsis()
                .selectable(true)
                .color(property_caption_color(&config.get()))
                .translate_y(Px(if is_default { 1.0 } else { 2.0 }))
        }),
        label(|| "default").style(move |s| {
            let c = config.get();
            let tint = c
                .color(SparrowColor::PANEL_BACKGROUND)
                .discard_alpha()
                .relative_luminance()
                < 0.35;
            let foreground = c.color(SparrowColor::PANEL_FOREGROUND);
            s.font_size(10.0)
                .font_family(DIAGNOSTIC_FONT.to_string())
                .height(17.0)
                .translate_x(Px(1.0))
                .translate_y(Px(1.0))
                .items_center()
                .padding_horiz(6.0)
                .margin_right(8.0)
                .border_radius(8.5)
                .selectable(false)
                .background(if tint {
                    Color::from_rgb8(191, 198, 220)
                } else {
                    foreground
                })
                .color(c.color(SparrowColor::PANEL_BACKGROUND))
                .apply_if(!is_default, |s| s.hide())
        }),
        label(move || value.clone()).style(move |s| {
            s.font_size(12.0)
                .font_family(DIAGNOSTIC_FONT.to_string())
                .line_height(4.0 / 3.0)
                .translate_x(Px(1.0))
                .translate_y(Px(if is_default { 2.0 } else { 1.0 }))
                .min_width(0.0)
                .flex_basis(0.0)
                .flex_grow(1.0_f32)
                .selectable(true)
        }),
    ))
    .style(move |s| {
        let c = config.get();
        s.padding_horiz(6.0)
            .padding_vert(5.5)
            .min_height(29.0)
            .items_center()
            .width_full()
            .border_bottom(1.0)
            .border_color(
                c.color(SparrowColor::SPARROW_BORDER)
                    .lerp_rect(c.color(SparrowColor::PANEL_FOREGROUND), 0.25),
            )
            .apply_if(index.is_multiple_of(2), |s| {
                s.background(
                    c.color(SparrowColor::PANEL_BACKGROUND)
                        .lerp_rect(Color::WHITE, 0.06),
                )
            })
    })
}

#[cfg(test)]
mod tests {
    use super::property_rows;
    use serde_json::json;

    #[test]
    fn shows_dependencies_and_state_before_default_widget_arguments() {
        let details = json!({ "properties": [
            { "name": "data", "description": r#""hello""# },
            { "name": "textAlign", "description": "null", "level": "fine" },
            { "name": "dependencies", "description": "[DefaultTextStyle]" },
            { "name": "state", "description": "LiveState#42" },
            { "name": "overflow", "description": "null", "level": "fine" },
            { "name": "depth", "description": "152", "level": "hidden" }
        ]});
        let rows = property_rows(&details);
        assert_eq!(
            rows.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
            ["data", "dependencies", "state", "textAlign", "overflow"]
        );
        assert_eq!(rows[1].1, "[DefaultTextStyle]");
        assert_eq!(rows[2].1, "LiveState#42");
        assert!(rows[3].2);
    }
}
