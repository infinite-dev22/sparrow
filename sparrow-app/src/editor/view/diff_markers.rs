//! Working-copy changes against HEAD, shared by the editor gutter and overview.

use std::ops::Range;

use floem::{
    View, ViewId,
    action::{add_overlay, remove_overlay},
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    kurbo::{Point, Rect},
    reactive::{SignalGet, SignalUpdate, SignalWith, create_memo, create_rw_signal},
    views::{
        Decorators,
        editor::{core::register::Clipboard, text::SystemClipboard},
        label, stack,
    },
};
use sparrow_core::{
    buffer::{diff::DiffLines, rope_text::RopeText},
    editor::EditType,
    selection::Selection,
};

use crate::{
    config::{color::SparrowColor, icon::SparrowIcons},
    doc::Doc,
    editor::{EditorData, location::EditorPosition},
    widgets::{
        IconButtonStyle, TextField, icon_button, m3_from_config, sparrow_scroll,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub lines: Range<usize>,
    original: Range<usize>,
    pub color: &'static str,
    pub description: &'static str,
}

pub(crate) fn hunks(doc: &Doc, changes: &im::Vector<DiffLines>) -> Vec<Hunk> {
    let head = doc.head_text();
    let buffer = doc.buffer.with_untracked(|buffer| buffer.text().clone());
    let mut old = 0;
    let mut new = 0;
    let mut result = Vec::new();
    let mut changes = changes.iter().peekable();
    while let Some(change) = changes.next() {
        let mut removed = 0;
        let mut added = 0;
        match change {
            DiffLines::Both(info) => {
                old = info.left.end;
                new = info.right.end;
                continue;
            }
            DiffLines::Left(range) => {
                removed = range.len();
                if let Some(DiffLines::Right(range)) = changes.peek() {
                    added = range.len();
                    changes.next();
                }
            }
            DiffLines::Right(range) => added = range.len(),
        }
        let original = old..old + removed;
        let lines = new..new + added;
        let (color, description) = if added == 0 {
            (
                SparrowColor::SOURCE_CONTROL_DELETION_MARKER,
                "Deleted lines",
            )
        } else if removed == 0 {
            let inserted = buffer.slice_to_cow(byte_range(&buffer, &lines));
            if inserted.contains([' ', '\t']) && inserted.trim().is_empty() {
                (SparrowColor::SOURCE_CONTROL_WHITESPACE, "Whitespace change")
            } else {
                (SparrowColor::SOURCE_CONTROL_ADDED, "Added lines")
            }
        } else if head.as_ref().is_some_and(|head| {
            let before = head.slice_to_cow(byte_range(head, &original));
            let after = buffer.slice_to_cow(byte_range(&buffer, &lines));
            before
                .chars()
                .filter(|c| !c.is_whitespace())
                .eq(after.chars().filter(|c| !c.is_whitespace()))
        }) {
            (SparrowColor::SOURCE_CONTROL_WHITESPACE, "Whitespace change")
        } else {
            (SparrowColor::SOURCE_CONTROL_MODIFIED, "Modified lines")
        };
        result.push(Hunk {
            lines,
            original,
            color,
            description,
        });
        old += removed;
        new += added;
    }
    result
}

fn byte_range(buffer: &impl RopeText, lines: &Range<usize>) -> Range<usize> {
    let offset = |line| {
        if line > buffer.last_line() {
            buffer.len()
        } else {
            buffer.offset_of_line(line)
        }
    };
    offset(lines.start)..offset(lines.end)
}

pub(crate) fn gutter_span(editor: &EditorData, hunk: &Hunk) -> (f64, f64) {
    let line_height =
        editor.common.config.get_untracked().editor.line_height() as f64;
    let last_line = editor
        .doc()
        .buffer
        .with_untracked(|buffer| buffer.last_line());
    let start = editor
        .editor
        .vline_of_line(hunk.lines.start.min(last_line))
        .0 as f64
        * line_height;
    if hunk.lines.is_empty() {
        let boundary = start
            + if hunk.lines.start > last_line {
                line_height
            } else {
                0.0
            };
        (boundary - 3.0, boundary + 3.0)
    } else {
        let end = if hunk.lines.end <= last_line {
            editor.editor.vline_of_line(hunk.lines.end).0 as f64 * line_height
        } else {
            editor.editor.vline_of_line(last_line).0 as f64 * line_height
                + line_height
        };
        (start, end.max(start + line_height))
    }
}

pub(crate) fn go_to_line(editor: &EditorData, line: usize) {
    let line = editor
        .doc()
        .buffer
        .with_untracked(|buffer| line.min(buffer.last_line()));
    editor.go_to_position(EditorPosition::Line(line), None, None);
    if let Some(view) = editor.editor.editor_view_id.get_untracked() {
        view.request_focus();
    }
}

pub(super) fn gutter_change_at(
    editor: &EditorData,
    bounds: Rect,
    point: Point,
) -> Option<(Vec<Hunk>, usize, f64)> {
    if !editor.kind.get_untracked().is_normal()
        || point.x
            < bounds.width() - crate::editor::gutter::CHANGE_MARKER_HIT_WIDTH - 1.0
        || point.x >= bounds.width() - 1.0
    {
        return None;
    }
    let doc = editor.doc();
    let changes = doc
        .head_changes()
        .with_untracked(|changes| hunks(&doc, changes));
    let viewport = editor.viewport().get_untracked();
    for (index, change) in changes.iter().enumerate() {
        let (top, bottom) = gutter_span(editor, change);
        let top = (top - viewport.y0 + 1.0).max(0.0);
        let bottom = (bottom - viewport.y0 - 1.0).min(viewport.height());
        if point.y >= top && point.y < bottom {
            return Some((changes, index, bottom));
        }
    }
    None
}

pub(super) fn show_hunk_popover(
    editor: &EditorData,
    hunks: Vec<Hunk>,
    index: usize,
    anchor: Point,
) {
    let doc = editor.doc();
    let Some(path) = doc
        .content
        .with_untracked(|content| content.path().cloned())
    else {
        return;
    };
    let Some(head) = doc.head_text() else { return };
    let revision = doc.rev();
    let editor = editor.clone();
    let config = editor.common.config;
    let window_size = editor.common.window_common.size;
    let restore = editor.common.window_common.app_view_id.get_untracked();

    add_overlay(Point::ZERO, move |overlay| {
        let selected = create_rw_signal(index);
        let popup_focus = create_rw_signal(None::<ViewId>);
        let message = create_rw_signal(String::new());
        let status = create_rw_signal(String::new());
        let busy = create_rw_signal(false);
        let close = move || {
            remove_overlay(overlay);
            restore.request_focus();
        };
        let original = create_memo({
            let hunks = hunks.clone();
            let head = head.clone();
            move |_| {
                head.slice_to_cow(byte_range(&head, &hunks[selected.get()].original))
                    .into_owned()
            }
        });
        let move_selection = {
            let editor = editor.clone();
            let hunks = hunks.clone();
            move |index: usize| {
                selected.set(index);
                go_to_line(&editor, hunks[index].lines.start);
                if let Some(view) = popup_focus.get_untracked() {
                    view.request_focus();
                }
            }
        };
        let hunks_len = hunks.len();
        let navigate = move |step: isize| {
            let action = move_selection.clone();
            move || {
                if let Some(index) =
                    selected.get_untracked().checked_add_signed(step)
                    && index < hunks_len
                {
                    action(index);
                }
            }
        };
        let button = move |icon, title| {
            icon_button(
                move || icon,
                move || title,
                config,
                || IconButtonStyle {
                    size: Some(26.0),
                    icon_size: Some(14.0),
                    ..Default::default()
                },
            )
        };
        let previous = navigate(-1);
        let next = navigate(1);
        let compare = editor.common.internal_command;
        let commit = {
            let doc = doc.clone();
            let hunks = hunks.clone();
            let head = head.clone();
            let path = path.clone();
            let common = editor.common.clone();
            move |message: String| {
                if message.trim().is_empty() || busy.get_untracked() {
                    return;
                }
                if !common.workspace.kind.is_local() {
                    status.set(
                        "Open a local Git project to commit this change.".into(),
                    );
                    return;
                }
                if doc.rev() != revision
                    || !doc.head_text().is_some_and(|current| current.ptr_eq(&head))
                {
                    status.set(
                        "The change moved. Reopen its gutter marker and retry."
                            .into(),
                    );
                    return;
                }
                if !doc.is_pristine() {
                    status
                        .set("Save the file before committing this change.".into());
                    return;
                }
                let hunk = &hunks[selected.get_untracked()];
                let text = doc.buffer.with_untracked(|buffer| buffer.text().clone());
                let replacement = text.slice_to_cow(byte_range(&text, &hunk.lines));
                let range = byte_range(&head, &hunk.original);
                let old = head.to_string();
                let mut content = old.clone();
                content.replace_range(range, &replacement);
                let worktree = text.to_string();
                let path = path.clone();
                busy.set(true);
                status.set("Committing…".into());
                let doc = doc.clone();
                let proxy = common.proxy.clone();
                let send = floem::ext_event::create_ext_action(
                    common.scope,
                    move |result| {
                        let _ = busy.try_update(|busy| *busy = false);
                        match result {
                            Ok(_) => {
                                doc.retrieve_head();
                                proxy.notification(sparrow_rpc::proxy::ProxyNotification::GitRefresh {});
                                if status.try_update(|_| {}).is_some() {
                                    close();
                                }
                            }
                            Err(error) => {
                                let _ = status.try_update(|status| *status = error);
                            }
                        }
                    },
                );
                std::thread::spawn(move || {
                    send(sparrow_proxy::dispatch::commit_hunk(
                        &path, &old, &worktree, &content, &message,
                    ));
                });
            }
        };
        let submit = commit.clone();
        let (commit_field, commit_input) = TextField::new(message)
            .placeholder("Commit this change")
            .colors(move || m3_from_config(config))
            .disabled(move || busy.get())
            .on_submit(move |message| submit(message))
            .on_input_event(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event
                    && key.key.logical_key == Key::Named(NamedKey::Escape)
                {
                    crate::widgets::modal_focus::note_popup_escape();
                    close();
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            })
            .build_with_input_id();
        let revert = {
            let doc = doc.clone();
            move || {
                let index = selected.get_untracked();
                if doc.rev() == revision
                    && doc.head_text().is_some_and(|current| current.ptr_eq(&head))
                {
                    let range = doc.buffer.with_untracked(|buffer| {
                        byte_range(buffer, &hunks[index].lines)
                    });
                    let original = original.get_untracked();
                    doc.do_raw_edit(
                        &[(
                            Selection::region(range.start, range.end),
                            original.as_str(),
                        )],
                        EditType::Other,
                    );
                }
                close();
            }
        };
        let panel = stack((
            stack((
                button(SparrowIcons::FOLD_UP, "Previous change")
                    .on_click_stop(move |_| previous())
                    .disabled(move || selected.get() == 0),
                button(SparrowIcons::FOLD_DOWN, "Next change")
                    .on_click_stop(move |_| next())
                    .disabled(move || selected.get() + 1 >= hunks_len),
                button(SparrowIcons::WINDOW_RESTORE, "Revert this change")
                    .on_click_stop(move |_| revert()),
                button(SparrowIcons::SCM_DIFF_MODIFIED, "Compare file with HEAD")
                    .on_click_stop(move |_| {
                        close();
                        compare.send(
                            crate::command::InternalCommand::OpenFileChanges {
                                path: path.clone(),
                            },
                        );
                    }),
                button(SparrowIcons::LOGCAT_COPY, "Copy original lines")
                    .on_click_stop(move |_| {
                        SystemClipboard::new().put_string(&original.get_untracked());
                    })
                    .disabled(move || original.with(String::is_empty)),
                commit_field
                    .style(|s| s.flex_basis(0).flex_grow(1.0_f32).min_width(85.0)),
                button(SparrowIcons::START, "Commit selected change")
                    .on_click_stop(move |_| commit(message.get_untracked()))
                    .disabled(move || {
                        busy.get() || message.with(|text| text.trim().is_empty())
                    }),
                button(SparrowIcons::CLOSE, "Close change preview")
                    .on_click_stop(move |_| close()),
            ))
            .style(move |s| {
                let config = config.get();
                s.width_full()
                    .items_center()
                    .gap(2.0)
                    .padding(4.0)
                    .border_bottom(1.0)
                    .border_color(config.color(SparrowColor::SPARROW_BORDER))
            }),
            label(move || status.get()).style(move |s| {
                s.padding_horiz(8.0)
                    .padding_vert(4.0)
                    .width_full()
                    .text_overflow(floem::style::TextOverflow::Wrap)
                    .apply_if(status.with(String::is_empty), |s| s.hide())
            }),
            sparrow_scroll(
                label(move || {
                    let text = original.get();
                    if text.is_empty() {
                        "No original lines".into()
                    } else {
                        text
                    }
                })
                .style(move |s| {
                    let config = config.get();
                    s.padding(8.0)
                        .font_family(config.editor.font_family.clone())
                        .font_size(config.editor.font_size() as f32)
                        .selectable(true)
                }),
            )
            .style(|s| s.width_full().max_height(106.0)),
        ))
        .on_event_stop(EventListener::PointerDown, |_| {})
        .style(move |s| {
            let bounds = window_size.get();
            let width = (bounds.width - 16.0).clamp(0.0, 520.0);
            let config = config.get();
            s.absolute()
                .inset_left(
                    anchor.x.clamp(0.0, (bounds.width - width - 8.0).max(0.0)),
                )
                .inset_top(anchor.y.clamp(0.0, (bounds.height - 150.0).max(0.0)))
                .width(width)
                .flex_col()
                .border(1.0)
                .border_radius(6.0)
                .border_color(config.color(SparrowColor::SPARROW_BORDER))
                .background(config.color(SparrowColor::PANEL_BACKGROUND))
                .color(config.color(SparrowColor::EDITOR_FOREGROUND))
                .box_shadow_blur(10.0)
                .box_shadow_color(
                    config.color(SparrowColor::SPARROW_DROPDOWN_SHADOW),
                )
        });
        let view = stack((panel,))
            .keyboard_navigable()
            .on_event_stop(EventListener::PointerDown, move |_| close())
            .on_event_stop(EventListener::WindowLostFocus, move |_| {
                remove_overlay(overlay)
            })
            .on_event(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event
                    && key.key.logical_key == Key::Named(NamedKey::Escape)
                {
                    crate::widgets::modal_focus::note_popup_escape();
                    close();
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            })
            .style(move |s| {
                let bounds = window_size.get();
                s.absolute().size(bounds.width, bounds.height).z_index(1000)
            });
        popup_focus.set(Some(view.id()));
        commit_input.request_focus();
        view
    });
}
