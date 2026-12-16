//! Insert one indented line per distinct active caret line.
use std::collections::BTreeSet;

use floem::reactive::{SignalGet, SignalWith};
use sparrow_core::{
    buffer::{Buffer, rope_text::RopeText},
    cursor::CursorMode,
    selection::{SelRegion, Selection},
};

use super::{Doc, EditorData};

struct LinePlan {
    edits: Vec<(Selection, String)>,
    after: Selection,
}

impl LinePlan {
    fn new(
        buffer: &Buffer,
        selection: &Selection,
        above: bool,
        opens_block: impl Fn(usize) -> bool,
    ) -> Self {
        // Use the moving end of each selection. Starting a line never
        // replaces selected text, even for reversed multiline selections.
        let active_line = |region: &SelRegion| buffer.line_of_offset(region.end);
        let primary = selection.last_inserted().map(active_line);
        let lines: BTreeSet<_> =
            selection.regions().iter().map(active_line).collect();
        let mut edits = Vec::with_capacity(lines.len());
        let mut after = Selection::new();
        let mut primary_caret = None;
        let mut shift = 0;
        let eol = buffer.line_ending().get_chars();
        for line in lines {
            let preceding = if above {
                line.checked_sub(1)
            } else {
                Some(line)
            };
            let base = preceding
                .filter(|&prev| {
                    !above || !buffer.line_content(prev).trim().is_empty()
                })
                .unwrap_or(line);
            let mut indent = buffer.indent_on_line(base);
            if preceding.is_some_and(&opens_block) {
                indent.push_str(buffer.indent_unit());
            }
            let (offset, inserted, caret) = if above {
                (
                    buffer.offset_of_line(line),
                    format!("{indent}{eol}"),
                    indent.len(),
                )
            } else {
                let inserted = format!("{eol}{indent}");
                (
                    buffer.line_end_offset(line, true),
                    inserted,
                    eol.len() + indent.len(),
                )
            };
            let destination = SelRegion::caret(offset + shift + caret);
            if Some(line) == primary {
                primary_caret = Some(destination);
            } else {
                after.add_region(destination);
            }
            shift += inserted.len();
            edits.push((Selection::caret(offset), inserted));
        }
        if let Some(caret) = primary_caret {
            after.add_region(caret);
        }
        Self { edits, after }
    }
}

impl EditorData {
    pub(super) fn start_dart_line(&self, doc: &Doc, above: bool) -> bool {
        let cursor = self.cursor().get_untracked();
        let CursorMode::Insert(selection) = &cursor.mode else {
            // Keep modal o/O and visual-mode behavior in the underlying editor.
            return false;
        };
        let plan = doc.buffer.with_untracked(|buffer| {
            doc.syntax.with_untracked(|syntax| {
                LinePlan::new(buffer, selection, above, |line| {
                    syntax.rev == buffer.rev() && syntax.dart_line_opens_block(line)
                })
            })
        });
        let edits = plan
            .edits
            .iter()
            .map(|(target, text)| (target, text.as_str()))
            .collect::<Vec<_>>();
        self.apply_selection_edits(cursor, &edits, |_, _| {
            CursorMode::Insert(plan.after)
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_core::{
        editor::EditType, indent::IndentStyle, language::SparrowLanguage,
        syntax::Syntax,
    };

    fn insert(
        source: &str,
        selection: Selection,
        above: bool,
    ) -> (String, Selection) {
        let mut buffer = Buffer::new(source);
        buffer.detect_indent(|| {
            if source.contains('\t') {
                IndentStyle::Tabs
            } else {
                IndentStyle::Spaces(2)
            }
        });
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, buffer.text().clone(), None);
        let plan = LinePlan::new(&buffer, &selection, above, |line| {
            syntax.dart_line_opens_block(line)
        });
        buffer.edit(
            plan.edits.iter().map(|(s, t)| (s, t.as_str())),
            EditType::Other,
        );
        let changed = buffer.text().to_string();
        for caret in plan.after.regions() {
            assert!(caret.is_caret() && changed.is_char_boundary(caret.end));
            assert_eq!(buffer.offset_line_end(caret.end, true), caret.end);
        }
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), source);
        buffer.do_redo().unwrap();
        assert_eq!(buffer.text().to_string(), changed);
        (changed, plan.after)
    }

    #[test]
    fn indents_widget_arguments_and_preserves_primary_across_duplicate_lines() {
        let source = "  return Column( // café\n    children: [\n    ],\n  );";
        let mut selection = Selection::caret(source.find("children").unwrap());
        selection.add_region(SelRegion::caret(3));
        selection.add_region(SelRegion::caret(7));
        let (text, after) = insert(source, selection, false);
        assert_eq!(
            text,
            "  return Column( // café\n    \n    children: [\n      \n    ],\n  );"
        );
        assert_eq!(after.len(), 2);
        assert_eq!(
            after.last_inserted().unwrap().end,
            text.find("\n    children").unwrap()
        );
        assert_eq!(after.regions()[1].end, text.find("\n    ],").unwrap());
    }

    #[test]
    fn above_first_line_and_closing_brace_preserves_crlf_and_tabs() {
        let source = "\tvoid f() {\r\n\t}";
        let mut selection = Selection::caret(4);
        selection.add_region(SelRegion::caret(source.len()));
        let (text, after) = insert(source, selection, true);
        assert_eq!(text, "\t\r\n\tvoid f() {\r\n\t\t\r\n\t}");
        assert_eq!(after.regions()[0].end, 1);
        assert_eq!(after.last_inserted().unwrap().end, text.len() - 4);
    }

    #[test]
    fn reversed_selection_keeps_text_and_uses_active_end() {
        let source = "  // literal (\n  print('🌟');";
        let (text, after) =
            insert(source, Selection::region(source.len(), 4), false);
        assert_eq!(text, "  // literal (\n  \n  print('🌟');");
        assert_eq!(after.current_caret(), text.find("\n  print"));
    }

    #[test]
    fn handles_empty_lines_and_unterminated_last_line() {
        for (source, expected) in [
            ("", "\n"),
            ("  ", "  \n  "),
            ("void f() =>", "void f() =>\n  "),
            ("  print('🌟');", "  print('🌟');\n  "),
        ] {
            let (text, after) = insert(source, Selection::caret(0), false);
            assert_eq!(text, expected);
            assert_eq!(after.current_caret(), Some(expected.len()));
        }
    }
}
