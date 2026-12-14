mod requests;

use std::{ops::AddAssign, rc::Rc};

use floem::{
    IntoView, View, ViewId,
    reactive::{RwSignal, SignalGet, SignalUpdate, SignalWith},
    style::CursorStyle,
    views::{
        Decorators, VirtualVector, container, empty, label, stack, svg,
        virtual_stack,
    },
};
use lsp_types::{CallHierarchyItem, Range};

use super::position::PanelPosition;
use crate::widgets::{M3Button, sparrow_scroll};
use crate::{
    command::InternalCommand,
    config::{color::SparrowColor, icon::SparrowIcons},
    editor::location::EditorLocation,
    window_tab::{CommonData, WindowTabData},
};

#[derive(Clone, Debug)]
pub struct CallHierarchyData {
    pub(crate) request: RwSignal<u64>,
    pub(crate) other_root: RwSignal<Option<RwSignal<CallHierarchyItemData>>>,
    pub root: RwSignal<Option<RwSignal<CallHierarchyItemData>>>,
    pub common: Rc<CommonData>,
    pub scroll_to_line: RwSignal<Option<f64>>,
}

#[derive(Debug, Clone)]
pub struct CallHierarchyItemData {
    pub view_id: ViewId,
    pub item: Rc<CallHierarchyItem>,
    jump_range: Range,
    direction: Direction,
    call_count: usize,
    state: CallState,
    dart: bool,
    pub open: RwSignal<bool>,
    pub children: RwSignal<Vec<RwSignal<CallHierarchyItemData>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Callers,
    Callees,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CallState {
    Unloaded,
    Loading,
    Ready,
}

impl CallHierarchyItemData {
    pub fn child_count(&self) -> usize {
        let mut count = 1;
        if self.open.get() {
            for child in self.children.get() {
                count += child.with(|x| x.child_count())
            }
        }
        count
    }

    pub fn find_by_id(
        root: RwSignal<CallHierarchyItemData>,
        view_id: ViewId,
    ) -> Option<RwSignal<CallHierarchyItemData>> {
        if root.get_untracked().view_id == view_id {
            Some(root)
        } else {
            root.get_untracked()
                .children
                .get_untracked()
                .into_iter()
                .find_map(|x| Self::find_by_id(x, view_id))
        }
    }
}

fn get_children(
    data: RwSignal<CallHierarchyItemData>,
    next: &mut usize,
    min: usize,
    max: usize,
    level: usize,
) -> Vec<(usize, usize, RwSignal<CallHierarchyItemData>)> {
    let mut children = Vec::new();
    if *next >= min && *next < max {
        children.push((*next, level, data));
    } else if *next >= max {
        return children;
    }
    next.add_assign(1);
    if data.get_untracked().open.get() {
        for child in data.get().children.get() {
            let child_children = get_children(child, next, min, max, level + 1);
            children.extend(child_children);
            if *next > max {
                break;
            }
        }
    }
    children
}

pub struct VirtualList {
    root: Option<RwSignal<CallHierarchyItemData>>,
}

impl VirtualList {
    pub fn new(root: Option<RwSignal<CallHierarchyItemData>>) -> Self {
        Self { root }
    }
}

impl VirtualVector<(usize, usize, RwSignal<CallHierarchyItemData>)> for VirtualList {
    fn total_len(&self) -> usize {
        if let Some(root) = &self.root {
            root.with(|x| x.child_count())
        } else {
            0
        }
    }

