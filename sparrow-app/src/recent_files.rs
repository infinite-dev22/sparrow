//! Bounded file history for one workspace, most recent first.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const LIMIT: usize = 50;

#[derive(Clone, Default)]
pub(crate) struct RecentFiles(Vec<PathBuf>);

impl RecentFiles {
    pub(crate) fn restore(mut paths: Vec<PathBuf>) -> Self {
        let mut seen = HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        paths.truncate(LIMIT);
        Self(paths)
    }

    pub(crate) fn paths(&self) -> &[PathBuf] {
        &self.0
    }

    pub(crate) fn visit(&mut self, path: PathBuf) {
        self.0.retain(|entry| entry != &path);
        self.0.insert(0, path);
        self.0.truncate(LIMIT);
    }

    pub(crate) fn retarget(&mut self, resolve: impl Fn(&Path) -> Option<PathBuf>) {
        let mut seen = HashSet::new();
        self.0.retain_mut(|path| {
            if let Some(target) = resolve(path) {
                *path = target;
            }
            seen.insert(path.clone())
        });
    }

    pub(crate) fn remove(&mut self, path: &Path) {
        self.0.retain(|entry| !entry.starts_with(path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_visit_moves_an_entry_to_the_front_and_bounds_the_history() {
        let mut files = RecentFiles::default();
        for index in 0..=LIMIT {
            files.visit(PathBuf::from(format!("lib/{index}.dart")));
        }
        assert_eq!(files.paths().len(), LIMIT);
        assert!(!files.paths().contains(&PathBuf::from("lib/0.dart")));
        files.visit(PathBuf::from("lib/1.dart"));
        assert_eq!(files.paths()[0], Path::new("lib/1.dart"));
        assert_eq!(files.paths()[1], PathBuf::from(format!("lib/{LIMIT}.dart")));
        assert_eq!(files.paths().len(), LIMIT);
    }

    #[test]
    fn restore_move_and_delete_keep_history_order_and_unique_paths() {
        let mut history = RecentFiles::restore(
            [
                "lib/old/a.dart",
                "test/a_test.dart",
                "lib/new/a.dart",
                "lib/old/a.dart",
            ]
            .map(PathBuf::from)
            .into(),
        );
        history.retarget(|path| {
            path.strip_prefix("lib/old")
                .ok()
                .map(|relative| Path::new("lib/new").join(relative))
        });
        assert_eq!(
            history.paths(),
            ["lib/new/a.dart", "test/a_test.dart"].map(PathBuf::from),
        );
        history.remove(Path::new("lib/new"));
        assert_eq!(history.paths(), [PathBuf::from("test/a_test.dart")]);
    }
}
