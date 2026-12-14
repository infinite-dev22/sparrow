use floem::reactive::{SignalGet, SignalUpdate, SignalWith, batch};
use sparrow_core::{
    buffer::rope_text::RopeText, cursor::CursorMode, editor::EditType,
    mode::VisualMode, selection::Selection, syntax::BlockComment,
};

use super::EditorData;

impl EditorData {
    pub(crate) fn toggle_dart_block_comment(&self) {
        let doc = self.doc();
        let text = self.rope_text();
        let mut cursor = self.cursor().get_untracked();
        let before = cursor.mode.clone();
        let selection = match &before {
            CursorMode::Normal(offset) => *offset..*offset,
            CursorMode::Insert(selection) if selection.regions().len() == 1 => {
                selection.min_offset()..selection.max_offset()
            }
            CursorMode::Visual {
                start,
                end,
                mode: VisualMode::Linewise,
            } => {
                text.offset_of_line(text.line_of_offset(*start.min(end)))
                    ..text
                        .line_end_offset(text.line_of_offset(*start.max(end)), true)
            }
            CursorMode::Visual {
                mode: VisualMode::Normal,
                ..
            } => {
                let selection = cursor.edit_selection(&text);
                selection.min_offset()..selection.max_offset()
            }
            _ => return,
        };
        let Some(plan) = doc.syntax.with_untracked(|syntax| {
            (syntax.rev == doc.rev())
                .then(|| syntax.dart_block_comment(selection))
                .flatten()
        }) else {
            return;
        };
        let edits = match &plan {
            BlockComment::Wrap(span) if span.is_empty() => {
                vec![(Selection::caret(span.start), "/**/")]
            }
            BlockComment::Wrap(span) => vec![
                (Selection::caret(span.start), "/*"),
                (Selection::caret(span.end), "*/"),
            ],
            BlockComment::Unwrap(span) => vec![
                (Selection::region(span.start, span.start + 2), ""),
                (Selection::region(span.end - 2, span.end), ""),
            ],
        };
        let map = |offset: usize| match &plan {
            BlockComment::Wrap(span) => {
                offset
                    + 2 * usize::from(offset >= span.start)
                    + 2 * usize::from(offset > span.end)
            }
            BlockComment::Unwrap(span) => {
                offset
                    - offset.saturating_sub(span.start).min(2)
                    - offset.saturating_sub(span.end - 2).min(2)
            }
        };
        batch(|| {
            let Some(delta) = doc.do_raw_edit(&edits, EditType::ToggleComment)
            else {
                return;
            };
            cursor.mode = match &before {
                CursorMode::Normal(offset) => CursorMode::Normal(map(*offset)),
                CursorMode::Insert(selection) => {
                    let region = selection.first().expect("single selection");
                    CursorMode::Insert(Selection::region(
                        map(region.start),
                        map(region.end),
                    ))
                }
                CursorMode::Visual { start, end, mode } => CursorMode::Visual {
                    start: map(*start),
                    end: map(*end),
                    mode: *mode,
                },
            };
            cursor.horiz = None;
            doc.buffer.update(|buffer| {
                buffer.set_cursor_before(before);
                buffer.set_cursor_after(cursor.mode.clone());
            });
            self.cursor().set(cursor);
            self.snippet.set(None);
            self.cancel_completion();
            self.cancel_inline_completion();
            self.cancel_signature_help();
            self.apply_deltas(&[delta]);
        });
    }
}
