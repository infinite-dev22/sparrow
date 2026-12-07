//! Virtualized widget hierarchy and property pane layout.

use floem::prelude::SignalWith;
use std::{ops::Range, sync::Arc};

use floem::{
    IntoView, View,
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate},
    style::CursorStyle,
    views::{Decorators, VirtualVector, empty, label, stack, svg, virtual_stack},
};

use super::properties::property_inspector_view;
use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    dart::vm_service::{FlutterInspectorData, InspectorNodeData, InspectorState},
    widgets::{TextField, clickable_icon, m3_from_config, sparrow_scroll},
};

pub(super) fn tree_and_properties_view(
    data: &FlutterInspectorData,
    config: ReadSignal<Arc<SparrowConfig>>,
    ui_line_height: floem::reactive::Memo<f64>,
) -> impl View + use<> {
    let root = data.root;
    let selected_node = data.selected_node;
    let state = data.state.read_only();
    let filter = RwSignal::new(String::new());
    let search = TextField::new(filter)
        .colors(move || m3_from_config(config))
        .placeholder("Filter widgets")
        .leading_icon(svg(move || config.get().ui_svg(SparrowIcons::SEARCH)))
        .into_view();

    let expand_root = root;
    let expand = clickable_icon(
        || SparrowIcons::FOLD_OPEN,
        move || set_expanded(expand_root.get_untracked(), true),
        || false,
        move || expand_root.get().is_none() || !filter.get().trim().is_empty(),
        || "Expand all widgets",
        config,
    );
    let collapse_root = root;
    let collapse = clickable_icon(
        || SparrowIcons::FOLD_CLOSE,
        move || set_expanded(collapse_root.get_untracked(), false),
        || false,
        move || collapse_root.get().is_none() || !filter.get().trim().is_empty(),
        || "Collapse all widgets",
        config,
    );
    let refresh_client = data.client.clone();
    let refresh = clickable_icon(
        || SparrowIcons::LOGCAT_REFRESH,
        move || refresh_client.refresh_widget_tree(),
        || false,
        move || state.get() != InspectorState::Connected,
        || "Refresh widget tree",
        config,
    );
    let toolbar = stack((
        floem::views::container(search)
            .style(|s| s.flex_grow(1.0_f32).min_width(0.0)),
        expand,
        collapse,
        refresh,
    ))
    .style(|s| s.width_full().items_center().gap(4.0).padding_horiz(8.0));

    let count_root = root;
    let count_filter = filter;
    let tree_header = stack((
        label(|| "Widget Tree".to_string())
            .style(|s| s.font_size(12.0).font_bold().selectable(false)),
        empty().style(|s| s.flex_grow(1.0_f32)),
        label(move || {
            format!(
                "{} widgets",
                TreeList::new(count_root.get(), &count_filter.get())
                    .rows
                    .len()
            )
        })
        .style(move |s| {
            s.font_size(10.0)
                .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
                .selectable(false)
        }),
    ))
    .style(move |s| {
        s.width_full()
            .height(26.0)
            .items_center()
            .gap(6.0)
            .padding_horiz(10.0)
            .border_bottom(1.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    });

    let tree = sparrow_scroll(
        virtual_stack(
            move || TreeList::new(root.get(), &filter.get()),
            move |(i, _, node)| (*i, node.get_untracked().node.value_id.clone()),
            move |(_, depth, node)| {
                inspector_row(depth, node, selected_node, config)
            },
        )
        .item_size_fixed(move || ui_line_height.get())
        .style(|s| s.absolute().flex_col().min_width_full()),
    )
    .style(|s| s.size_pct(100.0, 100.0));
    let empty_root = root;
    let empty_filter = filter;
    let empty_state = floem::views::container(label(move || {
        empty_message(empty_root.get(), &empty_filter.get(), state.get())
            .unwrap_or_default()
    }))
    .style(move |s| {
        let visible =
            empty_message(empty_root.get(), &empty_filter.get(), state.get())
                .is_some();
        s.absolute()
            .inset(0.0)
            .items_center()
            .justify_center()
            .padding(16.0)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            .apply_if(!visible, |s| s.hide())
    });
    let tree_content = stack((tree, empty_state)).style(|s| {
        s.flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(0.0)
            .width_full()
    });
    let tree_section = stack((tree_header, toolbar, tree_content)).style(move |s| {
        s.flex_col()
            .flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(120.0)
            .width_full()
            .border_bottom(1.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    });

    stack((
        tree_section,
        property_inspector_view(selected_node, config, ui_line_height),
    ))
    .style(|s| s.flex_col().size_pct(100.0, 100.0))
}

fn inspector_row(
    depth: usize,
    node: RwSignal<InspectorNodeData>,
    selected_node: RwSignal<Option<RwSignal<InspectorNodeData>>>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let (type_name, description, has_children, open) = node.with_untracked(|n| {
        (
            n.node.type_name.clone(),
            short_description(&n.node.description),
            !n.children.is_empty(),
            n.open,
        )
    });
    let indent = (depth as f32) * 10.0;
    let node_copy = node;

    let is_selected = move || {
        selected_node.with(|sel| sel.map(|s| s == node_copy).unwrap_or(false))
    };

    stack((
        chevron(open, has_children, config)
            .style(move |s| s.margin_left(indent).margin_right(2.0)),
        svg(move || config.get().ui_svg(SparrowIcons::TYPE_HIERARCHY)).style(
            move |s| {
                let c = config.get();
                let size = c.ui.icon_size() as f32;
                s.size(size, size)
                    .margin_right(6.0)
                    .color(c.color(SparrowColor::SPARROW_ICON_ACTIVE))
            },
        ),
        label(move || description.clone()).style(|s| {
            s.selectable(false)
                .min_width(0.0)
                .flex_basis(0.0)
                .flex_grow(1.0f32)
                .text_ellipsis()
        }),
        label(move || type_name.clone()).style(move |s| {
            s.color(config.get().color(SparrowColor::EDITOR_DIM))
                .margin_right(10.0)
                .selectable(false)
                .text_ellipsis()
        }),
    ))
    .on_click_stop(move |_| {
        selected_node.set(Some(node_copy));
    })
    .style(move |s| {
        let c = config.get();
        s.padding_left(10.0)
            .items_center()
            .width_pct(100.0)
            .cursor(CursorStyle::Pointer)
            .apply_if(is_selected(), |s| {
                s.background(c.color(SparrowColor::PANEL_CURRENT_BACKGROUND))
            })
            .hover(|s| s.background(c.color(SparrowColor::PANEL_HOVERED_BACKGROUND)))
    })
}

fn chevron(
    open: RwSignal<bool>,
    has_children: bool,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    if has_children {
        clickable_icon(
            move || {
                if open.get() {
                    SparrowIcons::ITEM_OPENED
                } else {
                    SparrowIcons::ITEM_CLOSED
                }
            },
            move || open.update(|o| *o = !*o),
            || false,
            || false,
            || "",
            config,
        )
        .style(|s| s.size(16.0, 16.0).padding(0.0))
        .into_any()
    } else {
        empty().style(|s| s.size(16.0, 16.0)).into_any()
    }
}

fn short_description(s: &str) -> String {
    let first_line = s.lines().next().unwrap_or(s);
    if first_line.chars().count() > 120 {
        let mut truncated: String = first_line.chars().take(117).collect();
        truncated.push_str("...");
        truncated
    } else {
        first_line.to_string()
    }
}

struct TreeList {
    rows: Vec<(usize, RwSignal<InspectorNodeData>)>,
}

impl TreeList {
    fn new(root: Option<RwSignal<InspectorNodeData>>, filter: &str) -> Self {
        let mut rows = Vec::new();
        let filter = filter.trim().to_lowercase();
        if let Some(root) = root {
            if filter.is_empty() {
                flatten_node(&root, 0, &mut rows);
            } else {
                collect_matches(root, 0, &filter, &mut rows);
            }
        }
        Self { rows }
    }
}

fn collect_matches(
    node: RwSignal<InspectorNodeData>,
    depth: usize,
    filter: &str,
    out: &mut Vec<(usize, RwSignal<InspectorNodeData>)>,
) -> bool {
    let data = node.get();
    let mut matching_children = Vec::new();
    for child in &data.children {
        collect_matches(*child, depth + 1, filter, &mut matching_children);
    }
    let matches = data.node.description.to_lowercase().contains(filter)
        || data.node.type_name.to_lowercase().contains(filter);
    if matches || !matching_children.is_empty() {
        out.push((depth, node));
        out.extend(matching_children);
        true
    } else {
        false
    }
}

fn set_expanded(root: Option<RwSignal<InspectorNodeData>>, expanded: bool) {
    if let Some(root) = root {
        set_node_expanded(root, expanded);
    }
}

fn set_node_expanded(node: RwSignal<InspectorNodeData>, expanded: bool) {
    let data = node.get_untracked();
    data.open.set(expanded);
    for child in data.children {
        set_node_expanded(child, expanded);
    }
}

fn empty_message(
    root: Option<RwSignal<InspectorNodeData>>,
    filter: &str,
    state: InspectorState,
) -> Option<String> {
    let Some(_) = root else {
        return Some(match state {
            InspectorState::Connecting => "Connecting to the Flutter app…".into(),
            InspectorState::Connected => "Waiting for the widget tree…".into(),
            InspectorState::Disconnected => {
                "Start a Flutter run to inspect its live widget tree".into()
            }
        });
    };
    if !filter.trim().is_empty() && TreeList::new(root, filter).rows.is_empty() {
        return Some(format!("No widgets match ‘{}’", filter.trim()));
    }
    None
}

fn flatten_node(
    node: &RwSignal<InspectorNodeData>,
    depth: usize,
    out: &mut Vec<(usize, RwSignal<InspectorNodeData>)>,
) {
    out.push((depth, *node));
    let n = node.get();
    if n.open.get() {
        for child in &n.children {
            flatten_node(child, depth + 1, out);
        }
    }
}

impl VirtualVector<(usize, usize, RwSignal<InspectorNodeData>)> for TreeList {
    fn total_len(&self) -> usize {
        self.rows.len()
    }

    fn slice(
        &mut self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (usize, usize, RwSignal<InspectorNodeData>)> {
        let start = range.start;
        self.rows
            .iter()
            .skip(start)
            .take(range.len())
            .enumerate()
            .map(|(i, (depth, node))| (i + start, *depth, *node))
            .collect::<Vec<_>>()
            .into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(
        cx: floem::reactive::Scope,
        description: &str,
        type_name: &str,
        children: Vec<RwSignal<InspectorNodeData>>,
    ) -> RwSignal<InspectorNodeData> {
        let child_nodes = children
            .iter()
            .map(|child| child.get_untracked().node.clone())
            .collect();
        cx.create_rw_signal(InspectorNodeData {
            node: crate::dart::vm_service::InspectorNode {
                description: description.into(),
                type_name: type_name.into(),
                value_id: description.into(),
                properties: Vec::new(),
                children: child_nodes,
            },
            open: cx.create_rw_signal(true),
            children,
        })
    }

    fn names(rows: &[(usize, RwSignal<InspectorNodeData>)]) -> Vec<String> {
        rows.iter()
            .map(|(_, node)| node.get_untracked().node.description.clone())
            .collect()
    }

    #[test]
    fn filtering_includes_matches_and_ancestors_even_when_collapsed() {
        let cx = floem::reactive::Scope::new();
        let text = node(cx, "Text('hello')", "Text", vec![]);
        let scaffold = node(cx, "Scaffold", "Scaffold", vec![text]);
        let sibling = node(cx, "AppBar", "AppBar", vec![]);
        let root = node(cx, "MaterialApp", "MaterialApp", vec![scaffold, sibling]);
        root.get_untracked().open.set(false);

        assert_eq!(names(&TreeList::new(Some(root), "").rows), ["MaterialApp"]);
        let filtered = TreeList::new(Some(root), "TEXT").rows;
        assert_eq!(
            names(&filtered),
            ["MaterialApp", "Scaffold", "Text('hello')"]
        );
        assert_eq!(
            filtered.iter().map(|(depth, _)| *depth).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    #[test]
    fn empty_state_explains_a_filter_miss() {
        let cx = floem::reactive::Scope::new();
        let root = node(cx, "MaterialApp", "MaterialApp", vec![]);

        assert_eq!(
            empty_message(Some(root), "missing", InspectorState::Connected),
            Some("No widgets match ‘missing’".into())
        );
    }
}
