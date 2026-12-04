//! Changed and unversioned file lists and their context menus.

use crate::widgets::popup_menu::show_context_menu;
use crate::widgets::popup_menu::{Menu, MenuItem};
use std::path::PathBuf;

use floem::{
    View,
    event::{Event, EventListener},
    reactive::{SignalGet, SignalUpdate, SignalWith},
    style::{CursorStyle, Style},
    views::{Decorators, dyn_stack, label, stack, svg},
};
use sparrow_rpc::source_control::FileDiff;

use super::commit_colors;
use crate::{
    command::{
        CommandKind, InternalCommand, SparrowCommand, SparrowWorkbenchCommand,
    },
    config::color::SparrowColor,
    source_control::SourceControlData,
};

pub(super) fn file_diffs_view(
    source_control: SourceControlData,
    unversioned: bool,
) -> impl View {
    let file_diffs = source_control.file_diffs;
    let untracked = source_control.untracked;
    let config = source_control.common.config;
    let workspace = source_control.common.workspace.clone();
    let sparrow_command = source_control.common.sparrow_command;
    let internal_command = source_control.common.internal_command;

    let view_fn = move |(path, diff): (PathBuf, FileDiff)| {
        let full_path = path.clone();
        let selection_path = full_path.clone();
        let diff_for_menu = diff.clone();
        let path_for_click = full_path.clone();

        let path = if let Some(workspace_path) = workspace.path.as_ref() {
            path.strip_prefix(workspace_path)
                .unwrap_or(&full_path)
                .to_path_buf()
        } else {
            path
        };
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let folder = path
            .parent()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let style_path = path.clone();
        let status_color = if unversioned {
            SparrowColor::SOURCE_CONTROL_UNTRACKED
        } else {
            match diff {
                FileDiff::Added(_) => SparrowColor::SOURCE_CONTROL_ADDED,
                FileDiff::Deleted(_) => SparrowColor::SOURCE_CONTROL_REMOVED,
                FileDiff::Modified(_) | FileDiff::Renamed(_, _) => {
                    SparrowColor::SOURCE_CONTROL_MODIFIED
                }
            }
        };
        stack((
            crate::widgets::M3Checkbox::new(move || {
                file_diffs.with(|diffs| {
                    diffs.get(&selection_path).is_some_and(|(_, checked)| *checked)
                })
            })
            .compact()
            .config(config)
            .colors(move || commit_colors(config))
            .on_change(move |selected| {
                file_diffs.update(|diffs| {
                    if let Some((_, checked)) = diffs.get_mut(&full_path) {
                        *checked = selected;
                    }
                });
            })
            .into_view(),
            svg(move || config.get().file_svg(&path).0).style(move |s| {
                let config = config.get();
                let size = config.ui.icon_size() as f32;
                let color = config.file_svg(&style_path).1;
                s.min_width(size)
                    .size(size, size)
                    .flex_shrink(0.0_f32)
                    .apply_opt(color, Style::color)
            }),
            label(move || file_name.clone()).style(move |s| {
                s.text_ellipsis()
                    .min_width(0.0)
                    .max_width_pct(75.0)
                    .color(config.get().color(status_color))
                    .selectable(false)
            }),
            label(move || folder.clone()).style(move |s| {
                s.text_ellipsis()
                    .flex_grow(1.0f32)
                    .flex_basis(0.0)
                    .color(config.get().color(SparrowColor::EDITOR_DIM))
                    .min_width(0.0)
                    .selectable(false)
            }),

        ))
        .on_click_stop(move |_| {
            internal_command.send(InternalCommand::OpenFileChanges {
                path: path_for_click.clone(),
            });
        })
        .on_event_cont(EventListener::PointerDown, move |event| {
            let diff_for_menu = diff_for_menu.clone();

            let discard = move || {
                sparrow_command.send(SparrowCommand {
                    kind: CommandKind::Workbench(
                        SparrowWorkbenchCommand::SourceControlDiscardTargetFileChanges,
                    ),
                    data: Some(serde_json::json!(diff_for_menu.clone())),
                });
            };

            if let Event::PointerDown(pointer_event) = event {
                if pointer_event.button.is_secondary() {
                    let menu = Menu::new("")
                        .entry(MenuItem::new("Discard Changes").action(discard));
                    show_context_menu(menu, None);
                }
            }
        })
        .style(move |s| {
            let config = config.get();
            s.height(24.0)
                .flex_shrink(0.0_f32)
                .padding_left(40.0)
                .padding_right(12.0)
                .gap(5.0)
                .width_full()
                .min_width(0.0)
                .border_radius(4.0)
                .items_center()
                .cursor(CursorStyle::Pointer)
                .hover(|s| {
                    s.background(config.color(SparrowColor::PANEL_HOVERED_BACKGROUND))
                })
        })
    };

    dyn_stack(
        move || {
            untracked.with(|untracked| {
                file_diffs.with(|diffs| {
                    diffs
                        .iter()
                        .filter(|(_, (diff, _))| {
                            untracked.contains(diff.path()) == unversioned
                        })
                        .map(|(path, (diff, _))| (path.clone(), diff.clone()))
                        .collect::<Vec<_>>()
                })
            })
        },
        |(path, diff)| (path.clone(), diff.clone()),
        view_fn,
    )
    .style(|s| s.flex_col().width_full().min_width(0.0))
}
