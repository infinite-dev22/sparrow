//! Virtualized widget hierarchy and property pane layout.

use floem::prelude::SignalWith;
use std::{cell::Cell, ops::Range, rc::Rc, sync::Arc};

use floem::{
    IntoView, Renderer, View,
    event::{Event, EventListener, EventPropagation},
    kurbo::{BezPath, Line, Stroke},
    peniko::Color,
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate, create_memo},
    style::CursorStyle,
    unit::Px,
    views::{
        Decorators, VirtualVector, canvas, empty, label, scroll, stack,
        stack_from_iter, svg, virtual_stack,
    },
};

use super::{glyphs::widget_glyph, properties::property_inspector_view};
use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    dart::vm_service::{FlutterInspectorData, InspectorNodeData, InspectorState},
    widgets::{TextField, clickable_icon, m3_from_config},
};

pub(super) fn tree_and_properties_view(
    data: &FlutterInspectorData,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View + use<> {
    let root = data.root;
    let inspector = data.clone();
    let state = data.state.read_only();
    let filter = RwSignal::new(String::new());
    let search_visible = RwSignal::new(false);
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
    let refresh_inspector = data.clone();
    let refresh = clickable_icon(
        || SparrowIcons::LOGCAT_REFRESH,
        move || refresh_inspector.refresh(),
        || false,
        move || state.get() != InspectorState::Connected,
        || "Refresh widget tree",
        config,
    );
    let search_row = stack((
        floem::views::container(search)
            .style(|s| s.flex_grow(1.0_f32).min_width(0.0)),
        expand,
        collapse,
    ))
    .style(move |s| {
        s.width_full()
            .items_center()
            .gap(4.0)
            .padding_horiz(8.0)
            .apply_if(!search_visible.get(), |s| s.hide())
    });

    let tree_header = stack((
        label(|| "Widget Tree").style(|s| {
            s.font_size(12.0)
                .font_family(super::super::chrome::PANEL_HEADING_FONT.to_string())
                .font_weight(floem::text::Weight(700))
                .selectable(false)
        }),
        empty().style(|s| s.flex_grow(1.0_f32)),
        clickable_icon(
            || SparrowIcons::SEARCH,
            move || {
                search_visible.update(|visible| *visible = !*visible);
                if !search_visible.get_untracked() {
                    filter.set(String::new());
                }
            },
            move || search_visible.get(),
            || false,
            || "Find a widget",
            config,
        )
        .style(|s| s.size(18.0, 24.0).padding(0.0).translate_y(Px(-1.0))),
        refresh.style(|s| s.size(18.0, 24.0).padding(0.0).translate_y(Px(-1.0))),
    ))
    .style(move |s| {
        s.width_full()
            .height(28.0)
            .flex_shrink(0.0_f32)
            .items_center()
            .padding_left(8.0)
            .padding_right(5.0)
            .border_bottom(1.0)
            .border_color(super::card_border(&config.get()))
    });

    let rows = create_memo(move |_| TreeList::new(root.get(), &filter.get()));
    let viewport_width = RwSignal::new(0.0);
    let tree = scroll(
        virtual_stack(
            move || rows.get(),
            move |(i, guides, node)| (*i, guides.clone(), SignalGet::id(node)),
            move |(_, guides, node)| {
                inspector_row(
                    guides,
                    node,
                    inspector.clone(),
                    config,
                    viewport_width,
                )
            },
        )
        .item_size_fixed(|| 20.0)
        .style(move |s| {
            s.absolute()
                .flex_col()
                .width(rows.with(TreeList::content_width))
                .min_width_full()
        }),
    )
    .scroll_style(move |s| super::scrollbar_style(s, &config.get()))
    .on_resize(move |rect| {
        if viewport_width.get_untracked() != rect.width() {
            viewport_width.set(rect.width());
        }
    })
    .style(|s| s.size_pct(100.0, 100.0).padding_right(3.0));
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
    let split = RwSignal::new(0.474_f32);
    let tree_section =
        stack((tree_header, search_row, tree_content)).style(move |s| {
            super::card_style(s, config)
                .flex_grow(split.get())
                .padding_bottom(2.0)
        });

    stack((
        tree_section,
        split_handle(split, config),
        property_inspector_view(data, config)
            .style(move |s| s.flex_grow(1.0 - split.get())),
    ))
    .style(|s| {
        s.flex_col()
            .flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(0.0)
            .width_full()
            .items_center()
            .gap(4.0)
            .padding_horiz(5.0)
    })
}

fn split_handle(
    split: RwSignal<f32>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let drag = Rc::new(Cell::new(None::<(f64, f32)>));
    let line = empty().style(move |s| {
        s.width(16.0)
            .height(4.0)
            .border_top(1.0)
            .border_bottom(1.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
    });
    let handle = stack((line,));
    let id = handle.id();
    handle
        .on_event(EventListener::PointerDown, {
            let drag = drag.clone();
            move |event| {
                if let Event::PointerDown(pointer) = event
                    && pointer.button.is_primary()
                {
                    drag.set(Some((
                        id.layout_rect().y0 + pointer.pos.y,
                        split.get_untracked(),
                    )));
                    id.request_active();
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            }
        })
        .on_event(EventListener::PointerMove, {
            let drag = drag.clone();
            move |event| {
                if let Event::PointerMove(pointer) = event
                    && let Some((start, initial)) = drag.get()
                    && let Some(size) = id.parent_size()
                    && size.height > 16.0
                {
                    let delta = (id.layout_rect().y0 + pointer.pos.y - start)
                        / (size.height - 16.0);
                    split.set((initial + delta as f32).clamp(0.2, 0.8));
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            }
        })
        .on_event_cont(EventListener::PointerUp, move |_| {
            if drag.take().is_some() {
                id.clear_active();
            }
        })
        .style(|s| {
            s.width_full()
                .height(4.0)
                .flex_shrink(0.0_f32)
                .items_center()
                .justify_center()
                .cursor(CursorStyle::RowResize)
        })
}

fn inspector_row(
    (guides, joins_parent, branch_child): (Vec<bool>, bool, bool),
    node: RwSignal<InspectorNodeData>,
    inspector: FlutterInspectorData,
    config: ReadSignal<Arc<SparrowConfig>>,
    viewport_width: RwSignal<f64>,
) -> impl View {
    let selected_node = inspector.selected_node;
    let open = node.with_untracked(|data| data.open);
    let depth = guides.len();
    let indentation = stack_from_iter(guides.into_iter().enumerate().map(
        move |(index, continues)| {
            let elbow = branch_child && index + 1 == depth;
            let guide_color = move || {
                let config = config.get();
                config
                    .color(SparrowColor::PANEL_FOREGROUND_DIM)
                    .lerp_rect(config.color(SparrowColor::PANEL_FOREGROUND), 0.55)
            };
            stack((
                empty().style(move |s| {
                    s.absolute()
                        .margin_left(18.65)
                        .width(1.35)
                        .height(if continues { 20.0 } else { 10.0 })
                        .background(guide_color())
                        .apply_if(!continues && !elbow, |s| s.hide())
                }),
                empty().style(move |s| {
                    s.absolute()
                        .margin_left(19.0)
                        .margin_top(9.0)
                        .width(20.0)
                        .height(1.35)
                        .background(guide_color())
                        .apply_if(!elbow, |s| s.hide())
                }),
            ))
            .style(|s| s.size(36.0, 20.0).flex_shrink(0.0_f32))
        },
    ));

    stack((
        indentation,
        chevron(open, node, config),
        stack((
            canvas(move |cx, _| {
                let open_chain =
                    open.get() && node.with(|data| data.children.len() == 1);
                let color = config.get().color(SparrowColor::PANEL_FOREGROUND_DIM);
                let stroke = Stroke::new(1.0);
                if joins_parent {
                    cx.stroke(&Line::new((7.5, 0.0), (7.5, 4.0)), color, &stroke);
                }
                if open_chain {
                    cx.stroke(&Line::new((7.5, 16.0), (7.5, 20.0)), color, &stroke);
                }
            })
            .style(|s| s.absolute().inset_left(0.0).width(14.0).height(20.0)),
            widget_glyph(node, config),
            label(move || {
                node.with(|data| {
                    let widget = &data.node;
                    match widget.text_preview.as_deref() {
                        Some(text) if widget.type_name == "Text" => {
                            short_description(&format!(
                                "{}: {:?}",
                                widget.description, text
                            ))
                        }
                        _ => short_description(&widget.description),
                    }
                })
            })
            .style(|s| {
                s.selectable(false)
                    .flex_shrink(0.0_f32)
                    .margin_right(6.0)
                    .translate_y(Px(1.0))
            }),
        ))
        .style(move |s| {
            let c = config.get();
            let background = c.color(SparrowColor::PANEL_BACKGROUND);
            s.items_center()
                .height_full()
                .flex_grow(1.0_f32)
                .margin_right(12.0)
                .apply_if(selected_node.get() == Some(node), |s| {
                    let selection = if background.to_rgba8()
                        == Color::from_rgb8(25, 26, 28).to_rgba8()
                    {
                        Color::from_rgb8(94, 94, 98)
                    } else {
                        background.lerp_rect(Color::WHITE, 0.30)
                    };
                    s.background(selection)
                })
                .hover(|s| {
                    s.apply_if(selected_node.get() != Some(node), |s| {
                        s.background(c.color(SparrowColor::PANEL_HOVERED_BACKGROUND))
                    })
                })
        }),
    ))
    .on_click_stop(move |_| {
        inspector.select_widget(Some(node));
    })
    .style(move |s| {
        s.padding_left(12.0)
            .height(20.0)
            .font_size(12.0)
            .items_center()
            .width(viewport_width.get())
            .cursor(CursorStyle::Pointer)
    })
}

fn chevron(
    open: RwSignal<bool>,
    node: RwSignal<InspectorNodeData>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    canvas(move |cx, _| {
        if node.with(|data| data.children.is_empty()) {
            return;
        }
        let mut path = BezPath::new();
        if open.get() {
            path.move_to((3.0, 7.0));
            path.line_to((6.0, 10.0));
            path.line_to((9.0, 7.0));
        } else {
            path.move_to((4.0, 5.0));
            path.line_to((7.0, 8.0));
            path.line_to((4.0, 11.0));
        }
        cx.stroke(
            &path,
            config.get().color(SparrowColor::PANEL_FOREGROUND),
            &Stroke::new(1.35),
        );
    })
    .on_click_stop(move |_| open.update(|open| *open = !*open))
    .style(|s| s.size(12.0, 16.0))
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

#[derive(Clone, PartialEq)]
struct TreeList {
    rows: Vec<(usize, RwSignal<InspectorNodeData>)>,
    guides: Vec<(Vec<bool>, bool, bool)>,
}

impl TreeList {
    fn content_width(&self) -> f64 {
        // DevTools reserves room for diagnostics after the deepest visible node.
        self.guides
            .iter()
            .map(|(branches, _, _)| branches.len())
            .max()
            .map_or(0.0, |depth| 1200.0 + (depth + 1) as f64 * 36.0 + 10.0)
    }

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
        // At each depth, a following sibling keeps the parent's branch open.
        let mut shallower = Vec::new();
        let mut has_sibling = Vec::with_capacity(rows.len());
        for (depth, _) in rows.iter().rev() {
            while shallower.last().is_some_and(|next| next > depth) {
                shallower.pop();
            }
            let continues = shallower.last() == Some(depth);
            has_sibling.push(continues);
            if !continues {
                shallower.push(*depth);
            }
        }
        let mut ancestors = Vec::new();
        let mut branches: Vec<bool> = Vec::new();
        let mut guides = Vec::with_capacity(rows.len());
        for ((depth, node), continues) in
            rows.iter().zip(has_sibling.into_iter().rev())
        {
            ancestors.truncate(*depth);
            ancestors.push(continues);
            branches.truncate(*depth);
            // Keep a chain of single-child widgets vertically aligned.
            let branch_child = branches.last() == Some(&true);
            let joins_parent = !branches.is_empty() && !branch_child;
            let guides_for_row = ancestors
                .iter()
                .skip(1)
                .zip(&branches)
                .filter_map(|(&continues, &branches)| branches.then_some(continues))
                .take(24)
                .collect();
            guides.push((guides_for_row, joins_parent, branch_child));
            branches.push(node.with(|data| data.children.len() > 1));
        }
        Self { rows, guides }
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

type VisibleRow = (usize, (Vec<bool>, bool, bool), RwSignal<InspectorNodeData>);

impl VirtualVector<VisibleRow> for TreeList {
    fn total_len(&self) -> usize {
        self.rows.len()
    }

    fn slice(&mut self, range: Range<usize>) -> impl Iterator<Item = VisibleRow> {
        let start = range.start;
        self.rows
            .iter()
            .skip(start)
            .take(range.len())
            .enumerate()
            .map(|(i, (_, node))| (i + start, self.guides[i + start].clone(), *node))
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
                source: None,
                text_preview: None,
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
