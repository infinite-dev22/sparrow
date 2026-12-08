//! Widget-tree panel: hierarchical view of every widget instantiation in the
//! active Dart file.

use std::{ops::Range, path::PathBuf, rc::Rc, sync::Arc};

use floem::{
    IntoView, View,
    peniko::Color,
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate, SignalWith},
    style::CursorStyle,
    views::{Decorators, VirtualVector, empty, label, stack, svg, virtual_stack},
};

use super::position::PanelPosition;
use crate::widgets::{TextField, clickable_icon, m3_from_config, sparrow_scroll};
use crate::{
    command::InternalCommand,
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    editor::location::{EditorLocation, EditorPosition},
    widget_kind::WidgetKind,
    widget_tree::WidgetNodeData,
    window_tab::WindowTabData,
};

pub fn widget_tree_panel(
    window_tab_data: Rc<WindowTabData>,
    _position: PanelPosition,
) -> impl View {
    let data = window_tab_data.widget_tree.clone();
    let config = window_tab_data.common.config;
    let ui_line_height = window_tab_data.common.ui_line_height;
    let internal_command = window_tab_data.common.internal_command;
    let roots = data.roots;
    let source_path = data.source_path.read_only();
    let filter = RwSignal::new(String::new());
    let selected = RwSignal::new(None::<(PathBuf, usize)>);

    let header = super::chrome::header(
        window_tab_data.clone(),
        super::kind::PanelKind::WidgetTree,
        super::kind::PanelKind::WidgetTree.title(),
        empty(),
    );
    let search = TextField::new(filter)
        .colors(move || m3_from_config(config))
        .placeholder("Filter widgets")
        .leading_icon(svg(move || config.get().ui_svg(SparrowIcons::SEARCH)))
        .into_view();
    let expand_roots = roots;
    let expand = clickable_icon(
        || SparrowIcons::FOLD_OPEN,
        move || set_expanded(&expand_roots.get_untracked(), true),
        || false,
        move || expand_roots.get().is_empty() || !filter.get().trim().is_empty(),
        || "Expand all widgets",
        config,
    );
    let collapse_roots = roots;
    let collapse = clickable_icon(
        || SparrowIcons::FOLD_CLOSE,
        move || set_expanded(&collapse_roots.get_untracked(), false),
        || false,
        move || collapse_roots.get().is_empty() || !filter.get().trim().is_empty(),
        || "Collapse all widgets",
        config,
    );
    let controls = stack((
        floem::views::container(search)
            .style(|s| s.flex_grow(1.0_f32).min_width(0.0)),
        expand,
        collapse,
    ))
    .style(|s| s.width_full().items_center().gap(4.0).padding(8.0));

    let status_path = source_path;
    let status_roots = roots;
    let status_filter = filter;
    let status = stack((
        label(move || {
            status_path
                .get()
                .and_then(|path| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| "No Dart file".to_string())
        })
        .style(|s| s.min_width(0.0).text_ellipsis()),
        empty().style(|s| s.flex_grow(1.0_f32)),
        label(move || {
            format!(
                "{} widgets",
                WidgetList::new(status_roots.get(), &status_filter.get())
                    .rows
                    .len()
            )
        }),
    ))
    .style(move |s| {
        s.width_full()
            .height(22.0)
            .padding_horiz(10.0)
            .items_center()
            .gap(6.0)
            .font_size(11.0)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
    });

    let content = sparrow_scroll(
        virtual_stack(
            move || WidgetList::new(roots.get(), &filter.get()),
            move |(i, _, node)| (*i, node.get_untracked().info.class_name.clone()),
            move |(_, depth, node)| {
                widget_row(
                    depth,
                    node,
                    config,
                    internal_command,
                    source_path,
                    selected,
                    !filter.get_untracked().trim().is_empty(),
                )
            },
        )
        .item_size_fixed(move || ui_line_height.get())
        .style(|s| s.absolute().flex_col().width_full()),
    )
    .style(|s| {
        s.flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(0.0)
            .width_full()
    });
    let empty_roots = roots;
    let empty_filter = filter;
    let empty_source_path = source_path;
    let empty_state = floem::views::container(label(move || {
        empty_message(
            &empty_roots.get(),
            &empty_filter.get(),
            empty_source_path.get().is_some(),
        )
        .unwrap_or_default()
    }))
    .style(move |s| {
        let visible = empty_message(
            &empty_roots.get(),
            &empty_filter.get(),
            empty_source_path.get().is_some(),
        )
        .is_some();
        s.absolute()
            .inset(0.0)
            .items_center()
            .justify_center()
            .padding(16.0)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            .apply_if(!visible, |s| s.hide())
    });
    let content = stack((content, empty_state)).style(|s| {
        s.flex_grow(1.0_f32)
            .flex_basis(0.0)
            .min_height(0.0)
            .width_full()
    });
    stack((header, controls, status, content))
        .style(|s| s.flex_col().size_full())
        .debug_name("Flutter Outline Panel")
}

