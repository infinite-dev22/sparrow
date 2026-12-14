use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
    path::{Path, PathBuf},
};

use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use sparrow_core::buffer::rope_text::RopeText;

use crate::{
    editor::location::{EditorLocation, EditorPosition},
    main_split::MainSplitData,
};

#[cfg(test)]
mod tests;

pub type Bookmarks = BTreeMap<PathBuf, BTreeSet<usize>>;

pub(crate) fn toggle(marks: &mut Bookmarks, path: PathBuf, line: usize) {
    use std::collections::btree_map::Entry;
    match marks.entry(path) {
        Entry::Vacant(entry) => {
            entry.insert(BTreeSet::from([line]));
        }
        Entry::Occupied(mut entry) => {
            let lines = entry.get_mut();
            if !lines.remove(&line) {
                lines.insert(line);
            } else if lines.is_empty() {
                entry.remove();
            }
        }
    }
}

pub(crate) fn location(path: &Path, line: usize) -> EditorLocation {
    EditorLocation {
        path: path.to_owned(),
        position: Some(EditorPosition::Line(line)),
        scroll_offset: None,
        ignore_unconfirmed: false,
        same_editor_tab: false,
    }
}

// Use the same path and zero-based line ordering as the bookmarks palette.
// Only inspect files reached during traversal, even for large bookmark sets.
fn adjacent<'a>(
    marks: &'a Bookmarks,
    current: Option<(&Path, usize)>,
    backward: bool,
    mut available: impl FnMut(&Path) -> Option<usize>,
) -> Option<(&'a Path, usize)> {
    let edge = |lines: &BTreeSet<usize>, last: usize| {
        let mut valid = lines.range(..=last);
        if backward {
            valid.next_back()
        } else {
            valid.next()
        }
        .copied()
    };
    // Save the other end of this file for wraparound, but never jump in place.
    let mut wrap = None;
    if let Some((path, line)) = current
        && let Some((key, lines)) = marks.get_key_value(path)
        && !lines.is_empty()
        && let Some(last) = available(path)
    {
        let next = if backward {
            line.checked_sub(1).and_then(|n| edge(lines, n.min(last)))
        } else {
            lines
                .range((Excluded(line), Unbounded))
                .next()
                .copied()
                .filter(|n| *n <= last)
        };
        if let Some(next) = next {
            return Some((key, next));
        }
        wrap = edge(lines, last)
            .filter(|n| *n != line)
            .map(|n| (key.as_path(), n));
    }

    let visit = |(path, lines): (&'a PathBuf, &BTreeSet<usize>)| {
        if lines.is_empty() {
            return None;
        }
        let last = available(path)?;
        edge(lines, last).map(|line| (path.as_path(), line))
    };
    let Some((path, _)) = current else {
        return if backward {
            marks.iter().rev().find_map(visit)
        } else {
            marks.iter().find_map(visit)
        };
    };
    let before = marks.range::<Path, _>((Unbounded, Excluded(path)));
    let after = marks.range::<Path, _>((Excluded(path), Unbounded));
    if backward {
        before.rev().chain(after.rev()).find_map(visit)
    } else {
        after.chain(before).find_map(visit)
    }
    .or(wrap)
}

impl MainSplitData {
    fn bookmark_origin(&self) -> Option<(PathBuf, usize)> {
        let editor = self.active_editor.get_untracked()?;
        let doc = editor.doc();
        let path = doc
            .content
            .with_untracked(|content| content.path().cloned())?;
        let offset = editor.cursor().with_untracked(|cursor| cursor.offset());
        let line = doc
            .buffer
            .with_untracked(|buffer| buffer.line_of_offset(offset));
        Some((path, line))
    }

    pub(crate) fn toggle_bookmark(&self) {
        if let Some((path, line)) = self.bookmark_origin() {
            self.common
                .bookmarks
                .update(|marks| toggle(marks, path, line));
        }
    }

    pub(crate) fn jump_to_bookmark(&self, backward: bool) {
        let origin = self.bookmark_origin();
        let current = origin.as_ref().map(|(path, line)| (path.as_path(), *line));
        let remote = self.common.workspace.kind.is_remote();
        let target = self.common.bookmarks.with_untracked(|marks| {
            adjacent(marks, current, backward, |path| {
                let doc = self.docs.with_untracked(|docs| docs.get(path).cloned());
                if let Some(doc) = doc.filter(|doc| doc.loaded()) {
                    return Some(
                        doc.buffer.with_untracked(|buffer| buffer.last_line()),
                    );
                }
                // Unloaded remote files must be resolved by the workspace proxy.
                (remote || path.is_file()).then_some(usize::MAX)
            })
            .map(|(path, line)| location(path, line))
        });
        if let Some(target) = target {
            self.jump_to_location(target, None);
        }
    }
}
