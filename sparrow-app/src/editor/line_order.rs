use std::collections::BTreeMap;

use floem::reactive::{SignalGet, SignalWith};
use lapce_xi_rope::Rope;
use sparrow_core::{
    buffer::rope_text::RopeText,
    cursor::CursorMode,
    mode::VisualMode,
    selection::{SelRegion, Selection},
};

use super::EditorData;

enum Order {
    Alphabetical,
    Reverse,
}

struct LinePlan {
    edits: Vec<(Selection, String)>,
    after: CursorMode,
}

// A selection ending at column zero excludes that line.
fn whole_lines(text: &Rope, region: SelRegion) -> SelRegion {
    let start = text.offset_of_line(text.line_of_offset(region.min()));
    let end =
        text.offset_of_line(RopeText::line_of_offset(text, region.max() - 1) + 1);
    if region.start < region.end {
        SelRegion::new(start, end, None)
    } else {
        SelRegion::new(end, start, None)
    }
}

impl LinePlan {
    fn new(text: &Rope, before: &CursorMode, order: Order) -> Option<Self> {
        let selection = match before {
            CursorMode::Insert(selection) => selection.clone(),
            CursorMode::Normal(offset) => Selection::caret(*offset),
            CursorMode::Visual {
                mode: VisualMode::Blockwise,
                ..
            } => return None,
            CursorMode::Visual { start, end, .. } => {
                let first =
                    text.offset_of_line(text.line_of_offset(*start.min(end)));
                let last =
                    text.offset_of_line(text.line_of_offset(*start.max(end)) + 1);
                if first == last {
                    return None;
                }
                Selection::region(first, last)
            }
        };
        let mut blocks = Selection::new();
        let mut caret_lines = BTreeMap::new();
        for region in selection.regions() {
            let first = text.line_of_offset(region.min());
            if region.is_caret() {
                caret_lines.insert(first, text.offset_of_line(first));
                continue;
            }
            let span = whole_lines(text, *region);
            blocks.add_region(SelRegion::new(span.min(), span.max(), None));
        }
        if blocks.is_empty() && !text.is_empty() {
            blocks = Selection::region(0, text.len());
        }

        let mut edits = Vec::new();
        let mut last_start = 0;
        for block in blocks.regions() {
            let first = text.line_of_offset(block.start);
            let lines: Vec<_> = text.lines(block.start..block.end).collect();
            let mut indices: Vec<_> = (0..lines.len()).collect();
            match order {
                Order::Alphabetical => indices.sort_by_key(|&i| &lines[i]),
                Order::Reverse => indices.reverse(),
            }
            let mut output = block.start;
            for (index, source) in indices.into_iter().enumerate() {
                if let Some(start) = caret_lines.get_mut(&(first + source)) {
                    *start = output;
                }
                let start = text.offset_of_line(first + index);
                let end = start + lines[index].len();
                // Replace only line bodies so every separator stays in its
                // original slot, even for mixed endings and an unterminated EOF.
                if lines[index] != lines[source] {
                    edits.push((
                        Selection::region(start, end),
                        lines[source].to_string(),
                    ));
                }
                let separator = text.offset_of_line(first + index + 1) - end;
                last_start = output;
                output += lines[source].len() + separator;
            }
        }
        if edits.is_empty() {
            return None;
        }

        let move_caret = |offset| {
            let (line, column) = text.offset_to_line_col(offset);
            caret_lines[&line] + column
        };
        let after = match before {
            CursorMode::Normal(offset) => CursorMode::Normal(move_caret(*offset)),
            CursorMode::Visual { start, end, .. } => {
                let first = blocks.min_offset();
                let last = last_start;
                let (start, end) = if start <= end {
                    (first, last)
                } else {
                    (last, first)
                };
                CursorMode::Visual {
                    start,
                    end,
                    mode: VisualMode::Linewise,
                }
            }
            CursorMode::Insert(previous) => {
                let mut result = Selection::new();
                let mut primary = None;
                for region in previous.regions() {
                    let mapped = if region.is_caret() {
                        SelRegion::caret(move_caret(region.start))
                    } else {
                        whole_lines(text, *region)
                    };
                    if Some(region) == previous.last_inserted() {
                        primary = Some(mapped);
                    } else {
                        result.add_region(mapped);
                    }
                }
                if let Some(primary) = primary {
                    result.add_region(primary);
                }
                CursorMode::Insert(result)
            }
        };
        Some(Self { edits, after })
    }
}

