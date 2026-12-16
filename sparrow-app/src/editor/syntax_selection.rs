use std::ops::Range;

use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use sparrow_core::{
    buffer::rope_text::RopeText,
    cursor::{Cursor, CursorMode},
    mode::VisualMode,
    selection::{SelRegion, Selection},
    syntax::Syntax,
};
use sparrow_rpc::buffer::BufferId;

use super::EditorData;

#[derive(Debug, Default)]
pub(super) struct SelectionHistory {
    sequence: Option<SelectionSequence>,
}

#[derive(Debug)]
struct SelectionSequence {
    document: (BufferId, u64),
    current: CursorMode,
    previous: Vec<CursorMode>,
}

impl SelectionHistory {
    fn apply(
        &mut self,
        document: (BufferId, u64),
        mode: &CursorMode,
        extend: bool,
        expand: impl FnOnce() -> CursorMode,
    ) -> Option<CursorMode> {
        if self.sequence.as_ref().is_some_and(|sequence| {
            sequence.document != document || &sequence.current != mode
        }) {
            self.sequence = None;
        }
        if !extend {
            let sequence = self.sequence.as_mut()?;
            let previous = sequence.previous.pop()?;
            sequence.current = previous.clone();
            return Some(previous);
        }

        let expanded = expand();
        if &expanded == mode {
            return None;
        }
        let sequence = self.sequence.get_or_insert_with(|| SelectionSequence {
            document,
            current: mode.clone(),
            previous: Vec::new(),
        });
        sequence.previous.push(mode.clone());
        sequence.current = expanded.clone();
        Some(expanded)
    }
}

impl EditorData {
    pub(super) fn select_syntax(&self, extend: bool) {
        let doc = self.doc();
        let rev = doc.rev();
        let mut cursor = self.cursor().get_untracked();
        let next = self.syntax_selection.try_update(|history| {
            history.apply((doc.buffer_id, rev), &cursor.mode, extend, || {
                let text = self.rope_text();
                doc.syntax.with_untracked(|syntax| {
                    let syntax = (syntax.rev == rev).then_some(syntax);
                    expanded_mode(&cursor, &text, syntax)
                })
            })
        });
        if let Some(Some(mode)) = next {
            cursor.mode = mode;
            cursor.horiz = None;
            self.cursor().set(cursor);
            self.cancel_completion();
            self.cancel_inline_completion();
            self.cancel_signature_help();
        }
    }
}

fn expanded_mode(
    cursor: &Cursor,
    text: &impl RopeText,
    syntax: Option<&Syntax>,
) -> CursorMode {
    let selection = match cursor.mode {
        CursorMode::Normal(offset) => Selection::caret(offset),
        _ => cursor.edit_selection(text),
    };
    let mut expanded = Selection::new();
    let primary = selection.last_inserted();
    // Expand the primary region last so it remains the active caret.
    for region in selection
        .regions()
        .iter()
        .filter(|region| primary.is_none_or(|active| !std::ptr::eq(*region, active)))
        .chain(primary)
    {
        let current = region.min()..region.max();
        let range = expand_range(text, syntax, current);
        let (start, end) = if region.start <= region.end {
            (range.start, range.end)
        } else {
            (range.end, range.start)
        };
        expanded.add_region(SelRegion::new(start, end, region.horiz));
    }

    if expanded == selection {
        return cursor.mode.clone();
    }

    if cursor.is_insert() {
        CursorMode::Insert(expanded)
    } else if let Some(region) = expanded.first() {
        let start = region.min();
        let end = text.prev_grapheme_offset(region.max(), 1, start);
        let (start, end) = match cursor.mode {
            CursorMode::Visual {
                start: anchor,
                end: caret,
                ..
            } if anchor > caret => (end, start),
            _ => (start, end),
        };
        CursorMode::Visual {
            start,
            end,
            mode: VisualMode::Normal,
        }
    } else {
        cursor.mode.clone()
    }
}

fn expand_range(
    text: &impl RopeText,
    syntax: Option<&Syntax>,
    current: Range<usize>,
) -> Range<usize> {
    if let Some(enclosing) =
        syntax.and_then(|syntax| syntax.expand_selection(current.clone()))
    {
        return enclosing;
    }
    if current.is_empty() {
        let (start, end) = text.select_word(current.start);
        if start < end && start <= current.start && current.start <= end {
            return start..end;
        }
    }

    let start_line = text.line_of_offset(current.start);
    let end_line =
        text.line_of_offset(current.start.max(current.end.saturating_sub(1)));
    let line_range =
        text.offset_of_line(start_line)..text.offset_of_line(end_line + 1);
    if line_range.start <= current.start
        && line_range.end >= current.end
        && line_range != current
    {
        line_range
    } else {
        0..text.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lapce_xi_rope::Rope;
    use sparrow_core::language::SparrowLanguage;

    #[test]
    fn restores_the_original_selection_and_discards_incompatible_history() {
        let document = (BufferId::next(), 5);
        let original = CursorMode::Insert(Selection::region(4, 2));
        let expanded = CursorMode::Insert(Selection::region(7, 0));
        let mut history = SelectionHistory::default();
        assert_eq!(
            history.apply(document, &original, true, || expanded.clone()),
            Some(expanded.clone()),
        );
        assert_eq!(
            history.apply(document, &expanded, false, || unreachable!()),
            Some(original.clone()),
        );
        history.apply(document, &original, true, || expanded.clone());
        assert_eq!(
            history.apply(document, &original, false, || unreachable!()),
            None
        );
        history.apply(document, &original, true, || expanded.clone());
        assert_eq!(
            history.apply((document.0, 6), &expanded, false, || unreachable!()),
            None,
        );
    }

    #[test]
    fn falls_back_to_word_line_and_document_without_a_parser() {
        let source = Rope::from("  café();\nnext();\n");
        let word = expand_range(&source, None, 4..4);
        assert_eq!(word, 2..7);
        let line = expand_range(&source, None, word);
        assert_eq!(line, 0..11);
        assert_eq!(expand_range(&source, None, line), 0..source.len());
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn expands_through_nested_dart_widget_expressions() {
        let source = "Widget build() => Center(child: Text(label));\n";
        let rope = Rope::from(source);
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, rope.clone(), None);
        let offset = source.find("label").unwrap() + 1;
        let mut range = offset..offset;
        let mut snippets = Vec::new();
        for _ in 0..12 {
            let previous = range.clone();
            range = expand_range(&rope, Some(&syntax), range);
            if range == previous {
                break;
            }
            snippets.push(&source[range.clone()]);
        }
        assert_eq!(snippets.first(), Some(&"label"));
        assert!(snippets.contains(&"Text(label)"), "{snippets:?}");
        assert!(snippets.contains(&"child: Text(label)"), "{snippets:?}");
        assert!(
            snippets.contains(&"Center(child: Text(label))"),
            "{snippets:?}"
        );
    }
}
