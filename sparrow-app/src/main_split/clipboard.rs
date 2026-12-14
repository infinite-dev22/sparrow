//! Compare clipboard text without pasting it into a file or scratch buffer.
use std::{path::Path, rc::Rc};

use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use lapce_xi_rope::Rope;
use sparrow_core::{
    cursor::{Cursor, CursorMode},
    line_ending::LineEnding,
};
use sparrow_rpc::buffer::BufferId;

use super::{
    Doc, DocContent, DocHistory, EditorTabChild, EditorTabChildSource,
    MainSplitData, WindowTabData,
};

impl DocHistory {
    pub(crate) fn clipboard_label(&self) -> Option<&'static str> {
        match self.version.split_once(':')?.0 {
            "clipboard" => Some("Clipboard"),
            "selection" => Some("Selection"),
            _ => None,
        }
    }
}

impl DocContent {
    pub(crate) fn clipboard_label(&self) -> Option<&'static str> {
        match self {
            Self::History(history) => history.clipboard_label(),
            _ => None,
        }
    }
}

fn selected_text(cursor: &Cursor, text: &Rope) -> Option<Rope> {
    match &cursor.mode {
        CursorMode::Normal(_) => None,
        CursorMode::Visual { .. } => Some(Rope::from(cursor.yank(text).content)),
        CursorMode::Insert(selection) => {
            // Empty carets are not selections. A regular copy would include
            // their entire lines along with the explicitly selected text.
            let mut regions = selection.regions().iter().filter(|r| !r.is_caret());
            let first = regions.next()?;
            let mut result = text.slice(first.min()..first.max());
            for region in regions {
                if result.byte_at(result.len() - 1) != b'\n' {
                    result = result + Rope::from("\n");
                }
                result = result + text.slice(region.min()..region.max());
            }
            Some(result)
        }
    }
}

fn clipboard_text(
    value: Option<String>,
    ending: LineEnding,
) -> Result<Rope, &'static str> {
    let text = value
        .filter(|s| !s.is_empty())
        .ok_or("The clipboard contains no text.")?;
    if text.len() > 4 * 1024 * 1024 {
        return Err("The clipboard exceeds 4 MiB. Copy a smaller excerpt.");
    }
    Ok(ending.normalize(&Rope::from(text)))
}

// Floem builds a u32 matrix for the unmatched lines. Bound the initial
// comparison to 64 MiB of cells before creating any editor or syntax state.
fn fits_diff(left: &Rope, right: &Rope) -> bool {
    let lines = |text: &Rope| text.line_of_offset(text.len()) + 1;
    lines(left).saturating_mul(lines(right)) <= 16 * 1024 * 1024
}

impl WindowTabData {
    pub(crate) fn compare_with_clipboard(&self) {
        let alert = |message: &str| {
            self.show_alert(
                "Compare with Clipboard".into(),
                message.into(),
                Vec::new(),
            )
        };
        let Some(editor) = self.main_split.active_editor.get_untracked() else {
            return alert("Open a text file first.");
        };
        let doc = editor.doc();
        let Some(path) = doc
            .content
            .with_untracked(|c| c.path().cloned())
            .filter(|_| doc.loaded())
        else {
            return alert("Open a text file first.");
        };
        let clipboard = match clipboard_text(
            floem::Clipboard::get_contents().ok(),
            doc.line_ending(),
        ) {
            Ok(text) => text,
            Err(message) => return alert(message),
        };
        let text = editor.text();
        let selection = editor
            .cursor()
            .with_untracked(|cursor| selected_text(cursor, &text))
            .map(|selection| doc.line_ending().normalize(&selection));
        if !fits_diff(&clipboard, selection.as_ref().unwrap_or(&text)) {
            return alert(
                "Too many lines to compare. Select or copy a smaller excerpt.",
            );
        }
        self.main_split
            .open_clipboard_diff(&path, clipboard, selection, doc);
    }
}

