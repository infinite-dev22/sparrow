//! Virtualized Project tree, row appearance and pointer interactions.

use std::{path::Path, rc::Rc, sync::Arc};

use floem::{
    View,
    event::{Event, EventListener, EventPropagation},
    keyboard::Modifiers,
    kurbo::{Rect, Vec2},
    peniko::Color,
    reactive::{
        ReadSignal, RwSignal, SignalGet, SignalUpdate, SignalWith, create_memo,
        create_rw_signal,
    },
    style::{AlignItems, Style},
    text::{Attrs, AttrsList, TextLayout, Weight},
    views::{Decorators, container, label, stack, svg, virtual_stack},
};
use sparrow_rpc::file::{FileNodeItem, FileNodeViewData, FileNodeViewKind};

use crate::file_explorer::{
    data::FileExplorerData, node::FileNodeVirtualList, project,
};
use crate::panel::tree_row::tree_row;
use crate::widgets::sparrow_scroll_with_callback;
use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    panel::kind::PanelKind,
    source_control::SourceControlData,
    window_tab::{Focus, WindowTabData},
};

const TREE_INDENT: f64 = 14.0;
const CHEVRON_MARGIN: f64 = 4.0;
const ICON_MARGIN: f64 = 4.0;
const ROW_END_PADDING: f64 = 10.0;
const ROOT_LABEL_GAP: f64 = 7.0;
const ROOT_LOCATION_WIDTH: f64 = 190.0;
const EMPHASIZED: Weight = Weight(600);

fn root_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn root_location(path: &Path) -> String {
    std::env::var_os("HOME")
        .and_then(|home| {
            path.strip_prefix(home)
                .ok()
                .map(|relative| format!("~/{}", relative.display()))
        })
        .unwrap_or_else(|| path.display().to_string())
}

fn platform_folder(path: &Path, is_dir: bool, workspace: Option<&Path>) -> bool {
    is_dir
        && path.parent() == workspace
        && project::role(path, workspace) == Some("platform")
}

fn expanded_tree_width(
    root: &FileNodeItem,
    info: &project::ProjectInfo,
    config: &SparrowConfig,
    workspace: Option<&Path>,
) -> f64 {
    let family = config.ui.font_family();
    let attrs = Attrs::new()
        .family(&family)
        .font_size(config.ui.font_size() as f32);
    let mut layout = TextLayout::new();
    let mut measure = |text: &str, emphasized| {
        let attrs = if emphasized {
            attrs.clone().weight(EMPHASIZED)
        } else {
            attrs.clone()
        };
        layout.set_text(text, AttrsList::new(attrs), None);
        layout.size().width.ceil()
    };
    let row_chrome = CHEVRON_MARGIN
        + config.ui.icon_size() as f64 * 2.0
        + ICON_MARGIN * 2.0
        + ROW_END_PADDING;
    let mut widest = row_chrome
        + TREE_INDENT
        + ROOT_LABEL_GAP
        + measure(&root_name(&root.path), true)
        + measure(&root_location(&root.path), false).min(ROOT_LOCATION_WIDTH);
    let mut pending = Vec::new();
    if root.open {
        pending.extend(root.children.values().map(|node| (2, node)));
    }
    while let Some((level, node)) = pending.pop() {
        let label = project::node_label(&node.path, info);
        widest = widest.max(
            row_chrome
                + f64::from(level) * TREE_INDENT
                + measure(
                    &label,
                    platform_folder(&node.path, node.is_dir, workspace),
                ),
        );
        if node.open {
            pending.extend(node.children.values().map(|child| (level + 1, child)));
        }
    }
    widest
}

fn file_node_text_color(
    config: ReadSignal<Arc<SparrowConfig>>,
    node: FileNodeViewData,
    source_control: SourceControlData,
    main_split: &crate::main_split::MainSplitData,
) -> Color {
    let color = node
        .kind
        .path()
        .and_then(|path| {
            if node.is_dir {
                None
            } else {
                crate::widgets::file_decoration::git_color(
                    path,
                    &source_control,
                    main_split,
                )
            }
        })
        .unwrap_or(SparrowColor::PANEL_FOREGROUND);
    if color == SparrowColor::PANEL_FOREGROUND
        && node.kind.path().and_then(|path| {
            project::role(path, source_control.common.workspace.path.as_deref())
        }) == Some("excluded")
    {
        return Color::from_rgb8(184, 133, 88);
    }
    config.get().color(color)
}

