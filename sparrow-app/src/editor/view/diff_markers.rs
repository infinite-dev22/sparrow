//! Working-copy changes against HEAD, shared by the editor gutter and overview.

use std::{cell::RefCell, ops::Range};

use floem::{
    IntoView, View, ViewId,
    action::{add_overlay, remove_overlay, set_ime_allowed},
    context::EventCx,
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    kurbo::{Point, Rect},
    reactive::{
        RwSignal, SignalGet, SignalUpdate, SignalWith, create_memo, create_rw_signal,
    },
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
use sparrow_proxy::dispatch::{HunkCommitMode, commit_hunk};

struct HunkPopover {
    window: ViewId,
    overlay: ViewId,
    focus: RwSignal<Focus>,
    previous_focus: Focus,
    ime_allowed: RwSignal<bool>,
    previous_ime: bool,
}

thread_local! {
    static HUNK_POPOVER: RefCell<Option<HunkPopover>> = const { RefCell::new(None) };
}

fn close_hunk_popover(
    restore_keyboard: bool,
    matches: impl FnOnce(&HunkPopover) -> bool,
) -> bool {
    let popup = HUNK_POPOVER.with(|active| {
        let mut active = active.borrow_mut();
        if active.as_ref().is_some_and(matches) {
            active.take()
        } else {
            None
        }
    });
    let Some(popup) = popup else { return false };
    remove_overlay(popup.overlay);
    if popup.focus.try_get_untracked() == Some(Focus::None) {
        popup.ime_allowed.set(popup.previous_ime);
        set_ime_allowed(popup.previous_ime);
        popup.focus.set(popup.previous_focus);
    }
    if restore_keyboard {
        popup.window.request_focus();
    }
    true
}

pub(crate) fn dismiss_hunk_popover(window: ViewId) -> bool {
    close_hunk_popover(true, |popup| popup.window == window)
}

pub(crate) fn hunk_popover_is_open(window: ViewId) -> bool {
    HUNK_POPOVER.with(|active| {
        active
            .borrow()
            .as_ref()
            .is_some_and(|popup| popup.window == window)
    })
}

struct CommitFieldHitTarget {
    id: ViewId,
    input: ViewId,
}

impl View for CommitFieldHitTarget {
    fn id(&self) -> ViewId {
        self.id
    }

    fn event_before_children(
        &mut self,
        _: &mut EventCx,
        event: &Event,
    ) -> EventPropagation {
        match event {
            Event::PointerDown(pointer) | Event::PointerUp(pointer)
                if pointer.button.is_primary() =>
            {
                self.input.request_focus();
            }
            _ => {}
        }
        EventPropagation::Continue
    }
}

use crate::{
    config::{color::SparrowColor, icon::SparrowIcons},
    doc::Doc,
    editor::{EditorData, location::EditorPosition},
    widgets::{
        IconButtonStyle, M3Checkbox, TextField, icon_button, m3_from_config,
        sparrow_scroll,
    },
    window_tab::Focus,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub lines: Range<usize>,
    original: Range<usize>,
    pub color: &'static str,
    pub description: &'static str,
}

/// Pair the old and new line ranges of each change. An empty range anchors
/// an insertion or deletion on the side where it has no lines.
pub(crate) fn changed_ranges<'a>(
    changes: impl Iterator<Item = &'a DiffLines> + 'a,
) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + 'a {
    let mut old = 0;
    let mut new = 0;
    let mut changes = changes.peekable();
    std::iter::from_fn(move || {
        loop {
            let (removed, added) = match changes.next()? {
                DiffLines::Both(info) => {
                    old = info.left.end;
                    new = info.right.end;
                    continue;
                }
                DiffLines::Left(range) => {
                    // The diff engine represents a replacement as Left then Right.
                    let added =
                        if let Some(DiffLines::Right(inserted)) = changes.peek() {
                            let len = inserted.len();
                            changes.next();
                            len
                        } else {
                            0
                        };
                    (range.len(), added)
                }
                DiffLines::Right(range) => (0, range.len()),
            };
            let original = old..old + removed;
            let lines = new..new + added;
            old = original.end;
            new = lines.end;
            return Some((original, lines));
        }
    })
}