impl MainSplitData {
    fn open_clipboard_diff(
        &self,
        path: &Path,
        clipboard: Rope,
        selection: Option<Rope>,
        file: Rc<Doc>,
    ) {
        // Tab matching compares document metadata. Give each invocation its own
        // identity without putting clipboard contents in the tab or session.
        let id = BufferId::next().0;
        let snapshot = |kind: &str, text: Rope| {
            let doc = Rc::new(Doc::new_history(
                self.scope.create_child(),
                DocContent::History(DocHistory {
                    path: path.to_owned(),
                    version: format!("{kind}:{id}"),
                }),
                self.editors,
                self.common.clone(),
            ));
            doc.init_content(text);
            doc
        };
        let left = snapshot("clipboard", clipboard);
        let right = selection
            .map(|text| snapshot("selection", text))
            .unwrap_or(file);
        if let EditorTabChild::DiffEditor(id) = self.get_editor_tab_child(
            EditorTabChildSource::DiffEditor { left, right },
            true,
            true,
        ) && let Some(diff) = self
            .diff_editors
            .with_untracked(|diffs| diffs.get(&id).cloned())
        {
            diff.confirmed.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_core::{
        buffer::diff::{DiffLines, rope_diff},
        mode::VisualMode,
        selection::{SelRegion, Selection},
    };
    use std::sync::{Arc, atomic::AtomicU64};

    fn selected(mode: CursorMode, text: &Rope) -> Option<String> {
        selected_text(&Cursor::new(mode, None, None), text).map(|s| s.to_string())
    }

    #[test]
    fn carets_use_live_document_and_ranges_only_include_selected_text() {
        let text = Rope::from("éclair\nother\nfoo");
        let mut carets = Selection::caret(0);
        carets.add_region(SelRegion::caret(9));
        assert_eq!(selected(CursorMode::Insert(carets), &text), None);
        assert_eq!(selected(CursorMode::Normal(2), &text), None);
        let mut ranges = Selection::region(7, 0);
        ranges.add_region(SelRegion::caret(9));
        ranges.add_region(SelRegion::new(14, 17, None));
        assert_eq!(
            selected(CursorMode::Insert(ranges), &text).unwrap(),
            "éclair\nfoo"
        );
        assert_eq!(text.to_string(), "éclair\nother\nfoo");
    }

    #[test]
    fn visual_selections_follow_copy_semantics() {
        let text = Rope::from("abc\nxyz");
        for (mode, expected) in
            [(VisualMode::Linewise, "abc\n"), (VisualMode::Normal, "ab")]
        {
            assert_eq!(
                selected(
                    CursorMode::Visual {
                        start: 1,
                        end: 0,
                        mode
                    },
                    &text
                )
                .unwrap(),
                expected
            );
        }
    }

    #[test]
    fn clipboard_normalizes_line_endings_and_produces_a_real_diff() {
        let left = clipboard_text(Some("a\nb\n".into()), LineEnding::CrLf).unwrap();
        assert_eq!(left.to_string(), "a\r\nb\r\n");
        let right = Rope::from("a\r\nc\r\n");
        let changes =
            rope_diff(left, right, 0, Arc::new(AtomicU64::new(0)), Some(3)).unwrap();
        assert!(
            changes
                .iter()
                .any(|line| matches!(line, DiffLines::Left(r) if r == &(1..2)))
        );
        assert!(
            changes
                .iter()
                .any(|line| matches!(line, DiffLines::Right(r) if r == &(1..2)))
        );
    }

    #[test]
    fn rejects_unavailable_empty_and_oversized_comparisons() {
        for input in [
            None,
            Some(String::new()),
            Some("x".repeat(4 * 1024 * 1024 + 1)),
        ] {
            assert!(clipboard_text(input, LineEnding::Lf).is_err());
        }
        let many = Rope::from("x\n".repeat(5000));
        assert!(!fits_diff(&many, &many));
        assert!(fits_diff(&many, &Rope::from("one")));
    }

    #[test]
    fn snapshots_are_distinct_read_only_and_have_no_file_target() {
        let snapshot = |id| {
            DocContent::History(DocHistory {
                path: "lib/main.dart".into(),
                version: format!("clipboard:{id}"),
            })
        };
        let first = snapshot(1);
        assert!(first != snapshot(2));
        assert!(first.read_only());
        assert!(first.path().is_none());
        assert_eq!(first.clipboard_label(), Some("Clipboard"));
    }
}
