//! Per-workspace close history. Keep only navigation data, never live editors.
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use floem::reactive::{SignalGet, SignalUpdate, SignalWith, batch};
use sparrow_core::rope_text_pos::RopeTextPosition;

use super::{
    EditorId, EditorLocation, EditorPosition, EditorTabData, EditorTabId,
    MainSplitData, RwSignal,
};

const LIMIT: usize = 50;

struct ClosedTab {
    group: EditorTabId,
    index: usize,
    location: EditorLocation,
}

#[derive(Default)]
pub(crate) struct ClosedTabs(Vec<ClosedTab>);

impl ClosedTabs {
    fn push(&mut self, tab: ClosedTab) {
        self.0.retain(|old| {
            old.group != tab.group || old.location.path != tab.location.path
        });
        self.0.push(tab);
        if self.0.len() > LIMIT {
            self.0.remove(0);
        }
    }

    fn next_available(
        &mut self,
        remote: bool,
        already_open: impl Fn(EditorTabId, &Path) -> bool,
    ) -> Option<ClosedTab> {
        while let Some(tab) = self.0.pop() {
            let path = &tab.location.path;
            if !already_open(tab.group, path) && (remote || path.is_file()) {
                return Some(tab);
            }
        }
        None
    }

    pub(crate) fn remove(&mut self, path: &Path) {
        self.0.retain(|tab| !tab.location.path.starts_with(path));
    }

    pub(crate) fn retarget(&mut self, resolve: impl Fn(&Path) -> Option<PathBuf>) {
        for tab in &mut self.0 {
            if let Some(path) = resolve(&tab.location.path) {
                tab.location.path = path;
            }
        }
    }
}

impl MainSplitData {
    pub(super) fn remember_closed_tab(
        &self,
        group: EditorTabId,
        index: usize,
        id: EditorId,
    ) {
        let Some(editor) = self.editors.editor_untracked(id) else {
            return;
        };
        let doc = editor.doc();
        let Some(path) = doc
            .content
            .with_untracked(|content| content.path().cloned())
        else {
            return;
        };
        // A deferred close can finish after a deletion removed the document.
        if !self.docs.with_untracked(|docs| {
            docs.get(&path)
                .is_some_and(|current| Rc::ptr_eq(current, &doc))
        }) {
            return;
        }
        let offset = editor.cursor().with_untracked(|cursor| cursor.offset());
        let position = doc
            .buffer
            .with_untracked(|buffer| buffer.offset_to_position(offset));
        let location = EditorLocation {
            path,
            position: Some(EditorPosition::Position(position)),
            scroll_offset: Some(
                editor.viewport().get_untracked().origin().to_vec2(),
            ),
            ignore_unconfirmed: true,
            same_editor_tab: true,
        };
        self.closed_tabs.update(|tabs| {
            tabs.push(ClosedTab {
                group,
                index,
                location,
            })
        });
    }

    pub(crate) fn reopen_closed_tab(&self) {
        let groups = self.editor_tabs.get_untracked();
        let remote = self.common.workspace.kind.is_remote();
        let tab = self
            .closed_tabs
            .try_update(|tabs| {
                tabs.next_available(remote, |id, path| {
                    let is_open = |group: &RwSignal<EditorTabData>| {
                        group.with_untracked(|data| {
                            data.get_editor(self.editors, path).is_some()
                        })
                    };
                    // A surviving split can have its own copy of the file.
                    // When it is gone, avoid duplicating any open copy.
                    match groups.get(&id) {
                        Some(group) => is_open(group),
                        None => groups.values().any(is_open),
                    }
                })
            })
            .flatten();
        let Some(tab) = tab else { return };
        batch(|| {
            self.save_current_jump_location();
            if groups.contains_key(&tab.group) {
                self.active_editor_tab.set(Some(tab.group));
            }
            self.open_location(tab.location, None, Some(tab.index));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floem::peniko::kurbo::Vec2;
    use lsp_types::Position;

    fn tab(group: EditorTabId, index: usize, path: &str) -> ClosedTab {
        ClosedTab {
            group,
            index,
            location: EditorLocation {
                path: path.into(),
                position: Some(EditorPosition::Position(Position::new(
                    index as u32,
                    4,
                ))),
                scroll_offset: Some(Vec2::new(0., index as f64 * 25.)),
                ignore_unconfirmed: true,
                same_editor_tab: true,
            },
        }
    }

    #[test]
    fn most_recent_close_wins_per_split_and_keeps_view_state() {
        let mut tabs = ClosedTabs::default();
        let left = EditorTabId::next();
        let right = EditorTabId::next();
        tabs.push(tab(left, 0, "lib/main.dart"));
        tabs.push(tab(right, 1, "lib/main.dart"));
        let latest = tab(left, 3, "lib/main.dart");
        let expected = latest.location.clone();
        tabs.push(latest);
        let reopened = tabs.next_available(true, |_, _| false).unwrap();
        assert_eq!(reopened.group, left);
        assert_eq!(reopened.index, 3);
        assert_eq!(reopened.location, expected);
        assert_eq!(
            tabs.next_available(true, |_, _| false).unwrap().group,
            right
        );
        assert!(tabs.next_available(true, |_, _| false).is_none());
    }

    #[test]
    fn skips_missing_local_files_and_manual_reopens_in_one_action() {
        let mut tabs = ClosedTabs::default();
        let group = EditorTabId::next();
        let existing = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/main_split/closed_tabs.rs");
        tabs.push(tab(group, 0, path.to_str().unwrap()));
        tabs.push(tab(group, 1, "lib/missing.dart"));
        tabs.push(tab(group, 2, existing));
        let reopened = tabs
            .next_available(false, |_, p| p == Path::new(existing))
            .unwrap();
        assert_eq!(reopened.index, 0);
        assert!(tabs.0.is_empty());
    }

    #[test]
    fn remote_history_follows_moves_and_removes_deleted_subtrees() {
        let mut tabs = ClosedTabs::default();
        let group = EditorTabId::next();
        tabs.push(tab(group, 1, "lib/src/a.dart"));
        tabs.push(tab(group, 2, "lib/src2/b.dart"));
        tabs.retarget(|p| Some(Path::new("pkg").join(p)));
        tabs.remove(Path::new("pkg/lib/src"));
        let reopened = tabs.next_available(true, |_, _| false).unwrap();
        assert_eq!(reopened.location.path, Path::new("pkg/lib/src2/b.dart"));
        assert!(tabs.0.is_empty());
    }

    #[test]
    fn evicts_the_oldest_close() {
        let mut tabs = ClosedTabs::default();
        let group = EditorTabId::next();
        for n in 0..=LIMIT {
            tabs.push(tab(group, n, &format!("lib/{n}.dart")));
        }
        assert_eq!(tabs.0.len(), LIMIT);
        assert_eq!(tabs.0[0].index, 1);
    }
}
