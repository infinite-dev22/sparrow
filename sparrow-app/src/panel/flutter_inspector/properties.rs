//! Inspector property values for the selected widget.

use floem::prelude::SignalWith;
use std::{ops::Range, sync::Arc};

use floem::{
    View,
    reactive::{ReadSignal, RwSignal, SignalGet},
    views::{Decorators, VirtualVector, empty, label, stack, virtual_stack},
};

use crate::widgets::sparrow_scroll;
use crate::{
    config::{SparrowConfig, color::SparrowColor},
    dart::vm_service::InspectorNodeData,
};

pub(super) fn property_inspector_view(
    selected_node: RwSignal<Option<RwSignal<InspectorNodeData>>>,
    config: ReadSignal<Arc<SparrowConfig>>,
    ui_line_height: floem::reactive::Memo<f64>,
) -> impl View {
    let heading = stack((
        label(|| "Widget Properties".to_string()).style(move |s| {
            let c = config.get();
            s.font_size(12.0)
                .font_bold()
                .color(c.color(SparrowColor::EDITOR_FOREGROUND))
                .selectable(false)
        }),
        empty().style(|s| s.flex_grow(1.0_f32)),
        label(move || {
            selected_node.with(|selected| {
                selected
                    .map(|node| node.with(|data| data.node.type_name.clone()))
                    .unwrap_or_default()
            })
        })
        .style(move |s| {
            s.font_size(10.0)
                .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
                .text_ellipsis()
                .selectable(false)
        }),
    ))
    .style(move |s| {
        s.width_full()
            .height(28.0)
            .items_center()
            .gap(6.0)
            .padding_horiz(10.0)
            .border_bottom(1.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    });

    let selected_description = label(move || {
        selected_node.with(|selected| {
            selected
                .map(|node| node.with(|data| data.node.description.clone()))
                .unwrap_or_default()
        })
    })
    .style(move |s| {
        s.width_full()
            .height(22.0)
            .padding_horiz(10.0)
            .items_center()
            .font_size(10.0)
            .color(config.get().color(SparrowColor::EDITOR_DIM))
            .text_ellipsis()
            .selectable(false)
    });

    let properties = sparrow_scroll(
        virtual_stack(
            move || {
                let props = selected_node.with(|sel| {
                    if let Some(node) = sel {
                        node.with(|data| data.node.properties.clone())
                    } else {
                        Vec::new()
                    }
                });
                PropertyList::new(props)
            },
            move |(i, (key, _))| (*i, key.clone()),
            move |(index, (name, value))| property_row(index, name, value, config),
        )
        .item_size_fixed(move || ui_line_height.get())
        .style(|s| s.flex_col().min_width_full()),
    )
    .style(|s| s.size_pct(100.0, 100.0));
    let empty_state = floem::views::container(label(move || {
        property_empty_message(selected_node).unwrap_or_default()
    }))
    .style(move |s| {
        let visible = property_empty_message(selected_node).is_some();
        s.absolute()
            .inset(0.0)
            .items_center()
            .justify_center()
            .padding(16.0)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            .apply_if(!visible, |s| s.hide())
    });
    let content = stack((properties, empty_state)).style(|s| {
        s.flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(0.0)
            .width_full()
    });

    stack((heading, selected_description, content)).style(move |s| {
        let c = config.get();
        s.flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(120.0)
            .flex_col()
            .width_pct(100.0)
            .background(c.color(SparrowColor::SPARROW_WINDOW_BACKGROUND))
    })
}

fn property_row(
    index: usize,
    name: String,
    value: String,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    stack((
        label(move || name.clone()).style(move |s| {
            let c = config.get();
            s.font_size(11.0)
                .font_bold()
                .color(c.color(SparrowColor::EDITOR_FOREGROUND))
                .width(130.0)
                .min_width(80.0)
                .text_ellipsis()
                .selectable(true)
        }),
        label(move || value.clone()).style(move |s| {
            let c = config.get();
            s.font_size(11.0)
                .color(c.color(SparrowColor::EDITOR_FOREGROUND))
                .flex_grow(1.0_f32)
                .text_ellipsis()
                .selectable(true)
        }),
    ))
    .style(move |s| {
        s.padding_horiz(10.0)
            .items_center()
            .width_pct(100.0)
            .apply_if(index % 2 == 1, |s| {
                s.background(
                    config.get().color(SparrowColor::PANEL_CURRENT_BACKGROUND),
                )
            })
            .border_bottom(0.5)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    })
}

fn property_empty_message(
    selected_node: RwSignal<Option<RwSignal<InspectorNodeData>>>,
) -> Option<String> {
    selected_node.with(|selected| {
        let Some(node) = selected else {
            return Some("Select a widget to inspect its properties".into());
        };
        node.with(|data| {
            data.node
                .properties
                .is_empty()
                .then(|| "No properties are available for this widget".into())
        })
    })
}

struct PropertyList {
    items: Vec<(usize, (String, String))>,
}

impl PropertyList {
    fn new(props: Vec<(String, String)>) -> Self {
        Self {
            items: props.into_iter().enumerate().collect(),
        }
    }
}

impl VirtualVector<(usize, (String, String))> for PropertyList {
    fn total_len(&self) -> usize {
        self.items.len()
    }

    fn slice(
        &mut self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (usize, (String, String))> {
        let start = range.start.min(self.items.len());
        let end = range.end.min(self.items.len());
        self.items[start..end].iter().cloned()
    }
}
