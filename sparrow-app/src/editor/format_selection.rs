//! Apply the Dart formatter to a single explicit editor selection.
use floem::ext_event::create_ext_action;
use floem::reactive::{SignalGet, SignalWith};
use lsp_types::{Range, TextEdit};
use sparrow_core::{
    buffer::rope_text::RopeText,
    cursor::{Cursor, CursorMode},
    rope_text_pos::RopeTextPosition,
};
use std::rc::Rc;

use super::EditorData;

fn selected_range(cursor: &Cursor, text: &impl RopeText) -> Option<(usize, usize)> {
    if matches!(cursor.mode, CursorMode::Normal(_)) {
        return None;
    }
    let selection = cursor.edit_selection(text);
    if selection.len() != 1 || selection.is_caret() {
        return None;
    }
    let region = selection.first()?;
    Some((region.min(), region.max()))
}

fn lsp_range(text: &impl RopeText, range: (usize, usize)) -> Range {
    Range::new(
        text.offset_to_position(range.0),
        text.offset_to_position(range.1),
    )
}

impl EditorData {
    pub(super) fn format_selected_range(&self, path: &std::path::Path) -> bool {
        let doc = self.doc();
        let range = doc.buffer.with_untracked(|buffer| {
            let cursor = self.cursor().get_untracked();
            selected_range(&cursor, buffer).map(|range| lsp_range(buffer, range))
        });
        let Some(range) = range else { return false };
        let revision = doc.rev();
        let editor = self.clone();
        let send = create_ext_action(self.scope, move |edits: Vec<TextEdit>| {
            let current = editor.doc();
            if Rc::ptr_eq(&current, &doc)
                && current.rev() == revision
                && !edits.is_empty()
            {
                editor.do_text_edit(&edits);
            }
        });
        let editor_config = self.common.config.get_untracked().editor.clone();
        let tab_size = u32::try_from(editor_config.tab_width).unwrap_or(4).max(1);
        let page_width = u32::try_from(editor_config.wrap_column)
            .unwrap_or(80)
            .max(1);
        self.common
            .dart_lsp
            .range_formatting(path, range, tab_size, page_width, true, send);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lapce_xi_rope::Rope;
    use lsp_types::Position;
    use sparrow_core::{cursor::CursorMode, selection::Selection};

    fn cursor(selection: Selection) -> Cursor {
        Cursor::new(CursorMode::Insert(selection), None, None)
    }

    #[test]
    fn converts_unicode_selection_offsets_to_utf16_lsp_positions() {
        let text = Rope::from("void f() {\n  final label = '🌟';\n}");
        let start = text.to_string().find("final").unwrap();
        let end = text.to_string().find(";\n}").unwrap() + 1;
        let range = lsp_range(&text, (start, end));
        assert_eq!(range.start, Position::new(1, 2));
        assert_eq!(range.end, Position::new(1, 21));
    }

    #[test]
    fn only_formats_one_nonempty_explicit_selection() {
        let text = Rope::from("first\nsecond\nthird");
        assert_eq!(
            selected_range(&cursor(Selection::region(1, 4)), &text),
            Some((1, 4))
        );
        assert_eq!(selected_range(&cursor(Selection::caret(2)), &text), None);
        let mut multiple = Selection::region(0, 2);
        multiple.add_region(sparrow_core::selection::SelRegion::new(7, 9, None));
        assert_eq!(selected_range(&cursor(multiple), &text), None);
    }
}