fn widget_row(
    depth: usize,
    node: RwSignal<WidgetNodeData>,
    config: ReadSignal<Arc<SparrowConfig>>,
    internal_command: crate::listener::Listener<InternalCommand>,
    source_path: ReadSignal<Option<PathBuf>>,
    selected: RwSignal<Option<(PathBuf, usize)>>,
    filtering: bool,
) -> impl View {
    let (kind, class_name, has_children, jump_target, open) =
        node.with_untracked(|n| {
            (
                n.info.kind(),
                n.info.class_name.clone(),
                !n.children.is_empty(),
                n.info.instantiation_range.or(n.info.source_range),
                n.open,
            )
        });
    let indent = (depth as f32) * 12.0;
    let kind_label = kind.label();

    stack((
        chevron(open, has_children && !filtering, config)
            .style(move |s| s.margin_left(indent).margin_right(3.0)),
        svg(move || config.get().ui_svg(kind.icon())).style(move |s| {
            let c = config.get();
            let size = (c.ui.icon_size() as f32).max(14.0);
            let tint = widget_kind_tint(
                kind,
                c.color(SparrowColor::PANEL_BACKGROUND),
                c.color(SparrowColor::SPARROW_ICON_ACTIVE),
            );
            s.size(size, size)
                .margin_right(6.0)
                .flex_shrink(0.0_f32)
                .color(tint)
        }),
        label(move || class_name.clone()).style(move |s| {
            let c = config.get();
            s.selectable(false)
                .flex_grow(1.0_f32)
                .min_width(0.0)
                .text_ellipsis()
                .color(if widget_row_selected(source_path, selected, jump_target) {
                    c.color(SparrowColor::PANEL_CURRENT_FOREGROUND)
                } else {
                    c.color(SparrowColor::PANEL_FOREGROUND)
                })
        }),
        label(move || kind_label).style(move |s| {
            let c = config.get();
            s.color(c.color(SparrowColor::PANEL_FOREGROUND_DIM))
                .font_size(10.0)
                .margin_right(8.0)
                .selectable(false)
        }),
    ))
    .on_click_stop(move |_| {
        if let (Some((start, _)), Some(path)) =
            (jump_target, source_path.get_untracked())
        {
            selected.set(Some((path.clone(), start)));
            internal_command.send(InternalCommand::JumpToLocation {
                location: EditorLocation {
                    path,
                    position: Some(EditorPosition::Offset(start)),
                    scroll_offset: None,
                    ignore_unconfirmed: false,
                    same_editor_tab: false,
                },
            });
        }
    })
    .style(move |s| {
        let selected_row = widget_row_selected(source_path, selected, jump_target);
        s.padding_left(6.0)
            .items_center()
            .width_pct(100.0)
            .border_radius(4.0)
            .cursor(CursorStyle::Pointer)
            .apply_if(selected_row, |s| {
                s.background(
                    config.get().color(SparrowColor::PANEL_CURRENT_BACKGROUND),
                )
            })
            .hover(|s| {
                s.background(
                    config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                )
            })
    })
}

