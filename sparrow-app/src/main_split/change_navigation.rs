use std::ops::Range;

use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use sparrow_core::buffer::rope_text::RopeText;
use sparrow_rpc::buffer::BufferId;

use super::MainSplitData;
use crate::{
    editor::{
        EditorViewKind,
        view::diff_markers::{changed_ranges, go_to_line},
    },
    window_tab::Focus,
};

/// Change ranges are sorted in document order. Skip the entire current change
/// in either direction, remembering a wrap target without allocating a list.
fn adjacent(
    ranges: impl Iterator<Item = Range<usize>>,
    line: usize,
    last: usize,
    backward: bool,
) -> Option<usize> {
    let mut previous = None;
    let mut wrap = None;
    for range in ranges {
        // Deletions have no text on this side. Match the gutter's anchor,
        // including a deletion immediately beyond the last line.
        let start = range.start.min(last);
        if start == line || range.contains(&line) {
            continue;
        }
        if start > line {
            if !backward {
                return Some(start);
            }
            wrap = Some(start);
        } else {
            previous = Some(start);
            wrap.get_or_insert(start);
        }
    }
    if backward { previous.or(wrap) } else { wrap }
}

fn diff_target(
    kind: &EditorViewKind,
    sources: [(BufferId, u64); 2],
    line: usize,
    last: usize,
    backward: bool,
) -> Option<usize> {
    let EditorViewKind::Diff(info) = kind else {
        return None;
    };
    if info.sources != sources {
        return None;
    }
    let ranges = changed_ranges(info.changes.iter())
        .map(|(left, right)| if info.is_right { right } else { left });
    adjacent(ranges, line, last, backward)
}

impl MainSplitData {
    pub(crate) fn jump_to_change(&self, backward: bool) {
        let Some(editor) = self.active_editor.get_untracked() else {
            return;
        };
        let doc = editor.doc();
        if !doc.loaded() {
            return;
        }
        let offset = editor.cursor().with_untracked(|cursor| cursor.offset());
        let (line, last) = doc.buffer.with_untracked(|buffer| {
            (buffer.line_of_offset(offset), buffer.last_line())
        });
        let diff = editor.diff_editor_id.get_untracked();
        let target = if let Some((_, id)) = diff {
            // Keep the focused pane, even for read-only clipboard and Git
            // snapshots. Never substitute the file's HEAD diff while loading.
            let Some(sources) = self.diff_editors.with_untracked(|diffs| {
                let pair = diffs.get(&id)?;
                Some(
                    [pair.left.doc(), pair.right.doc()]
                        .map(|doc| (doc.buffer_id, doc.rev())),
                )
            }) else {
                return;
            };
            editor.kind.with_untracked(|kind| {
                diff_target(kind, sources, line, last, backward)
            })
        } else {
            doc.current_head_changes().and_then(|changes| {
                let ranges = changed_ranges(changes.iter()).map(|(_, right)| right);
                adjacent(ranges, line, last, backward)
            })
        };
        if let Some(target) = target {
            if diff.is_none() {
                self.save_current_jump_location();
            }
            self.common.focus.set(Focus::Workbench);
            editor.cancel_completion();
            editor.cancel_inline_completion();
            go_to_line(&editor, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::diff::DiffInfo;
    use lapce_xi_rope::Rope;
    use sparrow_core::buffer::diff::rope_diff;
    use std::sync::{Arc, atomic::AtomicU64};

    #[test]
    fn skips_current_change_in_both_directions_and_wraps() {
        let ranges = [1..3, 5..9, 12..12];
        for (line, previous, next) in [
            (0, 12, 1),
            (1, 12, 5),
            (2, 12, 5),
            (3, 1, 5),
            (7, 1, 12),
            (9, 5, 12),
            (12, 5, 1),
            (15, 12, 1),
        ] {
            for (backward, target) in [(false, next), (true, previous)] {
                assert_eq!(
                    adjacent(ranges.iter().cloned(), line, 15, backward),
                    Some(target),
                    "line {line}"
                );
            }
        }
    }

    #[test]
    fn deletion_at_eof_uses_the_last_reachable_line() {
        for backward in [false, true] {
            assert_eq!(adjacent([0..1, 4..4].into_iter(), 0, 3, backward), Some(3));
            assert_eq!(adjacent([0..1, 4..4].into_iter(), 3, 3, backward), Some(0));
        }
    }

    #[test]
    fn no_destination_does_not_create_a_jump() {
        for backward in [false, true] {
            assert_eq!(adjacent(std::iter::empty(), 0, 0, backward), None);
            assert_eq!(adjacent(std::iter::once(0..0), 0, 0, backward), None);
            assert_eq!(adjacent(std::iter::once(1..4), 2, 4, backward), None);
            assert_eq!(adjacent(std::iter::once(1..4), 4, 4, backward), Some(1));
        }
    }

    #[test]
    fn diff_uses_the_focused_sides_line_numbers_and_rejects_stale_results() {
        let sources = [(BufferId::next(), 1), (BufferId::next(), 2)];
        let changes = rope_diff(
            Rope::from("a\nb\nc\nd\ne\nold\nf"),
            Rope::from("added\na\nb\nc\nd\ne\nnew\nf"),
            2,
            Arc::new(AtomicU64::new(2)),
            Some(1),
        )
        .unwrap();
        for (is_right, target) in [(false, 5), (true, 6)] {
            let kind = EditorViewKind::Diff(DiffInfo {
                sources,
                is_right,
                changes: changes.clone(),
            });
            assert_eq!(diff_target(&kind, sources, 0, 7, false), Some(target));
            assert_eq!(diff_target(&kind, sources, target, 7, true), Some(0));
            let mut edited = sources;
            edited[1].1 += 1;
            assert_eq!(diff_target(&kind, edited, 0, 7, false), None);
            let mut replaced = sources;
            replaced[0].0 = BufferId::next();
            assert_eq!(diff_target(&kind, replaced, 0, 7, false), None);
        }
        assert_eq!(
            diff_target(&EditorViewKind::Normal, sources, 0, 7, false),
            None
        );
    }
}
