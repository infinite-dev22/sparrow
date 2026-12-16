//! Git log (Android Studio style): coloured commit graph, ref chips, branch
//! tree, committed file tree and revision inspection.

use super::{
    BranchKind, ChangedFile, ChipKind, Details, Filters, Log, TreeRow, build_tree,
    files, load, ref_chips,
};
use crate::panel::{kind::PanelKind, reference_tools::output, tree_row::tree_row};
use crate::widgets::{TextField, m3_from_config};
use crate::{
    config::{color::SparrowColor, icon::SparrowIcons},
    widgets::popup_menu::{Menu, MenuItem, PopupMenuExt},
    widgets::{clickable_icon, dropdown_with_label},
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    peniko::Color,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_memo, create_rw_signal,
    },
    views::{Decorators, dyn_stack, label, stack, svg},
};
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Clone, Debug, PartialEq)]
struct FileRow {
    path: PathBuf,
    level: usize,
    directory: bool,
    count: usize,
    status: String,
}

fn file_tree(files: &[ChangedFile], closed: &BTreeSet<PathBuf>) -> Vec<FileRow> {
    fn append(
        prefix: &Path,
        level: usize,
        files: &[ChangedFile],
        closed: &BTreeSet<PathBuf>,
        rows: &mut Vec<FileRow>,
    ) {
        let mut directories = BTreeSet::new();
        for file in files {
            if let Ok(relative) = file.path.strip_prefix(prefix)
                && relative.components().count() > 1
                && let Some(first) = relative.components().next()
            {
                directories.insert(prefix.join(first.as_os_str()));
            }
        }
        for path in directories {
            let count = files
                .iter()
                .filter(|file| file.path.starts_with(&path))
                .count();
            rows.push(FileRow {
                path: path.clone(),
                level,
                directory: true,
                count,
                status: String::new(),
            });
            if !closed.contains(&path) {
                append(&path, level + 1, files, closed, rows);
            }
        }
        for file in files
            .iter()
            .filter(|file| file.path.parent() == Some(prefix))
        {
            rows.push(FileRow {
                path: file.path.clone(),
                level,
                directory: false,
                count: 0,
                status: file.status.clone(),
            });
        }
    }
    let mut rows = Vec::new();
    append(Path::new(""), 0, files, closed, &mut rows);
    rows
}

fn chip_colors(kind: ChipKind) -> (Color, Color) {
    match kind {
        ChipKind::Head => (Color::from_rgb8(0x36, 0x6E, 0xF0), Color::WHITE),
        ChipKind::Local => (Color::from_rgb8(0x3C, 0x8C, 0x5A), Color::WHITE),
        ChipKind::Remote => (Color::from_rgb8(0x5C, 0x6B, 0x8E), Color::WHITE),
        ChipKind::Tag => (Color::from_rgb8(0xB0, 0x82, 0x2E), Color::WHITE),
    }
}

fn tree_key(row: &TreeRow) -> String {
    match row {
        TreeRow::Head => "head".into(),
        TreeRow::Section { id, open, .. } => format!("s:{id}:{open}"),
        TreeRow::Folder { id, open, .. } => format!("f:{id}:{open}"),
        TreeRow::Ref { branch, .. } => format!(
            "r:{}:{}:{}:{}",
            branch.reference, branch.current, branch.ahead, branch.behind
        ),
    }
}

