use std::{collections::BTreeMap, ops::Range};

use floem::reactive::{SignalGet, SignalUpdate, SignalWith, batch};
use lapce_xi_rope::{Rope, RopeDelta, Transformer};
use sparrow_core::{
    buffer::rope_text::RopeText,
    cursor::{Cursor, CursorMode},
    editor::EditType,
    line_ending::LineEnding,
    mode::VisualMode,
    selection::{SelRegion, Selection},
};

use super::EditorData;

struct DuplicatePlan {
    insertions: BTreeMap<usize, String>,
    locations: Vec<CopyLocation>,
}

#[derive(Clone, Copy)]
struct CopyLocation {
    anchor: usize,
    start: usize,
    end: usize,
}

impl DuplicatePlan {
    fn new(text: &Rope, cursor: &Cursor, ending: LineEnding) -> Option<Self> {
        let mut plan = Self {
            insertions: BTreeMap::new(),
            locations: Vec::new(),
        };
        let mut copied_lines = BTreeMap::new();
        match &cursor.mode {
            CursorMode::Insert(selection) => {
                let mut locations = vec![None; selection.len()];
                let regions = selection.regions().iter().enumerate();
                // When a fragment and a whole line share an insertion point,
                // keep the duplicated fragment immediately after its original.
                for (index, region) in
                    regions.clone().filter(|(_, region)| !region.is_caret())
                {
                    locations[index] = Some(plan.copy_span(
                        text,
                        ending,
                        region.min()..region.max(),
                        [region.start, region.end],
                        false,
                    ));
                }
                for (index, region) in
                    regions.filter(|(_, region)| region.is_caret())
                {
                    locations[index] = Some(plan.copy_line(
                        text,
                        ending,
                        region.start,
                        &mut copied_lines,
                    ));
                }
                plan.locations.extend(locations.into_iter().flatten());
            }
            CursorMode::Normal(offset) => {
                let location =
                    plan.copy_line(text, ending, *offset, &mut copied_lines);
                plan.locations.push(location);
            }
            CursorMode::Visual { start, end, mode }
                if *mode != VisualMode::Blockwise =>
            {
                let selection = cursor.edit_selection(text);
                let location = plan.copy_span(
                    text,
                    ending,
                    selection.min_offset()..selection.max_offset(),
                    [*start, *end],
                    *mode == VisualMode::Linewise,
                );
                plan.locations.push(location);
            }
            _ => return None,
        }
        (!plan.insertions.is_empty()).then_some(plan)
    }

    fn copy_line(
        &mut self,
        text: &Rope,
        ending: LineEnding,
        offset: usize,
        copied_lines: &mut BTreeMap<usize, (usize, usize)>,
    ) -> CopyLocation {
        let line = text.line_of_offset(offset);
        let start = text.offset_of_line(line);
        let (anchor, base) = *copied_lines.entry(line).or_insert_with(|| {
            let end = text.offset_of_line(line + 1);
            (end, self.insert_copy(text, ending, start..end, true))
        });
        let offset = base + ending.normalize(&text.slice(start..offset)).len();
        CopyLocation {
            anchor,
            start: offset,
            end: offset,
        }
    }

    fn copy_span(
        &mut self,
        text: &Rope,
        ending: LineEnding,
        span: Range<usize>,
        offsets: [usize; 2],
        linewise: bool,
    ) -> CopyLocation {
        let base = self.insert_copy(text, ending, span.clone(), linewise);
        let [start, end] = offsets.map(|offset| {
            base + ending.normalize(&text.slice(span.start..offset)).len()
        });
        CopyLocation {
            anchor: span.end,
            start,
            end,
        }
    }

    fn insert_copy(
        &mut self,
        text: &Rope,
        ending: LineEnding,
        span: Range<usize>,
        linewise: bool,
    ) -> usize {
        // The final line might have no terminator to separate the two copies.
        let needs_break =
            linewise && (span.is_empty() || text.byte_at(span.end - 1) != b'\n');
        let insertion = self.insertions.entry(span.end).or_default();
        if needs_break {
            insertion.push_str(ending.get_chars());
        }
        let base = insertion.len();
        insertion.push_str(&ending.normalize(&text.slice(span)).to_string());
        base
    }

    fn cursor_after(&self, before: &CursorMode, delta: &RopeDelta) -> CursorMode {
        let mut transform = Transformer::new(delta);
        let mut mapped = self.locations.iter().map(|location| {
            let destination = transform.transform(location.anchor, false);
            (destination + location.start, destination + location.end)
        });
        match before {
            CursorMode::Insert(previous) => {
                let mut selection = Selection::new();
                let mut primary = None;
                for (region, (start, end)) in previous.regions().iter().zip(mapped) {
                    let copy = SelRegion::new(start, end, None);
                    if previous
                        .last_inserted()
                        .is_some_and(|last| std::ptr::eq(last, region))
                    {
                        primary = Some(copy);
                    } else {
                        selection.add_region(copy);
                    }
                }
                if let Some(primary) = primary {
                    selection.add_region(primary);
                }
                CursorMode::Insert(selection)
            }
            CursorMode::Normal(_) => CursorMode::Normal(mapped.next().unwrap().0),
            CursorMode::Visual { mode, .. } => {
                let (start, end) = mapped.next().unwrap();
                CursorMode::Visual {
                    start,
                    end,
                    mode: *mode,
                }
            }
        }
    }
}