    fn slice(
        &mut self,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = (usize, usize, RwSignal<CallHierarchyItemData>)> {
        if let Some(root) = &self.root {
            let min = range.start;
            let max = range.end;
            let children = get_children(*root, &mut 0, min, max, 0);
            children.into_iter()
        } else {
            Vec::new().into_iter()
        }
    }
}
pub fn show_hierarchy_panel(
    window_tab_data: Rc<WindowTabData>,
    _position: PanelPosition,
) -> impl View {
    let call_hierarchy_data = window_tab_data.call_hierarchy_data.clone();
    let config = call_hierarchy_data.common.config;
    let ui_line_height = call_hierarchy_data.common.ui_line_height;
    let scroll_to_line = call_hierarchy_data.scroll_to_line;
    let root = call_hierarchy_data.root;
    let switch = window_tab_data.clone();
    let toolbar = stack((
        label(
            move || match root.get().map(|node| node.with(|row| row.direction)) {
                Some(Direction::Callees) => "Callees",
                _ => "Callers",
            },
        )
        .style(|s| s.margin_left(10).margin_right(8)),
        M3Button::new(move || {
            match root.get().map(|node| node.with(|row| row.direction)) {
                Some(Direction::Callees) => "Show Callers",
                _ => "Show Callees",
            }
        })
        .text()
        .colors(move || crate::widgets::m3_from_config(config))
        .on_click(move || switch.switch_call_direction()),
    ))
    .style(move |s| {
        s.width_full().items_center().apply_if(
            !root.get().is_some_and(|node| node.with(|row| row.dart)),
            |s| s.hide(),
        )
    });
    let tree = sparrow_scroll(
        virtual_stack(
            move || VirtualList::new(call_hierarchy_data.root.get()),
            move |(_, _, item)| item.get_untracked().view_id,
            move |(_, level, rw_data)| {
                let data = rw_data.get_untracked();
                let open = data.open;
                let kind = data.item.kind;
                stack((
                    container(
                        svg(move || {
                            let config = config.get();
                            if rw_data.with(|row| row.state == CallState::Ready && row.children.with(Vec::is_empty)) {
                                return String::new();
                            }
                            let svg_str = match open.get() {
                                true => SparrowIcons::ITEM_OPENED,
                                false => SparrowIcons::ITEM_CLOSED,
                            };
                            config.ui_svg(svg_str)
                        })
                        .style(move |s| {
                            let config = config.get();
                            let size = config.ui.icon_size() as f32;
                            s.size(size, size)
                                .color(config.color(SparrowColor::SPARROW_ICON_ACTIVE))
                        })
                    )
                    .style(|s| s.padding(4.0).margin_left(6.0).margin_right(2.0))
                    .on_click_stop({
                        let window_tab_data = window_tab_data.clone();
                        move |_x| {
                            open.update(|x| {
                                *x = !*x;
                            });
                            if open.get_untracked() && rw_data.get_untracked().state == CallState::Unloaded {
                                window_tab_data.common.internal_command.send(
                                    InternalCommand::ExpandCallHierarchy {
                                        item_id: rw_data.get_untracked().view_id,
                                    },
                                );
                            }
                        }
                    }),
                    svg(move || {
                        let config = config.get();
                        config
                            .symbol_svg(&kind)
                            .unwrap_or_else(|| config.ui_svg(SparrowIcons::FILE))
                    }).style(move |s| {
                            let config = config.get();
                            let size = config.ui.icon_size() as f32;
                            s.min_width(size)
                                .size(size, size)
                                .margin_right(5.0)
                                .color(config.symbol_color(&kind).unwrap_or_else(|| {
                                    config.color(SparrowColor::SPARROW_ICON_ACTIVE)
                                }))
                        }),
                    data.item.name.clone().into_view(),
                    label(move || {
                        let row = rw_data.get();
                        let site = row.jump_range.start;
                        let suffix = match row.state {
                            CallState::Loading => " · Loading…",
                            CallState::Ready if row.children.with(Vec::is_empty) => match row.direction {
                                Direction::Callers => " · No callers",
                                Direction::Callees => " · No callees",
                            },
                            _ => "",
                        };
                        if row.call_count > 1 {
                            format!(" · {} calls{suffix}", row.call_count)
                        } else if level == 0 || row.direction == Direction::Callees {
                            suffix.to_owned()
                        } else {
                            format!("  {}:{}{suffix}", site.line + 1, site.character + 1)
                        }
                    }).style(move |s| s.color(config.get().color(SparrowColor::EDITOR_DIM))),
                    if data.item.detail.is_some() {
                        label(move || {
                            data.item.detail.clone().unwrap_or_default().replace('\n', "↵")
                        }).style(move |s| s.margin_left(6.0)
                                                .color(config.get().color(SparrowColor::EDITOR_DIM))
                        ).into_any()
                    } else {
                        empty().into_any()
                    },
                ))
                .style(move |s| {
                    s.padding_right(5.0)
                        .height(ui_line_height.get())
                        .padding_left((level * 10) as f32)
                        .items_center()
                        .hover(|s| {
                            s.background(
                                config
                                    .get()
                                    .color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                            )
                            .cursor(CursorStyle::Pointer)
                        })
                })
                .on_click_stop({
                    let window_tab_data = window_tab_data.clone();
                    let data = rw_data;
                    move |_| {
                        let data = data.get_untracked();
                        if let Ok(path) = data.item.uri.to_file_path() {
                            window_tab_data
                                .common
                                .internal_command
                                .send(InternalCommand::JumpToLocation { location: EditorLocation {
                                    path,
                                    position: Some(crate::editor::location::EditorPosition::Position(data.jump_range.start)),
                                    scroll_offset: None,
                                    ignore_unconfirmed: false,
                                    same_editor_tab: false,
                                } });
                        }
                    }
                })
            },
        ).item_size_fixed(move || ui_line_height.get())
        .style(|s| s.flex_col().absolute().min_width_full()),
    )
    .style(|s| s.width_full().min_height(0).flex_grow(1.0_f32))
    .scroll_to(move || {
        if let Some(line) = scroll_to_line.get() {
            let line_height = ui_line_height.get();
            Some((0.0, line * line_height).into())
        } else {
            None
        }
    });
    stack((toolbar, tree)).style(|s| s.flex_col().size_full())
}
