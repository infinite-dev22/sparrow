use std::collections::BTreeSet;

use lapce_xi_rope::{Rope, RopeDelta, Transformer};
use sparrow_core::{
    buffer::rope_text::RopeText,
    cursor::CursorMode,
    mode::VisualMode,
    selection::{SelRegion, Selection},
};

/// Each boundary belongs to the line immediately before the newline.
pub(super) fn boundaries(text: &Rope, mode: &CursorMode) -> BTreeSet<usize> {
    let mut lines = BTreeSet::new();
    if matches!(
        mode,
        CursorMode::Visual {
            mode: VisualMode::Blockwise,
            ..
        }
    ) {
        return lines;
    }
    let last = text.last_line();
    for (start, end) in mode.regions_iter() {
        let first = text.line_of_offset(start.min(end));
        let high = start.max(end);
        let mut stop = text.line_of_offset(high);
        if stop == first {
            stop = (first + 1).min(last);
        } else if matches!(mode, CursorMode::Insert(_))
            && high == text.offset_of_line(stop)
        {
            // Insert selections are half-open. Visual selections include both ends.
            stop -= 1;
        }
        lines.extend(first..stop);
    }
    lines
}

pub(super) fn after(mode: &CursorMode, delta: &RopeDelta) -> CursorMode {
    let mut transform = Transformer::new(delta);
    let mut map = |offset| transform.transform(offset, true);
    match mode {
        CursorMode::Normal(offset) => CursorMode::Normal(map(*offset)),
        CursorMode::Visual { start, end, mode } => CursorMode::Visual {
            start: map(*start),
            end: map(*end),
            mode: *mode,
        },
        CursorMode::Insert(previous) => {
            // add_region merges carets collapsed by removing indentation. Insert
            // the primary region last so it stays active regardless of its offset.
            let primary = previous.last_inserted();
            let mut selection = Selection::new();
            for region in previous
                .regions()
                .iter()
                .filter(|r| Some(*r) != primary)
                .chain(primary)
            {
                selection.add_region(SelRegion::new(
                    map(region.start),
                    map(region.end),
                    None,
                ));
            }
            CursorMode::Insert(selection)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_carets_and_skips_the_last_line() {
        let text = Rope::from("abc\r\nd\r\ne");
        let mut selection = Selection::caret(0);
        for offset in [2, 5, text.len()] {
            selection.add_region(SelRegion::caret(offset));
        }
        assert_eq!(
            boundaries(&text, &CursorMode::Insert(selection)),
            BTreeSet::from([0, 1])
        );
        assert!(boundaries(&text, &CursorMode::Normal(text.len())).is_empty());
        assert!(boundaries(&Rope::from(""), &CursorMode::Normal(0)).is_empty());
    }

    #[test]
    fn handles_single_line_and_reversed_half_open_selections() {
        let text = Rope::from("é\nb\nc\nd");
        for (start, end, expected) in
            [(0, 2, vec![0]), (7, 0, vec![0, 1]), (0, 8, vec![0, 1, 2])]
        {
            let mode = CursorMode::Insert(Selection::region(start, end));
            assert_eq!(boundaries(&text, &mode), expected.into_iter().collect());
        }
    }

    #[test]
    fn visual_selection_includes_column_zero_but_ignores_blocks() {
        let text = Rope::from("a\nb\nc");
        let visual = |mode| CursorMode::Visual {
            start: 4,
            end: 0,
            mode,
        };
        for mode in [VisualMode::Normal, VisualMode::Linewise] {
            assert_eq!(boundaries(&text, &visual(mode)), BTreeSet::from([0, 1]));
        }
        assert!(boundaries(&text, &visual(VisualMode::Blockwise)).is_empty());
    }

    #[test]
    fn preserves_reverse_selection_and_primary_caret_after_join() {
        let delta = RopeDelta::simple_edit(1..4, Rope::from(" "), 8);
        let mut before = Selection::region(8, 5);
        before.add_region(SelRegion::caret(1));
        let mut expected = Selection::region(6, 3);
        expected.add_region(SelRegion::caret(2));
        assert_eq!(
            after(&CursorMode::Insert(before), &delta),
            CursorMode::Insert(expected)
        );
        assert_eq!(after(&CursorMode::Normal(5), &delta), CursorMode::Normal(3));
    }
}