fn widget_kind_tint(kind: WidgetKind, background: Color, fallback: Color) -> Color {
    let surface = background.to_rgba8();
    let luminance = (299 * u32::from(surface.r)
        + 587 * u32::from(surface.g)
        + 114 * u32::from(surface.b))
        / 1000;
    let dark_surface = luminance < 128;
    let (dark, light) = match kind.category() {
        "lifecycle" => ((165, 180, 252), (79, 70, 229)),
        "layout" => ((125, 211, 252), (2, 132, 199)),
        "content" => ((252, 211, 77), (180, 83, 9)),
        "input" => ((253, 186, 116), (194, 65, 12)),
        "navigation" => ((196, 181, 253), (124, 58, 237)),
        "design-system" => ((249, 168, 212), (190, 24, 93)),
        "animation" => ((232, 121, 249), (162, 28, 175)),
        "interaction" => ((110, 231, 183), (4, 120, 87)),
        "painting" => ((253, 164, 175), (190, 18, 60)),
        "async" => ((94, 234, 212), (15, 118, 110)),
        "state" => ((134, 239, 172), (21, 128, 61)),
        _ => return fallback,
    };
    let (red, green, blue) = if dark_surface { dark } else { light };
    Color::from_rgb8(red, green, blue)
}

fn widget_row_selected(
    source_path: ReadSignal<Option<PathBuf>>,
    selected: RwSignal<Option<(PathBuf, usize)>>,
    jump_target: Option<(usize, usize)>,
) -> bool {
    let Some((start, _)) = jump_target else {
        return false;
    };
    source_path
        .get()
        .is_some_and(|path| selected.get() == Some((path, start)))
}

/// Chevron that toggles a node's `open` signal. For leaves, renders an
/// invisible 16×16 spacer so text stays aligned with siblings.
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

fn set_expanded(nodes: &[RwSignal<WidgetNodeData>], expanded: bool) {
    for node in nodes {
        let children = node.with_untracked(|node| node.children.clone());
        node.with_untracked(|node| node.open.set(expanded));
        set_expanded(&children, expanded);
    }
}

fn empty_message(
    roots: &[RwSignal<WidgetNodeData>],
    filter: &str,
    has_source: bool,
) -> Option<String> {
    if !has_source {
        return Some("Open a Dart file to browse its Flutter widgets".to_string());
    }
    if roots.is_empty() {
        return Some("No Flutter widgets found in this Dart file".to_string());
    }
    if WidgetList::new(roots.to_vec(), filter).rows.is_empty() {
        return Some(format!("No widgets match ‘{}’", filter.trim()));
    }
    None
}

/// Flattened-view vector for `virtual_stack`.
struct WidgetList {
    rows: Vec<(usize, RwSignal<WidgetNodeData>)>,
}

impl WidgetList {
    fn new(roots: Vec<RwSignal<WidgetNodeData>>, filter: &str) -> Self {
        let mut rows = Vec::new();
        let filter = filter.trim().to_lowercase();
        if filter.is_empty() {
            flatten(&roots, 0, &mut rows);
        } else {
            collect_matches(&roots, 0, &filter, &mut rows);
        }
        Self { rows }
    }
}

fn collect_matches(
    nodes: &[RwSignal<WidgetNodeData>],
    depth: usize,
    filter: &str,
    rows: &mut Vec<(usize, RwSignal<WidgetNodeData>)>,
) {
    for node in nodes {
        let data = node.get();
        let mut matching_children = Vec::new();
        collect_matches(&data.children, depth + 1, filter, &mut matching_children);
        let matches = data.info.class_name.to_lowercase().contains(filter)
            || data.info.kind().label().to_lowercase().contains(filter);
        if matches || !matching_children.is_empty() {
            rows.push((depth, *node));
            rows.extend(matching_children);
        }
    }
}

