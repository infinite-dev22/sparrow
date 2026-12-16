use lapce_xi_rope::Transformer;

use floem::reactive::{SignalGet, SignalUpdate, SignalWith, batch};
use sparrow_core::{
    buffer::rope_text::RopeText, cursor::CursorMode, editor::EditType,
    mode::VisualMode, selection::Selection, syntax::MoveDirection,
};

use super::EditorData;

#[derive(Clone, Copy)]
pub(crate) enum DartMove {
    Statement,
    Element,
}

impl EditorData {
    pub(crate) fn move_dart_syntax(&self, kind: DartMove, direction: MoveDirection) {
        let doc = self.doc();
        let mut cursor = self.cursor().get_untracked();
        let text = self.rope_text();
        let selection = match &cursor.mode {
            CursorMode::Normal(offset) => *offset..*offset,
            CursorMode::Insert(selection) if selection.regions().len() == 1 => {
                selection.min_offset()..selection.max_offset()
            }
            CursorMode::Visual { mode, .. } if *mode != VisualMode::Blockwise => {
                let selection = cursor.edit_selection(&text);
                selection.min_offset()..selection.max_offset()
            }
            _ => return,
        };
        let revision = doc.rev();
        let plan = doc.syntax.with_untracked(|syntax| {
            if syntax.rev != revision {
                return None;
            }
            match kind {
                DartMove::Statement => {
                    syntax.dart_statement_move(selection, direction)
                }
                DartMove::Element => syntax.dart_element_move(selection, direction),
            }
        });
        let Some(plan) = plan else {
            return;
        };
        let (source, peer) = match direction {
            MoveDirection::Earlier => (&plan.later, &plan.earlier),
            MoveDirection::Later => (&plan.earlier, &plan.later),
        };
        let ending_len = match kind {
            DartMove::Statement => {
                text.offset_of_line(text.line_of_offset(peer.end) + 1) - peer.end
            }
            DartMove::Element => 0,
        };
        let line_ending = doc.line_ending();
        let before = cursor.mode.clone();

        let earlier = text.slice_to_cow(plan.earlier.clone());
        let later = text.slice_to_cow(plan.later.clone());
        batch(|| {
            if let Some(delta) = doc.do_raw_edit(
                &[
                    (
                        Selection::region(plan.earlier.start, plan.earlier.end),
                        later.as_ref(),
                    ),
                    (
                        Selection::region(plan.later.start, plan.later.end),
                        earlier.as_ref(),
                    ),
                ],
                EditType::MoveLine,
            ) {
                let destination =
                    Transformer::new(&delta.1).transform(peer.start, false);
                let to_destination = |offset: usize| {
                    let relative = offset.saturating_sub(source.start);
                    let prefix_end = source.start + relative.min(source.len());
                    let prefix = text.text().slice(source.start..prefix_end);
                    let trailing =
                        relative.saturating_sub(source.len()).min(ending_len);
                    destination + line_ending.normalize(&prefix).len() + trailing
                };

                cursor.mode = match &before {
                    CursorMode::Normal(offset) => {
                        CursorMode::Normal(to_destination(*offset))
                    }
                    CursorMode::Insert(selection) => {
                        let region = selection.first().expect("single selection");
                        CursorMode::Insert(Selection::region(
                            to_destination(region.start),
                            to_destination(region.end),
                        ))
                    }
                    CursorMode::Visual { start, end, mode } => CursorMode::Visual {
                        start: to_destination(*start),
                        end: to_destination(*end),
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
            }
        });
    }
}