fn file_node_text_view(
    data: FileExplorerData,
    node: FileNodeViewData,
    source_control: SourceControlData,
    project_info: RwSignal<project::ProjectInfo>,
    main_split: crate::main_split::MainSplitData,
) -> impl View {
    let config = data.common.config;
    let ui_line_height = data.common.ui_line_height;

    match node.kind.clone() {
        FileNodeViewKind::Path(path) => {
            if node.is_root {
                let file = path.clone();
                let root_path = path.clone();
                let diagnostics = main_split.clone();
                container((
                    crate::widgets::file_decoration::error_underline(
                        label(move || root_name(&file)).style(move |s| {
                            s.height(ui_line_height.get())
                                .items_center()
                                .font_weight(EMPHASIZED)
                                .color(file_node_text_color(
                                    config,
                                    node.clone(),
                                    source_control.clone(),
                                    &main_split,
                                ))
                                .padding_right(ROOT_LABEL_GAP)
                                .selectable(false)
                        }),
                        config,
                        move || {
                            crate::widgets::file_decoration::has_error(
                                &root_path,
                                &diagnostics,
                                true,
                            )
                        },
                    ),
                    crate::widgets::tooltip::tooltip(
                        {
                            let path = path.clone();
                            label(move || root_location(&path)).style(move |s| {
                                s.height(ui_line_height.get())
                                    .min_width(0)
                                    .max_width(ROOT_LOCATION_WIDTH)
                                    .text_overflow(
                                        floem::style::TextOverflow::Ellipsis,
                                    )
                                    .color(
                                        config.get().color(
                                            SparrowColor::PANEL_FOREGROUND_DIM,
                                        ),
                                    )
                                    .selectable(false)
                            })
                        },
                        move || {
                            let path = path.clone();
                            crate::widgets::tooltip::tooltip_tip(
                                config,
                                label(move || path.display().to_string()),
                            )
                        },
                    ),
                ))
            } else {
                let diagnostic_path = path.clone();
                let diagnostics = main_split.clone();
                let is_dir = node.is_dir;
                let platform = platform_folder(
                    &path,
                    node.is_dir,
                    data.common.workspace.path.as_deref(),
                );
                container(crate::widgets::file_decoration::error_underline(
                    label(move || {
                        project_info.with(|info| project::node_label(&path, info))
                    })
                    .style(move |s| {
                        s.height(ui_line_height.get())
                            .items_center()
                            .apply_if(platform, |s| s.font_weight(EMPHASIZED))
                            .color(file_node_text_color(
                                config,
                                node.clone(),
                                source_control.clone(),
                                &main_split,
                            ))
                            .selectable(false)
                    }),
                    config,
                    move || {
                        crate::widgets::file_decoration::has_error(
                            &diagnostic_path,
                            &diagnostics,
                            is_dir,
                        )
                    },
                ))
            }
        }
        _ => container(label(String::new)),
    }
}