fn flatten(
    nodes: &[RwSignal<WidgetNodeData>],
    depth: usize,
    out: &mut Vec<(usize, RwSignal<WidgetNodeData>)>,
) {
    for node in nodes {
        out.push((depth, *node));
        // `.get()` (not `_untracked`) so collapsing/expanding a node rebuilds
        // the list.
        let n = node.get();
        if n.open.get() {
            flatten(&n.children, depth + 1, out);
        }
    }
}

impl VirtualVector<(usize, usize, RwSignal<WidgetNodeData>)> for WidgetList {
    fn total_len(&self) -> usize {
        self.rows.len()
    }

    fn slice(
        &mut self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (usize, usize, RwSignal<WidgetNodeData>)> {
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

    fn widget(name: &str, depth: usize) -> crate::widget_kind::FlutterWidgetInfo {
        crate::widget_kind::FlutterWidgetInfo {
            class_name: name.into(),
            depth,
            ..Default::default()
        }
    }

    fn node(
        scope: floem::reactive::Scope,
        name: &str,
        children: Vec<RwSignal<WidgetNodeData>>,
    ) -> RwSignal<WidgetNodeData> {
        scope.create_rw_signal(WidgetNodeData {
            info: widget(name, 0),
            open: scope.create_rw_signal(true),
            children,
        })
    }

    fn names(rows: &[(usize, RwSignal<WidgetNodeData>)]) -> Vec<String> {
        rows.iter()
            .map(|(_, node)| node.get_untracked().info.class_name.clone())
            .collect()
    }

    #[test]
    fn widget_without_jump_target_is_not_selected() {
        let scope = floem::reactive::Scope::new();
        let source_path = scope
            .create_rw_signal(Some(PathBuf::from("main.dart")))
            .read_only();
        let selected = scope.create_rw_signal(None::<(PathBuf, usize)>);

        assert!(!widget_row_selected(source_path, selected, None));
    }

    #[test]
    fn widget_kind_accents_are_distinct_and_adapt_to_the_theme() {
        let fallback = Color::from_rgb8(180, 180, 180);
        let dark_surface = Color::from_rgb8(30, 30, 30);
        let light_surface = Color::from_rgb8(245, 245, 245);

        assert_ne!(
            widget_kind_tint(WidgetKind::Layout, dark_surface, fallback),
            widget_kind_tint(WidgetKind::Button, dark_surface, fallback),
        );
        assert_ne!(
            widget_kind_tint(WidgetKind::Layout, dark_surface, fallback),
            widget_kind_tint(WidgetKind::Layout, light_surface, fallback),
        );
        assert_eq!(
            widget_kind_tint(WidgetKind::Other, dark_surface, fallback),
            fallback,
        );
    }

    #[test]
    fn filtering_keeps_matching_widgets_and_their_ancestors() {
        let scope = floem::reactive::Scope::new();
        let text = node(scope, "Text", vec![]);
        let scaffold = node(scope, "Scaffold", vec![text]);
        let app_bar = node(scope, "AppBar", vec![]);
        let roots = vec![node(scope, "MaterialApp", vec![scaffold, app_bar])];

        let rows = WidgetList::new(roots, "TEXT").rows;

        assert_eq!(names(&rows), ["MaterialApp", "Scaffold", "Text"]);
        assert_eq!(
            rows.iter().map(|(depth, _)| *depth).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    #[test]
    fn filtering_finds_collapsed_descendants() {
        let scope = floem::reactive::Scope::new();
        let text = node(scope, "Text", vec![]);
        let scaffold = node(scope, "Scaffold", vec![text]);
        let roots = vec![node(scope, "MaterialApp", vec![scaffold])];
        roots[0].get_untracked().open.set(false);

        assert_eq!(
            names(&WidgetList::new(roots.clone(), "").rows),
            ["MaterialApp"]
        );
        assert_eq!(
            names(&WidgetList::new(roots, "text").rows),
            ["MaterialApp", "Scaffold", "Text"]
        );
    }
}