pub(crate) fn hunks(doc: &Doc, changes: &im::Vector<DiffLines>) -> Vec<Hunk> {
    let head = doc.head_text();
    let buffer = doc.buffer.with_untracked(|buffer| buffer.text().clone());
    let mut result = Vec::new();
    for (original, lines) in changed_ranges(changes.iter()) {
        let (color, description) = if lines.is_empty() {
            (
                SparrowColor::SOURCE_CONTROL_DELETION_MARKER,
                "Deleted lines",
            )
        } else if original.is_empty() {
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
    let head_commit = doc.head_commit_id();
    let revision = doc.rev();
    let editor = editor.clone();
    let config = editor.common.config;
    let window_size = editor.common.window_common.size;
    let restore = editor.common.window_common.app_view_id.get_untracked();
    dismiss_hunk_popover(restore);
    let focus = editor.common.focus;
    let ime_allowed = editor.common.window_common.ime_allowed;
    let previous_focus = focus.get_untracked();
    let previous_ime = ime_allowed.get_untracked();
    // Floem's single-line field receives printable keys through KeyDown.
    // Pause the code editor's native IME while the overlay owns keyboard input.
    focus.set(Focus::None);
    ime_allowed.set(false);
    set_ime_allowed(false);

    let overlay = add_overlay(Point::ZERO, move |overlay| {
        let selected = create_rw_signal(index);
        let popup_focus = create_rw_signal(None::<ViewId>);
        let message = create_rw_signal(String::new());
        let status = create_rw_signal(String::new());
        let busy = create_rw_signal(false);
        let amend = create_rw_signal(false);
        let can_amend =
            head_commit.is_some() && editor.common.workspace.kind.is_local();
        let close = move || {
            close_hunk_popover(true, |popup| popup.overlay == overlay);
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
                let amending = amend.get_untracked();
                if (!amending && message.trim().is_empty()) || busy.get_untracked() {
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
                let amend_tip = if amending {
                    let Some(tip) = head_commit.clone() else {
                        return;
                    };
                    Some(tip)
                } else {
                    None
                };
                busy.set(true);
                status.set(
                    if amending {
                        "Amending…"
                    } else {
                        "Committing…"
                    }
                    .into(),
                );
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
                    let mode = match amend_tip.as_deref() {
                        Some(expected_tip) => HunkCommitMode::Amend { expected_tip },
                        None => HunkCommitMode::Commit,
                    };
                    send(commit_hunk(
                        &path, &old, &worktree, &content, &message, mode,
                    ));
                });
            }
        };
        let submit = commit.clone();
        let (commit_field, input) = TextField::new(message)
            .placeholder("Commit message")
            .colors(move || m3_from_config(config))
            .disabled(move || busy.get())
            .on_submit(submit)
            .build_with_input_id();
        let field = ViewId::new();
        field.set_children([commit_field.into_view()]);
        let commit_field = CommitFieldHitTarget { id: field, input };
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
                        SystemClipboard::new().put_string(original.get_untracked());
                    })
                    .disabled(move || original.with(String::is_empty)),
                commit_field
                    .style(|s| s.flex_basis(0).flex_grow(1.0_f32).min_width(85.0)),
                M3Checkbox::new(move || amend.get())
                    .compact()
                    .label(|| "Amend")
                    .config(config)
                    .disabled(move || !can_amend || busy.get())
                    .on_change(move |checked| {
                        amend.set(checked);
                        if let Some(view) = popup_focus.get_untracked() {
                            view.request_focus();
                        }
                    })
                    .into_view(),
                icon_button(
                    || SparrowIcons::START,
                    move || if amend.get() {
                        "Amend with selected change (blank message keeps the original)"
                    } else {
                        "Commit selected change"
                    },
                    config,
                    || IconButtonStyle {
                        size: Some(26.0),
                        icon_size: Some(14.0),
                        ..Default::default()
                    },
                )
                    .on_click_stop(move |_| commit(message.get_untracked()))
                    .disabled(move || {
                        busy.get() || (!amend.get() && message.with(|text| text.trim().is_empty()))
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
            .on_event_cont(EventListener::WindowLostFocus, move |_| {
                close_hunk_popover(false, |popup| popup.overlay == overlay);
            })
            .on_event_cont(EventListener::WindowClosed, move |_| {
                close_hunk_popover(false, |popup| popup.overlay == overlay);
            })
            .on_event(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event
                    && key.key.logical_key == Key::Named(NamedKey::Escape)
                {
                    crate::widgets::modal_focus::note_popup_escape();
                    close();
                }
                EventPropagation::Stop
            })
            .style(move |s| {
                let bounds = window_size.get();
                s.absolute().size(bounds.width, bounds.height).z_index(1000)
            });
        popup_focus.set(Some(view.id()));
        view.id().request_focus();
        view
    });
    HUNK_POPOVER.with(|active| {
        *active.borrow_mut() = Some(HunkPopover {
            window: restore,
            overlay,
            focus,
            previous_focus,
            ime_allowed,
            previous_ime,
        });
    });
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicU64};

    use lapce_xi_rope::Rope;
    use sparrow_core::buffer::diff::rope_diff;

    use super::*;

    fn ranges(
        old: &str,
        new: &str,
        context: Option<usize>,
    ) -> Vec<(Range<usize>, Range<usize>)> {
        let changes = rope_diff(
            Rope::from(old),
            Rope::from(new),
            0,
            Arc::new(AtomicU64::new(0)),
            context,
        )
        .unwrap();
        changed_ranges(changes.iter()).collect()
    }

    #[test]
    fn pairs_replacements_and_keeps_both_sides_aligned_across_folded_context() {
        let old = "a\nb\nc\nold\nd\ne\nf\ndeleted";
        let new = "added\na\nb\nc\nnew1\nnew2\nd\ne\nf";
        for context in [None, Some(1)] {
            assert_eq!(
                ranges(old, new, context),
                [(0..0, 0..1), (3..4, 4..6), (7..8, 9..9)]
            );
        }
    }

    #[test]
    fn handles_no_changes_and_empty_sides() {
        assert!(ranges("same\n", "same\n", None).is_empty());
        assert!(ranges("", "", None).is_empty());
        assert_eq!(ranges("", "a\nb", None), [(0..0, 0..2)]);
        assert_eq!(ranges("a\nb", "", None), [(0..2, 0..0)]);
    }
}