pub fn panel(window: Rc<WindowTabData>) -> impl View {
    let config = window.common.config;
    let root = window
        .workspace
        .path
        .clone()
        .filter(|_| window.workspace.kind.is_local());
    let git_commands = window.common.internal_command;
    let state = create_rw_signal(Log::default());
    let refresh = create_rw_signal(0u64);
    let limit = create_rw_signal(500usize);
    let epoch = create_rw_signal(0u64);
    let query = create_rw_signal(String::new());
    let branch = create_rw_signal(String::new());
    let branch_query = create_rw_signal(String::new());
    let user = create_rw_signal(String::new());
    let since = create_rw_signal(String::new());
    let path = create_rw_signal(String::new());
    let match_case = create_rw_signal(false);
    let regex = create_rw_signal(false);
    let date_order = create_rw_signal(false);
    let closed = create_rw_signal(BTreeSet::<PathBuf>::new());
    let tree_closed = create_rw_signal(BTreeSet::<String>::new());
    let selected_file = create_rw_signal(None::<PathBuf>);
    let selected = create_rw_signal(String::new());
    let detail = create_rw_signal(Details::default());
    let git_updates = window.source_control.file_diffs;
    let current_branch = window.source_control.branch;

    create_effect(move |_| {
        refresh.get();
        git_updates.get();
        current_branch.get();
        let filters = Filters {
            branch: branch.get(),
            user: user.get(),
            since: since.get(),
            path: path.get(),
            query: query.get(),
            match_case: match_case.get(),
            regex: regex.get(),
            date_order: date_order.get(),
            limit: limit.get(),
        };
        let root = root.clone();
        epoch.update(|value| *value += 1);
        let request = epoch.get_untracked();
        let send =
            floem::ext_event::create_ext_action(Scope::current(), move |log| {
                if epoch.get_untracked() == request {
                    state.set(log);
                }
            });
        std::thread::spawn(move || {
            send(match root {
                Some(root) => load(&root, &filters),
                None => Log {
                    error: "Open a local Git project to view history.".into(),
                    ..Default::default()
                },
            })
        });
    });

    create_effect(move |_| {
        let hash = selected.get();
        if hash.is_empty() {
            detail.set(Details::default());
            return;
        }
        detail.set(Details {
            message: "Loading commit…".into(),
            ..Default::default()
        });
        let root = state.with_untracked(|state| state.root.clone());
        let parent = state.with_untracked(|state| {
            state
                .commits
                .iter()
                .find(|commit| commit.hash == hash)
                .and_then(|commit| commit.parents.first().cloned())
        });
        let send = floem::ext_event::create_ext_action(
            Scope::current(),
            move |(hash, result)| {
                if selected.get_untracked() == hash {
                    detail.set(result);
                }
            },
        );
        std::thread::spawn(move || {
            let message = output(
                Path::new("git"),
                &[
                    "show",
                    "-s",
                    "--format=%B%n%H%n%an <%ae>%n%ad",
                    "--date=local",
                    "--end-of-options",
                    &hash,
                    "--",
                ],
                Some(&root),
            );
            let changed = if let Some(parent) = parent {
                output(
                    Path::new("git"),
                    &[
                        "diff",
                        "--no-renames",
                        "--name-status",
                        "-z",
                        &parent,
                        &hash,
                        "--",
                    ],
                    Some(&root),
                )
            } else {
                output(
                    Path::new("git"),
                    &[
                        "diff-tree",
                        "--root",
                        "--no-commit-id",
                        "--no-renames",
                        "--name-status",
                        "-r",
                        "-z",
                        "--end-of-options",
                        &hash,
                        "--",
                    ],
                    Some(&root),
                )
            };
            send((
                hash,
                match (message, changed) {
                    (Ok(message), Ok(changed)) => Details {
                        message,
                        files: files(&changed),
                        error: String::new(),
                    },
                    (Err(error), _) | (_, Err(error)) => Details {
                        error,
                        ..Default::default()
                    },
                },
            ));
        });
    });

    let filtered = create_memo(move |_| state.with(|state| state.commits.clone()));
    let graph_width = create_memo(move |_| {
        filtered.with(|rows| {
            rows.iter()
                .map(|row| row.graph_width)
                .fold(22.0_f32, f32::max)
                .min(220.0)
        })
    });
    create_effect(move |_| {
        let commits = filtered.get();
        let hash = selected.get_untracked();
        if !commits.iter().any(|commit| commit.hash == hash) {
            selected.set(
                commits
                    .first()
                    .map(|commit| commit.hash.clone())
                    .unwrap_or_default(),
            );
        }
    });

    let split = window.main_split.clone();
    let checkout = window.common.proxy.clone();
    let tree = create_memo(move |_| {
        let q = branch_query.get();
        let closed = tree_closed.get();
        state.with(|state| build_tree(&state.branches, &q, &closed))
    });

    let toggle_tree = move |id: String| {
        tree_closed.update(|set| {
            if !set.remove(&id) {
                set.insert(id);
            }
        })
    };
    let branch_tree = dyn_stack(
        move || tree.get(),
        tree_key,
        move |row| {
            let checkout = checkout.clone();
            match row {
                TreeRow::Head => {
                    label(|| "HEAD (Current Branch)")
                        .on_click_stop(move |_| {
                            branch.update(|b| {
                                if b == "HEAD" {
                                    b.clear()
                                } else {
                                    *b = "HEAD".into()
                                }
                            })
                        })
                        .style(move |s| {
                            s.height(24.0)
                                .width_full()
                                .items_center()
                                .padding_left(8.0)
                                .font_bold()
                                .apply_if(branch.with(|b| b == "HEAD"), |s| {
                                    s.background(config.get().color(
                                        SparrowColor::PANEL_HOVERED_BACKGROUND,
                                    ))
                                })
                        })
                        .into_any()
                }
                TreeRow::Section { id, title, open } => {
                    let toggle = Rc::new(move || toggle_tree(id.to_string()));
                    let on_toggle = toggle.clone();
                    tree_row(
                        0,
                        14.0,
                        || 24.0,
                        move || open,
                        || true,
                        false,
                        move || on_toggle(),
                        config,
                        RwSignal::new(false),
                        || false,
                        true,
                        label(move || title).style(|s| s.padding_left(4.0)),
                        move || toggle(),
                    )
                    .into_any()
                }
                TreeRow::Folder {
                    id,
                    name,
                    depth,
                    open,
                } => {
                    let toggle = Rc::new(move || toggle_tree(id.clone()));
                    let on_toggle = toggle.clone();
                    tree_row(
                        depth,
                        14.0,
                        || 24.0,
                        move || open,
                        || true,
                        false,
                        move || on_toggle(),
                        config,
                        RwSignal::new(false),
                        || false,
                        true,
                        label(move || name.clone()).style(|s| s.padding_left(12.0)),
                        move || toggle(),
                    )
                    .into_any()
                }
                TreeRow::Ref {
                    branch: item,
                    name,
                    depth,
                } => {
                    let select = item.reference.clone();
                    let check = item.reference.clone();
                    let menu_ref = item.reference.clone();
                    let menu_name = item.name.clone();
                    let kind = item.kind;
                    let current = item.current;
                    let ahead = item.ahead;
                    let behind = item.behind;
                    stack((
                        label(move || match (kind, current) {
                            (_, true) => "◆",
                            (BranchKind::Tag, _) => "◇",
                            _ => "⑂",
                        })
                        .style(move |s| {
                            s.width(14.0).color(config.get().color(if current {
                                SparrowColor::EDITOR_LINK
                            } else {
                                SparrowColor::EDITOR_DIM
                            }))
                        }),
                        label(move || name.clone()).style(move |s| {
                            s.min_width(0.0)
                                .text_ellipsis()
                                .apply_if(current, |s| s.font_bold())
                        }),
                        label(move || {
                            let mut text = String::new();
                            if behind > 0 {
                                text.push_str(&format!("↓{behind} "));
                            }
                            if ahead > 0 {
                                text.push_str(&format!("↑{ahead}"));
                            }
                            text
                        })
                        .style(move |s| {
                            s.color(config.get().color(SparrowColor::EDITOR_DIM))
                                .apply_if(ahead == 0 && behind == 0, |s| s.hide())
                        }),
                    ))
                    .on_click_stop(move |_| {
                        let target = select.clone();
                        branch.update(|b| {
                            if *b == target { b.clear() } else { *b = target }
                        })
                    })
                    .ide_context_menu(move || {
                        let reference = menu_ref.clone();
                        let name = menu_name.clone();
                        let checkout = checkout.clone();
                        Menu::new("")
                            .entry(MenuItem::new("Filter log by branch").action({
                                let reference = reference.clone();
                                move || branch.set(reference.clone())
                            }))
                            .entry(
                                MenuItem::new("Checkout")
                                    .enabled(kind == BranchKind::Local && !current)
                                    .action(move || {
                                        checkout.git_checkout(name.clone())
                                    }),
                            )
                            .entry(MenuItem::new("Copy Name").action({
                                let name = menu_name.clone();
                                move || crate::menus::copy_text(&name)
                            }))
                    })
                    .style(move |s| {
                        s.height(24.0)
                            .width_full()
                            .items_center()
                            .gap(5.0)
                            .padding_left(30.0 + depth as f32 * 14.0)
                            .apply_if(branch.with(|b| *b == check), |s| {
                                s.background(
                                    config.get().color(
                                        SparrowColor::PANEL_HOVERED_BACKGROUND,
                                    ),
                                )
                            })
                    })
                    .into_any()
                }
            }
        },
    )
    .style(|s| s.flex_col().width_full());

    let log_rows = crate::widgets::sparrow_scroll(
        dyn_stack(
            move || filtered.get(),
            |commit| {
                (
                    commit.hash.clone(),
                    commit.graph.clone(),
                    commit.refs.clone(),
                )
            },
            move |commit| {
                let select = commit.hash.clone();
                let check = commit.hash.clone();
                let copy = commit.hash.clone();
                let message = commit.subject.clone();
                let locals: HashSet<String> = state.with_untracked(|s| {
                    s.branches
                        .iter()
                        .filter(|b| b.kind == BranchKind::Local)
                        .map(|b| b.name.clone())
                        .collect()
                });
                let chips = ref_chips(&commit.refs, &locals);
                let graph = commit.graph.clone();
                let subject = commit.subject.clone();
                let author = commit.author.clone();
                let date = commit.date.clone();
                stack((
                    svg(move || graph.clone()).style(move |s| {
                        s.width(graph_width.get()).height(24.0).flex_shrink(0.0_f32)
                    }),
                    dyn_stack(
                        move || {
                            chips.clone().into_iter().enumerate().collect::<Vec<_>>()
                        },
                        |(i, chip)| (*i, chip.text.clone()),
                        move |(_, chip)| {
                            let (bg, fg) = chip_colors(chip.kind);
                            label(move || chip.text.clone()).style(move |s| {
                                s.height(16.0)
                                    .padding_horiz(5.0)
                                    .items_center()
                                    .border_radius(3.0)
                                    .font_size(11.0)
                                    .background(bg)
                                    .color(fg)
                                    .max_width(160.0)
                                    .text_ellipsis()
                            })
                        },
                    )
                    .style(|s| s.gap(4.0).flex_shrink(0.0_f32).items_center()),
                    label(move || subject.clone()).style(|s| {
                        s.flex_basis(0.0)
                            .flex_grow(1.0_f32)
                            .min_width(0.0)
                            .text_ellipsis()
                    }),
                    label(move || author.clone())
                        .style(|s| s.width(130.0).min_width(0.0).text_ellipsis()),
                    label(move || date.clone()).style(move |s| {
                        s.width(130.0)
                            .text_ellipsis()
                            .color(config.get().color(SparrowColor::EDITOR_DIM))
                    }),
                ))
                .on_click_stop(move |_| selected.set(select.clone()))
                .ide_context_menu(move || {
                    let hash = copy.clone();
                    let message = message.clone();
                    Menu::new("")
                        .entry(crate::git_actions::menu(
                            git_commands,
                            Some(copy.clone()),
                        ))
                        .entry(
                            MenuItem::new("Copy Revision Number")
                                .action(move || crate::menus::copy_text(&hash)),
                        )
                        .entry(
                            MenuItem::new("Copy Commit Message")
                                .action(move || crate::menus::copy_text(&message)),
                        )
                })
                .style(move |s| {
                    s.height(24.0)
                        .width_full()
                        .items_center()
                        .gap(6.0)
                        .padding_right(8.0)
                        .apply_if(selected.get() == check, |s| {
                            s.background(
                                config.get().color(
                                    SparrowColor::SPARROW_TAB_ACTIVE_BACKGROUND,
                                ),
                            )
                        })
                })
            },
        )
        .style(|s| s.flex_col().width_full()),
    )
    .style(|s| s.flex_grow(1.0_f32).min_height(0.0).width_full());
    let log_id = log_rows.id();
    let log_rows = log_rows
        .keyboard_navigable()
        .on_event_cont(EventListener::PointerDown, move |_| log_id.request_focus())
        .on_event(EventListener::KeyDown, move |event| {
            if let Event::KeyDown(key) = event
                && matches!(
                    key.key.logical_key,
                    Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
                )
            {
                let rows = filtered.get_untracked();
                let at = rows
                    .iter()
                    .position(|row| row.hash == selected.get_untracked())
                    .unwrap_or(0);
                let next = if key.key.logical_key == Key::Named(NamedKey::ArrowUp) {
                    at.saturating_sub(1)
                } else {
                    (at + 1).min(rows.len().saturating_sub(1))
                };
                if let Some(row) = rows.get(next) {
                    selected.set(row.hash.clone());
                }
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        });

    // Small "Aa" / ".*" style toggles that sit beside the search box.
    let toggle =
        move |text: &'static str, tip: &'static str, flag: RwSignal<bool>| {
            let _ = tip;
            label(move || text)
                .on_click_stop(move |_| flag.update(|v| *v = !*v))
                .style(move |s| {
                    s.height(20.0)
                        .padding_horiz(5.0)
                        .items_center()
                        .border_radius(3.0)
                        .font_size(11.0)
                        .apply_if(flag.get(), |s| {
                            s.background(
                                config
                                    .get()
                                    .color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                            )
                            .color(config.get().color(SparrowColor::EDITOR_LINK))
                        })
                })
        };

    stack((
        crate::panel::chrome::header(
            window,
            PanelKind::GitHistory,
            "Git",
            label(|| "Log").style(move |s| {
                s.height(24.0)
                    .padding_horiz(10.0)
                    .items_center()
                    .border_radius(3.0)
                    .background(
                        config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                    )
            }),
        ),
        stack((
            // ── branch tree ──
            stack((
                TextField::new(branch_query)
                    .colors(move || m3_from_config(config))
                    .placeholder("Branch or tag"),
                crate::widgets::sparrow_scroll(branch_tree)
                    .style(|s| s.flex_grow(1.0_f32).width_full().min_height(0.0)),
            ))
            .style(move |s| {
                s.width_pct(24.0)
                    .height_full()
                    .padding(6.0)
                    .flex_col()
                    .border_right(1.0)
                    .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
            }),
            // ── log ──
            stack((
                stack((
                    TextField::new(query)
                        .colors(move || m3_from_config(config))
                        .placeholder("Text or hash")
                        .into_view()
                        .style(move |s| s.min_width(80.0).width_pct(30.0)),
                    toggle("Aa", "Match Case", match_case),
                    toggle(".*", "Regex", regex),
                    TextField::new(user)
                        .colors(move || m3_from_config(config))
                        .placeholder("User")
                        .into_view()
                        .style(move |s| s.width(90.0)),
                    dropdown_with_label(
                        since,
                        [
                            "".to_string(),
                            "24 hours ago".to_string(),
                            "7 days ago".to_string(),
                            "30 days ago".to_string(),
                        ],
                        config,
                        |value| match value.as_str() {
                            "" => "Date".into(),
                            "24 hours ago" => "Last 24 hours".into(),
                            "7 days ago" => "Last 7 days".into(),
                            "30 days ago" => "Last 30 days".into(),
                            other => other.to_string(),
                        },
                        |_| {},
                    )
                    .style(|s| s.max_width(130.0)),
                    TextField::new(path)
                        .colors(move || m3_from_config(config))
                        .placeholder("Paths")
                        .into_view()
                        .style(move |s| s.width(85.0)),
                    toggle("⇅", "Sort by date", date_order),
                    label(|| "Load more")
                        .on_click_stop(move |_| limit.update(|n| *n += 500))
                        .style(|s| s.padding_horiz(5.0)),
                    crate::widgets::menu_button(
                        || "Git Actions",
                        move || crate::git_actions::menu(git_commands, None),
                        config,
                    ),
                    clickable_icon(
                        || SparrowIcons::IMAGE_LOADING,
                        move || refresh.update(|n| *n += 1),
                        || false,
                        || false,
                        || "Refresh Git Log",
                        config,
                    ),
                ))
                .style(|s| {
                    s.min_height(30.0)
                        .width_full()
                        .gap(6.0)
                        .padding_horiz(6.0)
                        .items_center()
                }),
                label(move || state.with(|s| s.error.clone())).style(move |s| {
                    s.width_full()
                        .padding(12.0)
                        .apply_if(state.with(|s| s.error.is_empty()), |s| s.hide())
                }),
                label(|| "No commits match these filters.").style(move |s| {
                    s.padding(16.0)
                        .apply_if(!filtered.with(|r| r.is_empty()), |s| s.hide())
                }),
                log_rows,
            ))
            .style(|s| s.width_pct(50.0).height_full().flex_col()),
            // ── details ──
            stack((
                crate::widgets::sparrow_scroll(
                    dyn_stack(
                        move || detail.with(|d| file_tree(&d.files, &closed.get())),
                        move |file| {
                            (
                                selected.get_untracked(),
                                file.path.clone(),
                                file.directory,
                            )
                        },
                        move |file| {
                            let target = file.path.clone();
                            let selection = file.path.clone();
                            let directory = file.directory;
                            let level = file.level;
                            let count = file.count;
                            let revision = selected.get_untracked();
                            let split = split.clone();
                            let root = state.with_untracked(|s| s.root.clone());
                            let file_name = file
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let folder = file
                                .path
                                .parent()
                                .unwrap_or(Path::new(""))
                                .to_string_lossy()
                                .to_string();
                            let row_color = match file.status.as_str() {
                                "A" => SparrowColor::SOURCE_CONTROL_ADDED,
                                "D" => SparrowColor::SOURCE_CONTROL_REMOVED,
                                _ if directory => SparrowColor::PANEL_FOREGROUND,
                                _ => SparrowColor::SOURCE_CONTROL_MODIFIED,
                            };
                            let icon_path = file.path.clone();
                            let content = stack((
                                svg({
                                    move || {
                                        if directory {
                                            config.get().folder_svg(&icon_path).0
                                        } else {
                                            config.get().file_svg(&icon_path).0
                                        }
                                    }
                                })
                                .style(|s| s.size(14.0, 14.0)),
                                label(move || {
                                    if directory {
                                        format!("{file_name}  {count} files")
                                    } else {
                                        file_name.clone()
                                    }
                                })
                                .style(|s| s.text_ellipsis()),
                                label(move || {
                                    if directory {
                                        String::new()
                                    } else {
                                        folder.clone()
                                    }
                                })
                                .style(move |s| {
                                    s.min_width(0.0).text_ellipsis().color(
                                        config.get().color(SparrowColor::EDITOR_DIM),
                                    )
                                }),
                            ))
                            .style(|s| {
                                s.flex_grow(1.0_f32)
                                    .min_width(0.0)
                                    .items_center()
                                    .gap(6.0)
                                    .margin_left(2.0)
                            });
                            let activate = Rc::new(move || {
                                selected_file.set(Some(selection.clone()));
                                if directory {
                                    closed.update(|set| {
                                        if !set.remove(&selection) {
                                            set.insert(selection.clone());
                                        }
                                    });
                                }
                            });
                            let on_toggle = activate.clone();
                            let on_activate = activate.clone();
                            let selected_path = file.path.clone();
                            let expanded_path = file.path.clone();
                            tree_row(
                                level,
                                14.0,
                                || 24.0,
                                move || {
                                    !closed.with(|set| set.contains(&expanded_path))
                                },
                                move || directory,
                                false,
                                move || on_toggle(),
                                config,
                                create_rw_signal(false),
                                move || {
                                    selected_file.with(|selected| {
                                        selected.as_ref() == Some(&selected_path)
                                    })
                                },
                                true,
                                content,
                                move || on_activate(),
                            )
                            .on_double_click_stop(move |_| {
                                if !directory {
                                    split.open_revision_diff(
                                        root.join(&target),
                                        revision.clone(),
                                        root.clone(),
                                    );
                                }
                            })
                            .style(move |s| {
                                s.width_full()
                                    .padding_left(6.0)
                                    .padding_right(6.0)
                                    .color(config.get().color(row_color))
                            })
                        },
                    )
                    .style(|s| s.flex_col().width_full()),
                )
                .style(move |s| {
                    s.width_full()
                        .height_pct(50.0)
                        .min_height(40.0)
                        .border_bottom(1.0)
                        .border_color(
                            config.get().color(SparrowColor::SPARROW_BORDER),
                        )
                }),
                crate::widgets::sparrow_scroll(
                    label(move || {
                        detail.with(|d| {
                            if d.error.is_empty() {
                                d.message.clone()
                            } else {
                                d.error.clone()
                            }
                        })
                    })
                    .style(|s| s.width_full().padding(12.0)),
                )
                .style(|s| s.width_full().flex_grow(1.0_f32).min_height(0.0)),
            ))
            .style(move |s| {
                s.width_pct(26.0)
                    .height_full()
                    .flex_col()
                    .border_left(1.0)
                    .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
            }),
        ))
        .style(|s| s.width_full().flex_grow(1.0_f32).min_height(0.0)),
    ))
    .style(|s| s.absolute().size_full().flex_col().font_size(13.0))
}
