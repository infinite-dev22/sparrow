use std::collections::BTreeMap;

use floem::reactive::SignalWith;
use lapce_xi_rope::Rope;
use sparrow_rpc::buffer::BufferId;

use crate::{editor_tab::EditorTabChild, main_split::MainSplitData};

/// Snapshot live tabs, since the document cache can also hold closed files.
/// Path order keeps cycling stable and collapses split views of the same file.
pub(super) fn other_texts(split: &MainSplitData, active: BufferId) -> Vec<Rope> {
    let mut files = BTreeMap::new();
    split.editor_tabs.with_untracked(|tabs| {
        for tab in tabs.values() {
            tab.with_untracked(|tab| {
                for (_, _, child) in &tab.children {
                    let EditorTabChild::Editor(id) = child else {
                        continue;
                    };
                    let Some(editor) = split.editors.editor_untracked(*id) else {
                        continue;
                    };
                    let doc = editor.doc();
                    if doc.buffer_id == active || !doc.loaded() {
                        continue;
                    }
                    if let Some(path) = doc
                        .content
                        .with_untracked(|content| content.path().cloned())
                    {
                        files.entry(path).or_insert_with(|| editor.text());
                    }
                }
            });
        }
    });
    files.into_values().collect()
}