impl EditorData {
    pub(crate) fn duplicate_line_or_selection(&self) {
        let doc = self.doc();
        if !doc.loaded() || doc.content.with_untracked(|content| content.read_only())
        {
            return;
        }
        let mut cursor = self.cursor().get_untracked();
        let text = self.rope_text();
        let Some(plan) = DuplicatePlan::new(text.text(), &cursor, doc.line_ending())
        else {
            return;
        };
        let edits = plan
            .insertions
            .iter()
            .map(|(&offset, text)| (Selection::caret(offset), text.as_str()))
            .collect::<Vec<_>>();
        batch(|| {
            let Some(delta) = doc.do_raw_edit(&edits, EditType::Other) else {
                return;
            };
            let before = cursor.mode.clone();
            cursor.mode = plan.cursor_after(&before, &delta.1);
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
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_core::buffer::Buffer;

    fn duplicate(source: &str, mode: CursorMode) -> (String, CursorMode) {
        let mut buffer = Buffer::new(source);
        let cursor = Cursor::new(mode, None, None);
        let plan = DuplicatePlan::new(buffer.text(), &cursor, buffer.line_ending())
            .unwrap();
        let edits = plan
            .insertions
            .iter()
            .map(|(&offset, text)| (Selection::caret(offset), text.as_str()))
            .collect::<Vec<_>>();
        let (_, delta, _) = buffer.edit(edits, EditType::Other);
        let text = buffer.text().to_string();
        let result = plan.cursor_after(&cursor.mode, &delta);
        assert!(buffer.do_undo().is_some());
        assert_eq!(buffer.text().to_string(), source);
        (text, result)
    }

    #[test]
    fn duplicates_only_the_selected_dart_expression_and_selects_the_copy() {
        let source = "final widget = Text('café');";
        let start = source.find("'café'").unwrap();
        let end = start + "'café'".len();
        let (text, mode) =
            duplicate(source, CursorMode::Insert(Selection::region(end, start)));
        assert_eq!(text, "final widget = Text('café''café');");
        assert_eq!(
            mode,
            CursorMode::Insert(Selection::region(end + end - start, end))
        );
    }

    #[test]
    fn duplicates_the_unterminated_last_line_with_the_document_line_ending() {
        let source = "void f() {}\r\n  run();";
        let offset = source.find("run").unwrap();
        let (text, mode) = duplicate(source, CursorMode::Normal(offset));
        assert_eq!(text, "void f() {}\r\n  run();\r\n  run();");
        assert_eq!(mode, CursorMode::Normal(source.len() + 4));
    }

    #[test]
    fn shares_one_copy_between_carets_on_the_same_line() {
        let mut selection = Selection::caret(1);
        selection.add_region(SelRegion::caret(5));
        selection.add_region(SelRegion::caret(0));
        let (text, mode) = duplicate("abc\ndef\n", CursorMode::Insert(selection));
        assert_eq!(text, "abc\nabc\ndef\ndef\n");
        let CursorMode::Insert(selection) = mode else {
            panic!("expected carets")
        };
        assert_eq!(
            selection
                .regions()
                .iter()
                .map(|region| region.start)
                .collect::<Vec<_>>(),
            [4, 5, 13]
        );
        assert_eq!(selection.last_inserted().unwrap().start, 4);
    }

    #[test]
    fn keeps_a_copied_fragment_adjacent_when_it_shares_the_line_copy_anchor() {
        let mut selection = Selection::caret(0);
        selection.add_region(SelRegion::new(2, 5, None));
        let (text, mode) = duplicate("  abc", CursorMode::Insert(selection));
        assert_eq!(text, "  abcabc\n  abc");
        let CursorMode::Insert(selection) = mode else {
            panic!("expected insert mode")
        };
        assert_eq!(
            selection.regions(),
            &[SelRegion::new(5, 8, None), SelRegion::caret(9)]
        );
    }

    #[test]
    fn duplicates_a_linewise_selection_as_complete_lines() {
        let (text, mode) = duplicate(
            "  a();\n  b();\n  c();",
            CursorMode::Visual {
                start: 9,
                end: 2,
                mode: VisualMode::Linewise,
            },
        );
        assert_eq!(text, "  a();\n  b();\n  a();\n  b();\n  c();");
        assert_eq!(
            mode,
            CursorMode::Visual {
                start: 23,
                end: 16,
                mode: VisualMode::Linewise
            }
        );
    }
}