pub(super) fn file_explorer_view(
    data: FileExplorerData,
    source_control: SourceControlData,
    project_info: RwSignal<project::ProjectInfo>,
    window: Rc<WindowTabData>,
    library_watch: project::LibraryWatch,
) -> impl View {
    let root = data.root;
    let ui_line_height = data.common.ui_line_height;
    let config = data.common.config;
    let naming = data.naming;
    let scroll_to_line = data.scroll_to_line;
    let select = data.select;
    let secondary_click_data = data.clone();
    let scroll_rect = create_rw_signal(Rect::ZERO);
    let scroll_width = create_rw_signal(0.0_f64);
    let horizontal_delta = create_rw_signal(Vec2::ZERO);
    let focus = data.common.focus;

    let main_split = window.main_split.clone();
    let external = project::external_libraries(window, project_info, library_watch);
    let workspace_root = data.common.workspace.path.clone();
    let width_workspace = workspace_root.clone();
    // Measure expanded nodes independently of the virtual rows on screen, so
    // the horizontal viewport stays stable while scrolling vertically.
    let tree_width = create_memo(move |_| {
        let config = config.get();
        project_info.with(|info| {
            root.with(|root| {
                expanded_tree_width(root, info, &config, width_workspace.as_deref())
            })
        })
    });
    let content_id;
    sparrow_scroll_with_callback(
        {
            let content = stack((
                container(
                    virtual_stack(
                        move || FileNodeVirtualList::new(root.get()),
                        move |node| (node.kind.clone(), node.is_dir, node.level),
                        move |node| {
                            let level = node.level;
                            let data = data.clone();
                            let click_data = data.clone();
                            let double_click_data = data.clone();
                            let secondary_click_data = data.clone();
                            let aux_click_data = data.clone();
                            let kind = node.kind.clone();
                            let open = node.open;
                            let is_dir = node.is_dir;
                            let is_root = node.is_root;
                            let directory = kind
                                .path()
                                .filter(|_| is_dir)
                                .map(Path::to_path_buf);
                            let role = kind.path().and_then(|path| {
                                project::role(path, workspace_root.as_deref())
                            });
                            let row_activate: Rc<dyn Fn()> =
                                if let FileNodeViewKind::Path(path) = &kind {
                                    let path = path.clone();
                                    let kind = kind.clone();
                                    Rc::new(move || {
                                        click_data.click(&path, config);
                                        select.set(Some(kind.clone()));
                                        focus.set(Focus::Panel(
                                            PanelKind::FileExplorer,
                                        ));
                                    })
                                } else {
                                    Rc::new(|| {})
                                };

                            let content =
                                stack((
                                    {
                                        let kind = kind.clone();
                                        let kind_for_style = kind.clone();
                                        // TODO: use the current naming input as the path for the file svg
                                        svg(move || {
                                            let config = config.get();
                                            if is_root
                                                && project_info.with(|p| p.flutter)
                                            {
                                                config.ui_svg(SparrowIcons::FLUTTER)
                                            } else if is_dir {
                                                kind.path()
                                                    .map(|path| {
                                                        config.folder_svg(path).0
                                                    })
                                                    .unwrap_or_else(|| {
                                                        config.ui_svg(
                                                            SparrowIcons::DIRECTORY,
                                                        )
                                                    })
                                            } else if let Some(path) = kind.path() {
                                                config.file_svg(path).0
                                            } else {
                                                config.ui_svg(SparrowIcons::FILE)
                                            }
                                        })
                                        .style(move |s| {
                                            let config = config.get();
                                            let size = config.ui.icon_size() as f32;

                                            s.size(size, size)
                                                .flex_shrink(0.0f32)
                                                .margin_horiz(ICON_MARGIN)
                                                .apply_opt(
                                                    kind_for_style.path().and_then(
                                                        |path| {
                                                            if is_root
                                                                && project_info.with(
                                                                    |p| p.flutter,
                                                                )
                                                            {
                                                                None
                                                            } else if is_dir
                                                                && role
                                                                    == Some("source")
                                                            {
                                                                Some(config.color(
                                                        SparrowColor::EDITOR_LINK,
                                                    ))
                                                            } else if is_dir
                                                                && role
                                                                    == Some("test")
                                                            {
                                                                Some(
                                                                    Color::from_rgb8(
                                                                        109, 161,
                                                                        107,
                                                                    ),
                                                                )
                                                            } else if is_dir
                                                                && role
                                                                    == Some(
                                                                        "excluded",
                                                                    )
                                                            {
                                                                Some(
                                                                    Color::from_rgb8(
                                                                        184, 133, 88,
                                                                    ),
                                                                )
                                                            } else if is_dir {
                                                                config
                                                                    .folder_svg(path)
                                                                    .1
                                                            } else {
                                                                config
                                                                    .file_svg(path)
                                                                    .1
                                                            }
                                                        },
                                                    ),
                                                    Style::color,
                                                )
                                        })
                                    },
                                    file_node_text_view(
                                        data,
                                        node,
                                        source_control.clone(),
                                        project_info,
                                        main_split.clone(),
                                    ),
                                ))
                                .style(|s| s.items_center());

                            let toggle_activate = Rc::clone(&row_activate);
                            let activate = Rc::clone(&row_activate);
                            let view = tree_row(
                                level as usize,
                                TREE_INDENT as f32,
                                move || ui_line_height.get() as f32,
                                move || {
                                    directory.as_deref().map_or(open, |path| {
                                        root.with(|tree| {
                                            tree.get_file_node(path)
                                                .is_some_and(|node| node.open)
                                        })
                                    })
                                },
                                move || is_dir,
                                false,
                                move || toggle_activate(),
                                config,
                                create_rw_signal(false),
                                || false,
                                true,
                                content,
                                move || activate(),
                            )
                            .style({
                                let kind = kind.clone();
                                move |s| {
                                    let row = s
                                        .padding_right(ROW_END_PADDING)
                                        .border_radius(4.0)
                                        .min_width_full()
                                        .padding_left(CHEVRON_MARGIN)
                                        .align_items(AlignItems::Center)
                                        .apply_if(role == Some("excluded"), |s| {
                                            s.background(Color::from_rgba8(
                                                122, 79, 40, 35,
                                            ))
                                        })
                                        .apply_if(role == Some("test"), |s| {
                                            s.background(Color::from_rgba8(
                                                58, 103, 48, 30,
                                            ))
                                        });
                                    crate::widgets::selectable_row_style(
                                        row,
                                        &config.get(),
                                        select.get().is_some_and(|selected| {
                                            selected == kind
                                        }),
                                    )
                                }
                            })
                            .debug_name("file item");

                            // Only handle click events if we are not naming the file node
                            if let FileNodeViewKind::Path(path) = &kind {
                                let double_click_path = path.clone();
                                let secondary_click_path = path.clone();
                                let aux_click_path = path.clone();
                                view.on_double_click({
                                    move |_| {
                                        double_click_data
                                            .double_click(&double_click_path, config)
                                    }
                                })
                                .on_secondary_click_stop(move |_| {
                                    secondary_click_data
                                        .secondary_click(&secondary_click_path);
                                })
                                .on_event_stop(
                                    EventListener::PointerDown,
                                    move |event| {
                                        if let Event::PointerDown(pointer_event) =
                                            event
                                            && pointer_event.button.is_auxiliary()
                                        {
                                            aux_click_data
                                                .middle_click(&aux_click_path);
                                        }
                                    },
                                )
                            } else {
                                view
                            }
                        },
                    )
                    .item_size_fixed(move || ui_line_height.get())
                    .style(|s| s.absolute().flex_col().min_width_full()),
                )
                .style(move |s| {
                    s.height(
                        (root.with(|r| r.children_open_count + 1) as f64
                            * ui_line_height.get()) as f32,
                    )
                    .min_width_full()
                }),
                external,
            ))
            .style(move |s| {
                s.flex_col()
                    .min_width(tree_width.get().max(scroll_width.get()))
            });
            content_id = content.id();
            content
        },
        move |rect| {
            scroll_rect.set(rect);
            if scroll_width.get_untracked() != rect.width() {
                scroll_width.set(rect.width());
            }
        },
    )
    .style(|s| s.absolute().size_full().line_height(1.0))
    .on_secondary_click_stop(move |_| {
        if naming.with_untracked(|naming| naming.state().is_none())
            && let Some(path) = &secondary_click_data.common.workspace.path
        {
            secondary_click_data.secondary_click(path);
        }
    })
    .on_event(EventListener::PointerWheel, move |event| {
        let Event::PointerWheel(pointer) = event else {
            return EventPropagation::Continue;
        };
        if pointer.modifiers.contains(Modifiers::SHIFT)
            && pointer.delta.x == 0.0
            && pointer.delta.y != 0.0
            && content_id
                .get_size()
                .is_some_and(|size| size.width > scroll_width.get_untracked())
        {
            horizontal_delta.set(Vec2::new(pointer.delta.y, 0.0));
            return EventPropagation::Stop;
        }
        EventPropagation::Continue
    })
    .scroll_delta(move || horizontal_delta.get())
    .scroll_to(move || {
        if let Some(line) = scroll_to_line.get() {
            let line_height = ui_line_height.get_untracked();
            Some(
                (
                    scroll_rect.get_untracked().x0,
                    line * line_height - scroll_rect.get_untracked().height() / 2.0,
                )
                    .into(),
            )
        } else {
            None
        }
    })
}
