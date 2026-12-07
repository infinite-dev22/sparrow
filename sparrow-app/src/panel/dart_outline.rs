//! Dart outline panel — hierarchical view of every symbol in the active
//! Dart file (classes, methods, fields, constructors).

use std::{ops::Range, path::PathBuf, rc::Rc, sync::Arc};

use lsp_types::Position;

use super::position::PanelPosition;
use crate::widgets::sparrow_scroll;
use crate::{
    command::InternalCommand,
    config::{color::SparrowColor, icon::SparrowIcons, SparrowConfig},
    editor::location::{EditorLocation, EditorPosition},
    outline::{flatten, OutlineNodeData},
    widgets::{clickable_icon, m3_from_config, TextField},
    window_tab::WindowTabData,
};
use floem::reactive::SignalWith;
use floem::{
    reactive::{ReadSignal, RwSignal, SignalGet, SignalUpdate},
    style::CursorStyle,
    views::{
        container, empty, label, stack, svg, virtual_stack, Decorators,
        VirtualVector,
    },
    IntoView, View,
};

pub fn dart_outline_panel(
    window_tab_data: Rc<WindowTabData>,
    _position: PanelPosition,
) -> impl View {
    let data = window_tab_data.outline.clone();
    let config = window_tab_data.common.config;
    let ui_line_height = window_tab_data.common.ui_line_height;
    let internal_command = window_tab_data.common.internal_command;
    let roots = data.roots;
    let source_path = data.source_path.read_only();
    let filter = RwSignal::new(String::new());
    let selected = RwSignal::new(None::<(PathBuf, Position)>);

    let header = super::chrome::header(
        window_tab_data.clone(),
        super::kind::PanelKind::DartOutline,
        super::kind::PanelKind::DartOutline.title(),
        empty(),
    );

    let search = TextField::new(filter)
        .colors(move || m3_from_config(config))
        .placeholder("Filter symbols")
        .leading_icon(svg(move || config.get().ui_svg(SparrowIcons::SEARCH)))
        .into_view();
    let expand_roots = roots;
    let expand = clickable_icon(
        || SparrowIcons::FOLD_OPEN,
        move || set_expanded(&expand_roots.get_untracked(), true),
        || false,
        move || expand_roots.get().is_empty() || !filter.get().trim().is_empty(),
        || "Expand all symbols",
        config,
    );
    let collapse_roots = roots;
    let collapse = clickable_icon(
        || SparrowIcons::FOLD_CLOSE,
        move || set_expanded(&collapse_roots.get_untracked(), false),
        || false,
        move || collapse_roots.get().is_empty() || !filter.get().trim().is_empty(),
        || "Collapse all symbols",
        config,
    );
    let controls = stack((
        container(search).style(|s| s.flex_grow(1.0_f32).min_width(0.0)),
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
                "{} items",
                OutlineList::new(status_roots.get(), &status_filter.get())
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
            move || OutlineList::new(roots.get(), &filter.get()),
            move |(i, _, node)| (*i, node.get_untracked().symbol.name.clone()),
            move |(_, depth, node)| {
                outline_row(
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
    let empty_state = container(label(move || {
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
        .debug_name("Dart Outline Panel")
}

fn outline_row(
    depth: usize,
    node: RwSignal<OutlineNodeData>,
    config: ReadSignal<Arc<SparrowConfig>>,
    internal_command: crate::listener::Listener<InternalCommand>,
    source_path: ReadSignal<Option<PathBuf>>,
    selected: RwSignal<Option<(PathBuf, Position)>>,
    filtering: bool,
) -> impl View {
    let (kind, name, detail, has_children, jump_pos, open) =
        node.with_untracked(|n| {
            (
                n.symbol.kind,
                n.symbol.name.clone(),
                n.symbol.detail.clone(),
                !n.children.is_empty(),
                n.symbol.selection_range.start,
                n.open,
            )
        });
    let indent = (depth as f32) * 10.0;
    let has_detail = detail.as_ref().map(|d| !d.is_empty()).unwrap_or(false);

    stack((
        chevron(open, has_children && !filtering, config)
            .style(move |s| s.margin_left(indent).margin_right(2.0)),
        svg(move || {
            config
                .get()
                .symbol_svg(&kind)
                .unwrap_or_else(|| config.get().ui_svg(SparrowIcons::FILE))
        })
        .style(move |s| {
            let c = config.get();
            let size = c.ui.icon_size() as f32;
            s.size(size, size).margin_right(6.0).color(
                c.symbol_color(&kind)
                    .unwrap_or_else(|| c.color(SparrowColor::SPARROW_ICON_ACTIVE)),
            )
        }),
        label(move || name.clone())
            .style(|s| s.selectable(false).flex_shrink(0.0_f32)),
        label(move || detail.clone().unwrap_or_default()).style(move |s| {
            s.color(config.get().color(SparrowColor::EDITOR_DIM))
                .margin_left(6.0)
                .margin_right(10.0)
                .selectable(false)
                .text_ellipsis()
                .apply_if(!has_detail, |s| s.hide())
        }),
    ))
    .on_click_stop(move |_| {
        if let Some(path) = source_path.get_untracked() {
            selected.set(Some((path.clone(), jump_pos)));
            internal_command.send(InternalCommand::JumpToLocation {
                location: EditorLocation {
                    path,
                    position: Some(EditorPosition::Position(jump_pos)),
                    scroll_offset: None,
                    ignore_unconfirmed: false,
                    same_editor_tab: false,
                },
            });
        }
    })
    .style(move |s| {
        let selected_row = source_path
            .get()
            .is_some_and(|path| selected.get() == Some((path, jump_pos)));
        s.padding_left(10.0)
            .items_center()
            .width_pct(100.0)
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

fn set_expanded(nodes: &[RwSignal<OutlineNodeData>], expanded: bool) {
    for node in nodes {
        let data = node.get_untracked();
        data.open.set(expanded);
        set_expanded(&data.children, expanded);
    }
}

fn empty_message(
    roots: &[RwSignal<OutlineNodeData>],
    filter: &str,
    has_source: bool,
) -> Option<String> {
    if roots.is_empty() {
        return Some(if has_source {
            "No symbols found in this file".to_string()
        } else {
            "Open a Dart file to browse its structure".to_string()
        });
    }
    if OutlineList::new(roots.to_vec(), filter).rows.is_empty() {
        return Some(format!("No symbols match ‘{}’", filter.trim()));
    }
    None
}

struct OutlineList {
    rows: Vec<(usize, RwSignal<OutlineNodeData>)>,
}

impl OutlineList {
    fn new(roots: Vec<RwSignal<OutlineNodeData>>, filter: &str) -> Self {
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
    nodes: &[RwSignal<OutlineNodeData>],
    depth: usize,
    filter: &str,
    rows: &mut Vec<(usize, RwSignal<OutlineNodeData>)>,
) {
    for node in nodes {
        let data = node.get();
        let mut matching_children = Vec::new();
        collect_matches(&data.children, depth + 1, filter, &mut matching_children);
        let matches = data.symbol.name.to_lowercase().contains(filter)
            || data
                .symbol
                .detail
                .as_deref()
                .is_some_and(|detail| detail.to_lowercase().contains(filter));
        if matches || !matching_children.is_empty() {
            rows.push((depth, *node));
            rows.extend(matching_children);
        }
    }
}

impl VirtualVector<(usize, usize, RwSignal<OutlineNodeData>)> for OutlineList {
    fn total_len(&self) -> usize {
        self.rows.len()
    }

    fn slice(
        &mut self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (usize, usize, RwSignal<OutlineNodeData>)> {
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
    use floem::reactive::{Scope, SignalGet};
    use lsp_types::{DocumentSymbol, Range, SymbolKind};

    fn symbol(
        name: &str,
        kind: SymbolKind,
        children: Vec<DocumentSymbol>,
    ) -> DocumentSymbol {
        #[allow(deprecated)]
        DocumentSymbol {
            name: name.into(),
            detail: None,
            kind,
            tags: None,
            deprecated: None,
            range: Range::default(),
            selection_range: Range::default(),
            children: (!children.is_empty()).then_some(children),
        }
    }

    fn names(rows: &[(usize, RwSignal<OutlineNodeData>)]) -> Vec<String> {
        rows.iter()
            .map(|(_, node)| node.get_untracked().symbol.name.clone())
            .collect()
    }

    #[test]
    fn filtering_keeps_matching_descendants_and_their_ancestors() {
        let scope = Scope::new();
        let roots = crate::outline::build_outline(
            scope,
            vec![symbol(
                "MyApp",
                SymbolKind::CLASS,
                vec![
                    symbol("dependencies", SymbolKind::PROPERTY, vec![]),
                    symbol("build", SymbolKind::METHOD, vec![]),
                ],
            )],
        );

        let rows = OutlineList::new(roots, "BUILD").rows;

        assert_eq!(names(&rows), ["MyApp", "build"]);
        assert_eq!(
            rows.iter().map(|(depth, _)| *depth).collect::<Vec<_>>(),
            [0, 1]
        );
    }

    #[test]
    fn empty_filter_respects_expansion_but_search_finds_collapsed_children() {
        let scope = Scope::new();
        let roots = crate::outline::build_outline(
            scope,
            vec![symbol(
                "MyApp",
                SymbolKind::CLASS,
                vec![symbol("build", SymbolKind::METHOD, vec![])],
            )],
        );
        roots[0].get_untracked().open.set(false);

        assert_eq!(names(&OutlineList::new(roots.clone(), "").rows), ["MyApp"]);
        assert_eq!(
            names(&OutlineList::new(roots, "build").rows),
            ["MyApp", "build"]
        );
    }
}
