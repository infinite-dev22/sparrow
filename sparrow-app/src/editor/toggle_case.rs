use floem::reactive::{SignalGet, SignalWith};
use lapce_xi_rope::Rope;
use sparrow_core::{
    buffer::rope_text::RopeText,
    cursor::{Cursor, CursorMode},
    line_ending::LineEnding,
    selection::{SelRegion, Selection},
};

use super::EditorData;

struct CaseEdit {
    target: Selection,
    replacement: String,
    output_start: usize,
    uppercase: bool,
}

fn change_case(text: &str, uppercase: bool) -> String {
    if uppercase {
        text.to_uppercase()
    } else {
        text.to_lowercase()
    }
}

fn case_edits(text: &Rope, cursor: &Cursor, ending: LineEnding) -> Vec<CaseEdit> {
    let selection = match cursor.mode {
        CursorMode::Normal(offset) => Selection::caret(offset),
        _ => cursor.edit_selection(text),
    };
    // Several carets can occupy the same word. Merge the edit ranges only.
    let mut targets = Selection::new();
    for region in selection.regions() {
        if region.is_caret() {
            let (start, end) = text.select_word(region.start);
            if start != end {
                targets.add_region(SelRegion::new(start, end, None));
            }
        } else {
            targets.add_region(*region);
        }
    }
    let mut edits = Vec::new();
    let mut previous_end = 0;
    let mut output_end = 0;
    for region in targets.regions() {
        let start = region.min();
        let end = region.max();
        let source = text.slice_to_cow(start..end);
        let uppercase = source.chars().any(char::is_lowercase);
        let changed = change_case(&source, uppercase);
        if changed == source {
            continue;
        }
        let replacement = if changed.contains(['\r', '\n']) {
            ending.normalize(&Rope::from(changed)).to_string()
        } else {
            changed
        };
        let output_start = output_end + (start - previous_end);
        previous_end = end;
        output_end = output_start + replacement.len();
        edits.push(CaseEdit {
            target: Selection::region(start, end),
            replacement,
            output_start,
            uppercase,
        });
    }
    edits
}

fn cursor_after_case(
    text: &Rope,
    ending: LineEnding,
    edits: &[CaseEdit],
    before: &CursorMode,
) -> CursorMode {
    // A replacement delta alone cannot locate a caret inside a word whose
    // UTF-8 length changed. Convert the prefix using the whole word's case.
    let map = |offset: usize| {
        let index = edits.partition_point(|edit| edit.target.min_offset() < offset);
        let Some(edit) = edits[..index].last() else {
            return offset;
        };
        let end = edit.target.max_offset();
        if offset >= end {
            return edit.output_start + edit.replacement.len() + (offset - end);
        }
        let prefix = text.slice_to_cow(edit.target.min_offset()..offset);
        let converted = change_case(&prefix, edit.uppercase);
        edit.output_start + ending.normalize(&Rope::from(converted)).len()
    };
    let mut after = before.clone();
    match &mut after {
        CursorMode::Normal(offset) => *offset = map(*offset),
        CursorMode::Visual { start, end, .. } => {
            *start = map(*start);
            *end = map(*end);
        }
        CursorMode::Insert(selection) => {
            for region in selection.regions_mut() {
                *region = SelRegion::new(map(region.start), map(region.end), None);
            }
        }
    }
    after
}

impl EditorData {
    pub(crate) fn toggle_case(&self) {
        let doc = self.doc();
        if !doc.loaded() || doc.content.with_untracked(|content| content.read_only())
        {
            return;
        }
        let cursor = self.cursor().get_untracked();
        let text = self.text();
        let ending = doc.line_ending();
        let changes = case_edits(&text, &cursor, ending);
        if changes.is_empty() {
            return;
        }
        let edits = changes
            .iter()
            .map(|edit| (edit.target.clone(), edit.replacement.as_str()))
            .collect::<Vec<_>>();
        self.apply_selection_edits(cursor, &edits, |before, _| {
            cursor_after_case(&text, ending, &changes, before)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_core::{buffer::Buffer, editor::EditType};

    fn toggle(source: &str, selection: Selection) -> (String, Selection) {
        let mut buffer = Buffer::new(source);
        let cursor = Cursor::new(CursorMode::Insert(selection), None, None);
        let ending = buffer.line_ending();
        let changes = case_edits(buffer.text(), &cursor, ending);
        let edits = changes
            .iter()
            .map(|edit| (&edit.target, edit.replacement.as_str()));
        let (original, _, _) = buffer.edit(edits, EditType::Other);
        let CursorMode::Insert(after) =
            cursor_after_case(&original, ending, &changes, &cursor.mode)
        else {
            unreachable!();
        };
        let changed = buffer.text().to_string();
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), source);
        (changed, after)
    }

    #[test]
    fn toggles_whole_identifiers_once_and_preserves_primary_caret() {
        let mut selection = Selection::caret(14);
        selection.add_region(SelRegion::caret(4));
        selection.add_region(SelRegion::caret(1));
        let (changed, after) = toggle("myWidget.VALUE", selection.clone());
        assert_eq!(changed, "MYWIDGET.value");
        assert_eq!(after, selection);
        assert_eq!(after.get_cursor_offset(), 1);
    }

    #[test]
    fn maps_adjacent_reversed_selections_after_unicode_expansion() {
        let mut selection = Selection::region(2, 0);
        selection.add_region(SelRegion::new(2, 5, None));
        let (changed, after) = toggle("İfoo", selection);
        assert_eq!(changed, "i\u{307}FOO");
        assert_eq!(
            after.regions(),
            &[SelRegion::new(3, 0, None), SelRegion::new(3, 6, None)]
        );
    }

    #[test]
    fn preserves_caret_after_expanding_unicode_inside_a_word() {
        let (changed, after) = toggle("İTEM", Selection::caret(2));
        assert_eq!(changed, "i\u{307}tem");
        assert_eq!(after.get_cursor_offset(), 3);
    }

    #[test]
    fn keeps_line_endings_and_selected_range() {
        let source = "a_1\r\nbé\r\n";
        let selection = Selection::region(0, source.len());
        let (changed, after) = toggle(source, selection.clone());
        assert_eq!(changed, "A_1\r\nBÉ\r\n");
        assert_eq!(after, selection);
    }

    #[test]
    fn skips_empty_and_uncased_targets() {
        for source in ["", "  ", "123", "()"] {
            let cursor = Cursor::new(
                CursorMode::Insert(Selection::caret(source.len())),
                None,
                None,
            );
            assert!(
                case_edits(&Rope::from(source), &cursor, LineEnding::Lf).is_empty()
            );
        }
    }
}