impl EditorData {
    pub(crate) fn sort_lines(&self) {
        self.order_lines(Order::Alphabetical);
    }

    pub(crate) fn reverse_lines(&self) {
        self.order_lines(Order::Reverse);
    }

    fn order_lines(&self, order: Order) {
        let doc = self.doc();
        if !doc.loaded() || doc.content.with_untracked(|content| content.read_only())
        {
            return;
        }
        let cursor = self.cursor().get_untracked();
        let Some(plan) = LinePlan::new(&self.text(), &cursor.mode, order) else {
            return;
        };
        let edits = plan
            .edits
            .iter()
            .map(|(target, text)| (target.clone(), text.as_str()))
            .collect::<Vec<_>>();
        self.apply_selection_edits(cursor, &edits, |_, _| plan.after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_core::{buffer::Buffer, editor::EditType};

    fn reorder(
        source: &str,
        selection: Selection,
        order: Order,
    ) -> (String, Selection) {
        let mut buffer = Buffer::new(source);
        let before = CursorMode::Insert(selection);
        let plan = LinePlan::new(buffer.text(), &before, order).unwrap();
        buffer.edit(
            plan.edits
                .iter()
                .map(|(target, text)| (target, text.as_str())),
            EditType::Other,
        );
        let changed = buffer.text().to_string();
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), source);
        let CursorMode::Insert(after) = plan.after else {
            unreachable!()
        };
        (changed, after)
    }

    #[test]
    fn sorts_partial_export_selection_and_excludes_next_line() {
        let source =
            "library widgets;\nexport 'z.dart';\nexport 'a.dart';\n// stop\n";
        let start = source.find("export").unwrap();
        let end = source.find("//").unwrap();
        let (changed, after) = reorder(
            source,
            Selection::region(end, start + 3),
            Order::Alphabetical,
        );
        assert_eq!(
            changed,
            "library widgets;\nexport 'a.dart';\nexport 'z.dart';\n// stop\n"
        );
        assert_eq!(after, Selection::region(end, start));
    }

    #[test]
    fn sorts_whole_file_stably_and_moves_carets_with_unicode_text() {
        let source = "zé\na\nzé\n";
        let mut selection = Selection::caret(9);
        selection.add_region(SelRegion::caret(3));
        let (changed, after) = reorder(source, selection, Order::Alphabetical);
        assert_eq!(changed, "a\nzé\nzé\n");
        assert_eq!(after.get_cursor_offset(), 5);
        assert_eq!(after.regions()[1].start, 9);
    }

    #[test]
    fn reverses_adjacent_blocks_independently_preserving_crlf_and_final_line() {
        let mut selection = Selection::region(0, 6);
        selection.add_region(SelRegion::new(6, 11, None));
        let (changed, after) =
            reorder("a\r\nb\r\nc\r\né", selection.clone(), Order::Reverse);
        assert_eq!(changed, "b\r\na\r\né\r\nc");
        assert_eq!(after, selection);
    }

    #[test]
    fn merges_overlapping_line_blocks_and_preserves_blank_lines() {
        let mut selection = Selection::region(0, 3);
        selection.add_region(SelRegion::new(4, 9, None));
        let (changed, after) =
            reorder("z\nmid\n\na\n", selection, Order::Alphabetical);
        assert_eq!(changed, "\na\nmid\nz\n");
        assert_eq!(after, Selection::region(0, 9));
    }

    #[test]
    fn skips_already_sorted_or_single_line_selections() {
        for (source, end) in [("", 0), ("a\na\nb", 5), ("z\na", 2)] {
            let before = CursorMode::Insert(Selection::region(0, end));
            assert!(
                LinePlan::new(&Rope::from(source), &before, Order::Alphabetical)
                    .is_none()
            );
        }
    }
}
