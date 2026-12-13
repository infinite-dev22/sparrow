//! Recent caret and edit locations for the current workspace session.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use lsp_types::Position;

const LIMIT: usize = 75;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Location {
    pub(crate) path: PathBuf,
    pub(crate) position: Position,
}

#[derive(Default)]
pub(crate) struct RecentLocations {
    visited: Vec<Location>,
    edited: Vec<Location>,
}

impl RecentLocations {
    pub(crate) fn entries(&self, edited_only: bool) -> &[Location] {
        if edited_only {
            &self.edited
        } else {
            &self.visited
        }
    }

    pub(crate) fn visit(&mut self, path: PathBuf, position: Position) {
        touch(&mut self.visited, Location { path, position });
    }

    pub(crate) fn edit(&mut self, path: PathBuf, position: Position) {
        self.visit(path.clone(), position);
        touch(&mut self.edited, Location { path, position });
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.visited
            .iter()
            .chain(self.edited.iter())
            .any(|entry| entry.path == path)
    }

    pub(crate) fn rebase(
        &mut self,
        path: &Path,
        mut map: impl FnMut(Position) -> Position,
    ) {
        for entries in [&mut self.visited, &mut self.edited] {
            let mut seen = HashSet::new();
            entries.retain_mut(|entry| {
                if entry.path != path {
                    return true;
                }
                entry.position = map(entry.position);
                seen.insert(entry.position.line)
            });
        }
    }

    pub(crate) fn retarget(&mut self, resolve: impl Fn(&Path) -> Option<PathBuf>) {
        for entries in [&mut self.visited, &mut self.edited] {
            let mut seen = HashSet::new();
            entries.retain_mut(|entry| {
                if let Some(path) = resolve(&entry.path) {
                    entry.path = path;
                }
                seen.insert((entry.path.clone(), entry.position.line))
            });
        }
    }

    pub(crate) fn remove(&mut self, path: &Path) {
        for entries in [&mut self.visited, &mut self.edited] {
            entries.retain(|entry| !entry.path.starts_with(path));
        }
    }
}

fn touch(entries: &mut Vec<Location>, new: Location) {
    if let Some(first) = entries.first_mut()
        && first.path == new.path
        && first.position.line == new.position.line
    {
        first.position = new.position;
        return;
    }
    entries.retain(|entry| {
        entry.path != new.path || entry.position.line != new.position.line
    });
    entries.insert(0, new);
    entries.truncate(LIMIT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_keep_their_own_order_even_when_locations_are_revisited() {
        let path = PathBuf::from("lib/counter.dart");
        let mut history = RecentLocations::default();
        history.edit(path.clone(), Position::new(3, 1));
        history.edit(path.clone(), Position::new(8, 2));
        history.visit(path.clone(), Position::new(3, 4));
        assert_eq!(history.entries(false)[0].position, Position::new(3, 4));
        assert_eq!(history.entries(false).len(), 2);
        assert_eq!(history.entries(true)[0].position, Position::new(8, 2));
        assert_eq!(history.entries(true)[1].position, Position::new(3, 1));
        for line in 20..=20 + LIMIT as u32 {
            history.visit(path.clone(), Position::new(line, 0));
        }
        assert_eq!(history.entries(false).len(), LIMIT);
        assert_eq!(history.entries(true).len(), 2);
    }

    #[test]
    fn rebasing_keeps_the_newest_location_when_lines_merge() {
        let path = PathBuf::from("lib/counter.dart");
        let mut history = RecentLocations::default();
        history.edit(path.clone(), Position::new(3, 2));
        history.edit(path.clone(), Position::new(4, 5));
        history.rebase(&path, |position| Position::new(3, position.character));
        assert_eq!(history.entries(false).len(), 1);
        assert_eq!(history.entries(true)[0].position, Position::new(3, 5));
        let target = PathBuf::from("lib/new_counter.dart");
        history.retarget(|file| (file == path).then(|| target.clone()));
        assert_eq!(history.entries(false)[0].path, target);
        history.remove(Path::new("lib"));
        assert!(history.entries(false).is_empty());
        assert!(history.entries(true).is_empty());
    }
}
