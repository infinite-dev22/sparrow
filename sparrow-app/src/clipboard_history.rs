use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

use sparrow_core::register::Clipboard;

const MAX_ENTRIES: usize = 20;
const MAX_ENTRY_BYTES: usize = 256 * 1024;

/// Shared by the editors in one workspace tab. Entries never go to disk.
#[derive(Clone, Default)]
pub(crate) struct ClipboardHistory(Rc<RefCell<VecDeque<Arc<str>>>>);

impl ClipboardHistory {
    pub(crate) fn record(&self, text: &str) {
        if text.is_empty() || text.len() > MAX_ENTRY_BYTES {
            return;
        }
        let mut entries = self.0.borrow_mut();
        entries.retain(|entry| entry.as_ref() != text);
        entries.push_front(text.into());
        entries.truncate(MAX_ENTRIES);
    }

    pub(crate) fn entries(&self) -> Vec<Arc<str>> {
        self.0.borrow().iter().cloned().collect()
    }
}

/// Capture the editor's exact yank, including linewise and multi-caret copies.
/// A history paste supplies its own input without changing the system clipboard.
pub(crate) struct EditorClipboard<'a, C> {
    pub(crate) system: C,
    pub(crate) history: Option<&'a ClipboardHistory>,
    pub(crate) paste: Option<&'a str>,
}

impl<C: Clipboard> Clipboard for EditorClipboard<'_, C> {
    fn put_string(&mut self, value: impl AsRef<str>) {
        if let Some(history) = self.history {
            history.record(value.as_ref());
        }
        self.system.put_string(value);
    }

    fn get_string(&mut self) -> Option<String> {
        self.paste
            .map(str::to_owned)
            .or_else(|| self.system.get_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sparrow_core::{
        buffer::{Buffer, rope_text::RopeText},
        command::EditCommand,
        cursor::{Cursor, CursorMode},
        editor::{Action, EditConf},
        register::Register,
        selection::Selection,
    };

    #[derive(Default)]
    struct TestClipboard(String);

    impl Clipboard for TestClipboard {
        fn get_string(&mut self) -> Option<String> {
            Some(self.0.clone())
        }
        fn put_string(&mut self, value: impl AsRef<str>) {
            self.0 = value.as_ref().to_owned();
        }
    }

    #[test]
    fn history_is_bounded_unique_and_workspace_local() {
        let history = ClipboardHistory::default();
        for i in 0..=MAX_ENTRIES {
            history.record(&i.to_string());
        }
        history.record("1");
        history.record("");
        history.record(&"x".repeat(MAX_ENTRY_BYTES + 1));
        let entries = history.entries();
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert_eq!(entries[0].as_ref(), "1");
        assert_eq!(entries[1].as_ref(), MAX_ENTRIES.to_string());
        assert!(!entries.iter().any(|entry| entry.as_ref() == "0"));
        assert!(ClipboardHistory::default().entries().is_empty());
    }

    #[test]
    fn copy_cut_and_history_paste_reuse_editor_actions_and_undo() {
        let history = ClipboardHistory::default();
        let mut clipboard = EditorClipboard {
            system: TestClipboard::default(),
            history: Some(&history),
            paste: None,
        };
        let mut buffer = Buffer::new("café\nText");
        let mut register = Register::default();
        let mut edit = |cmd, selection, paste| {
            clipboard.paste = paste;
            let mut cursor = Cursor::new(CursorMode::Insert(selection), None, None);
            Action::do_edit(
                &mut cursor,
                &mut buffer,
                &cmd,
                &mut clipboard,
                &mut register,
                EditConf {
                    comment_token: "//",
                    modal: false,
                    smart_tab: false,
                    keep_indent: true,
                    auto_indent: true,
                },
            );
        };
        edit(EditCommand::ClipboardCopy, Selection::region(0, 5), None);
        edit(EditCommand::ClipboardCut, Selection::region(6, 10), None);
        let entries = history.entries();
        assert_eq!(entries, vec![Arc::<str>::from("Text"), "café".into()]);
        edit(
            EditCommand::ClipboardPaste,
            Selection::caret(6),
            Some(entries[1].as_ref()),
        );
        assert_eq!(buffer.text().to_string(), "café\ncafé");
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), "café\n");
        clipboard.paste = None;
        assert_eq!(clipboard.get_string().as_deref(), Some("Text"));
        clipboard.history = None;
        clipboard.put_string("local input");
        assert_eq!(history.entries(), entries);
    }
}
