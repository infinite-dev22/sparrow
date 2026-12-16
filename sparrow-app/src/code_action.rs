use std::rc::Rc;

use floem::{
    keyboard::Modifiers,
    peniko::kurbo::Rect,
    reactive::{RwSignal, Scope, SignalGet, SignalUpdate},
};
use lsp_types::CodeActionOrCommand;
use sparrow_core::{command::FocusCommand, mode::Mode, movement::Movement};
use sparrow_rpc::plugin::PluginId;

use crate::{
    command::{CommandExecuted, CommandKind, InternalCommand},
    keypress::{KeyPressFocus, condition::Condition},
    window_tab::{CommonData, Focus},
};

pub(crate) const DART_SURROUND_KIND: &str = "refactor.surround";
pub(crate) const DART_UNWRAP_KIND: &str = "refactor.unwrap";

pub(crate) fn dart_unwrap_actions(
    path: &std::path::Path,
    buffer: &sparrow_core::buffer::Buffer,
    syntax: &sparrow_core::syntax::Syntax,
    offset: usize,
) -> Vec<CodeActionOrCommand> {
    use lsp_types::{
        CodeAction, CodeActionKind, Range, TextEdit, Url, WorkspaceEdit,
    };
    use sparrow_core::{
        buffer::rope_text::RopeText, rope_text_pos::RopeTextPosition,
    };
    use std::collections::HashMap;

    let Ok(uri) = Url::from_file_path(path) else {
        return Vec::new();
    };
    if syntax.rev != buffer.rev() {
        return Vec::new();
    }
    syntax
        .dart_unwrap_edits(offset)
        .into_iter()
        .map(|edit| {
            let range = Range::new(
                buffer.offset_to_position(edit.target.start),
                buffer.offset_to_position(edit.target.end),
            );
            let new_text = edit.keep.map_or_else(String::new, |body| {
                buffer.slice_to_cow(body).into_owned()
            });
            CodeActionOrCommand::CodeAction(CodeAction {
                title: edit.title.into(),
                kind: Some(CodeActionKind::new(DART_UNWRAP_KIND)),
                edit: Some(WorkspaceEdit {
                    changes: Some(HashMap::from([(
                        uri.clone(),
                        vec![TextEdit { range, new_text }],
                    )])),
                    ..Default::default()
                }),
                ..Default::default()
            })
        })
        .collect()
}

pub(crate) fn is_dart_surround(action: &CodeActionOrCommand) -> bool {
    matches!(action, CodeActionOrCommand::CodeAction(action)
    if action.kind.as_ref().is_some_and(|kind| {
        kind.as_str().strip_prefix(DART_SURROUND_KIND)
            .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('.'))
    }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CodeActionStatus {
    Inactive,
    Active,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ActionRequestState {
    Loading,
    #[default]
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScoredCodeActionItem {
    pub item: CodeActionOrCommand,
    pub plugin_id: PluginId,
    pub score: i64,
    pub indices: Vec<usize>,
}

impl ScoredCodeActionItem {
    pub fn title(&self) -> &str {
        match &self.item {
            CodeActionOrCommand::Command(c) => &c.title,
            CodeActionOrCommand::CodeAction(c) => &c.title,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CodeActionData {
    pub status: RwSignal<CodeActionStatus>,
    pub active: RwSignal<usize>,
    pub request_id: usize,
    pub items_version: usize,
    pub request_state: ActionRequestState,
    pub request_kind: Option<String>,
    pub input_id: usize,
    pub offset: usize,
    pub items: im::Vector<ScoredCodeActionItem>,
    pub filtered_items: im::Vector<ScoredCodeActionItem>,
    pub layout_rect: Rect,
    pub mouse_click: bool,
    pub origin: Option<(std::path::PathBuf, u64)>,
    pub preview: RwSignal<crate::code_action_preview::Preview>,
    pub show_preview: RwSignal<bool>,
    pub common: Rc<CommonData>,
}

impl KeyPressFocus for CodeActionData {
    fn get_mode(&self) -> Mode {
        Mode::Insert
    }

    fn check_condition(&self, condition: Condition) -> bool {
        matches!(condition, Condition::ListFocus | Condition::ModalFocus)
    }

    fn run_command(
        &self,
        command: &crate::command::SparrowCommand,
        _count: Option<usize>,
        _mods: Modifiers,
    ) -> crate::command::CommandExecuted {
        match &command.kind {
            CommandKind::Focus(cmd) => self.run_focus_command(cmd),
            _ => CommandExecuted::No,
        }
    }

    fn receive_char(&self, _c: &str) {}
}

fn action_priority(action: &CodeActionOrCommand) -> u8 {
    match action {
        CodeActionOrCommand::CodeAction(action) if action.disabled.is_some() => 4,
        CodeActionOrCommand::CodeAction(action)
            if action.is_preferred == Some(true) =>
        {
            0
        }
        CodeActionOrCommand::CodeAction(action)
            if action
                .kind
                .as_ref()
                .is_some_and(|kind| kind.as_str().starts_with("quickfix")) =>
        {
            1
        }
        CodeActionOrCommand::CodeAction(action)
            if action
                .kind
                .as_ref()
                .is_some_and(|kind| kind.as_str().starts_with("refactor")) =>
        {
            2
        }
        _ => 3,
    }
}

impl CodeActionData {
    pub fn new(cx: Scope, common: Rc<CommonData>) -> Self {
        let status = cx.create_rw_signal(CodeActionStatus::Inactive);
        let active = cx.create_rw_signal(0);

        let code_action = Self {
            status,
            active,
            request_id: 0,
            items_version: 0,
            request_state: ActionRequestState::Ready,
            request_kind: None,
            input_id: 0,
            offset: 0,
            items: im::Vector::new(),
            filtered_items: im::Vector::new(),
            layout_rect: Rect::ZERO,
            mouse_click: false,
            origin: None,
            preview: cx.create_rw_signal(Default::default()),
            show_preview: cx.create_rw_signal(true),
            common,
        };

        {
            let code_action = code_action.clone();
            cx.create_effect(move |_| {
                let focus = code_action.common.focus.get();
                if focus != Focus::CodeAction
                    && code_action.status.get_untracked()
                        != CodeActionStatus::Inactive
                {
                    code_action.cancel();
                }
            })
        }

        code_action
    }

    pub fn next(&self) {
        let active = self.active.get_untracked();
        let new =
            Movement::Down.update_index(active, self.filtered_items.len(), 1, true);
        self.active.set(new);
    }

    pub fn previous(&self) {
        let active = self.active.get_untracked();
        let new =
            Movement::Up.update_index(active, self.filtered_items.len(), 1, true);
        self.active.set(new);
    }

    pub fn next_page(&self) {
        let config = self.common.config.get_untracked();
        let count = ((self.layout_rect.size().height
            / config.editor.line_height() as f64)
            .floor() as usize)
            .saturating_sub(1);
        let active = self.active.get_untracked();
        let new = Movement::Down.update_index(
            active,
            self.filtered_items.len(),
            count,
            false,
        );
        self.active.set(new);
    }

    pub fn previous_page(&self) {
        let config = self.common.config.get_untracked();
        let count = ((self.layout_rect.size().height
            / config.editor.line_height() as f64)
            .floor() as usize)
            .saturating_sub(1);
        let active = self.active.get_untracked();
        let new = Movement::Up.update_index(
            active,
            self.filtered_items.len(),
            count,
            false,
        );
        self.active.set(new);
    }

    pub fn show(
        &mut self,
        plugin_id: PluginId,
        code_actions: im::Vector<CodeActionOrCommand>,
        offset: usize,
        mouse_click: bool,
    ) {
        self.active.set(0);
        self.status.set(CodeActionStatus::Active);
        self.offset = offset;
        self.mouse_click = mouse_click;
        self.request_kind = None;
        self.request_id += 1;
        self.replace_items(plugin_id, code_actions);
        self.common.focus.set(Focus::CodeAction);
    }

    pub fn status_message(&self) -> String {
        let surround = self.request_kind.as_deref() == Some(DART_SURROUND_KIND);
        let unwrap = self.request_kind.as_deref() == Some(DART_UNWRAP_KIND);
        match &self.request_state {
            ActionRequestState::Loading if unwrap => "Finding Unwrap/Remove actions…".into(),
            ActionRequestState::Ready if unwrap => "Place the caret inside a Dart if or try statement.".into(),
            ActionRequestState::Loading if surround => "Finding Surround With actions…".into(),
            ActionRequestState::Ready if surround => {
                "No Surround With actions here. Try selecting complete Dart statements.".into()
            }
            ActionRequestState::Loading => "Finding quick fixes…".into(),
            ActionRequestState::Ready => "No quick fixes available".into(),
            ActionRequestState::Failed(error) => error.clone(),
        }
    }

    pub fn replace_items(
        &mut self,
        plugin_id: PluginId,
        code_actions: im::Vector<CodeActionOrCommand>,
    ) {
        self.items_version += 1;
        self.request_state = ActionRequestState::Ready;
        self.active.set(0);
        let mut code_actions: Vec<_> = code_actions.into_iter().collect();
        // Keep server ordering within groups, with fixes ahead of file-wide tools.
        code_actions.sort_by_key(action_priority);
        self.items = code_actions
            .into_iter()
            .map(|code_action| ScoredCodeActionItem {
                item: code_action,
                plugin_id,
                score: 0,
                indices: Vec::new(),
            })
            .collect();
        self.filtered_items = self.items.clone();
    }

    pub fn cancel(&self) {
        self.status.set(CodeActionStatus::Inactive);
        if self.common.focus.get_untracked() == Focus::CodeAction {
            self.common.focus.set(Focus::Workbench);
            self.common
                .window_common
                .app_view_id
                .get_untracked()
                .request_focus();
        }
    }

    pub fn select(&self) {
        if let crate::code_action_preview::Preview::Ready(prepared) =
            self.preview.get_untracked()
        {
            self.common.internal_command.send(
                InternalCommand::ApplyCodeActionPreview {
                    prepared: *prepared,
                },
            );
            self.cancel();
        }
    }

    fn run_focus_command(&self, cmd: &FocusCommand) -> CommandExecuted {
        match cmd {
            FocusCommand::ModalClose => {
                self.cancel();
            }
            FocusCommand::ListNext => {
                self.next();
            }
            FocusCommand::ListNextPage => {
                self.next_page();
            }
            FocusCommand::ListPrevious => {
                self.previous();
            }
            FocusCommand::ListPreviousPage => {
                self.previous_page();
            }
            FocusCommand::ListSelect => {
                self.select();
            }
            _ => return CommandExecuted::No,
        }
        CommandExecuted::Yes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn unwrap_actions_preview_and_apply_the_same_scoped_dart_edit() {
        use lapce_xi_rope::Rope;
        use sparrow_core::{
            buffer::{Buffer, rope_text::RopeText},
            editor::EditType,
            language::SparrowLanguage,
            rope_text_pos::RopeTextPosition,
            selection::Selection,
            syntax::Syntax,
        };

        let source = "void f() { if (ready) { final value = 'café'; print(value); } else { wait(); } }";
        let expected = "void f() { { final value = 'café'; print(value); } }";
        let mut buffer = Buffer::new(source);
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(buffer.rev(), Rope::from(source), None);
        let path = std::env::temp_dir().join("unwrap-example.dart");
        let actions = dart_unwrap_actions(
            &path,
            &buffer,
            &syntax,
            source.find("print").unwrap(),
        );
        let CodeActionOrCommand::CodeAction(action) = &actions[0] else {
            panic!("expected an edit")
        };
        let files =
            crate::code_action_preview::edit_files(action.edit.as_ref().unwrap())
                .unwrap();
        let edits = &files[0].edits;
        assert_eq!(
            crate::code_action_preview::edited(source, edits).unwrap(),
            expected
        );
        let edit = &edits[0];
        let selection = Selection::region(
            buffer.offset_of_position(&edit.range.start),
            buffer.offset_of_position(&edit.range.end),
        );
        buffer.edit([(selection, edit.new_text.as_str())], EditType::Other);
        assert_eq!(buffer.text().to_string(), expected);
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), source);
    }

    #[test]
    fn surround_matches_only_the_dart_action_family() {
        for (kind, expected) in [
            ("refactor.surround", true),
            ("refactor.surround.tryCatch", true),
            ("refactor.surrounding", false),
            ("refactor.extract", false),
        ] {
            let action = CodeActionOrCommand::CodeAction(lsp_types::CodeAction {
                title: "Surround with something".into(),
                kind: Some(lsp_types::CodeActionKind::new(kind)),
                ..Default::default()
            });
            assert_eq!(is_dart_surround(&action), expected, "{kind}");
        }
    }

    #[test]
    #[ignore = "requires an installed Dart SDK"]
    fn surround_uses_analyzer_edits_for_the_selected_statements() {
        use lsp_types::{Position, Range};
        use sparrow_core::{
            buffer::{Buffer, rope_text::RopeText},
            editor::EditType,
            rope_text_pos::RopeTextPosition,
            selection::Selection,
        };
        use std::{fs, sync::mpsc, time::Duration};

        let workspace = tempfile::tempdir().unwrap();
        let path = workspace.path().join("main.dart");
        let source = "void f() {\n  print('🙂');\n  print(2);\n}\n";
        fs::write(&path, source).unwrap();
        fs::write(
            workspace.path().join("pubspec.yaml"),
            "name: surround_test\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\n",
        )
        .unwrap();
        let (service, _notifications) =
            crate::dart::DartLspService::spawn_for_templates(
                workspace.path().into(),
            );
        service.sync_document(path.clone(), Some((source.into(), 1)));
        let (ready, analysis) = mpsc::channel();
        service.request_async(
            "dart/workspace/analysis/complete",
            serde_json::Value::Null,
            move |response| {
                let _ = ready.send(response);
            },
        );
        let analysis = analysis.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(analysis.get("error").is_none(), "{analysis}");
        let (send, result) = mpsc::channel();
        service.code_actions_range_result(
            &path,
            Range::new(Position::new(1, 2), Position::new(2, 11)),
            &[],
            Some(DART_SURROUND_KIND),
            move |actions| {
                let _ = send.send(actions);
            },
        );
        let actions = result
            .recv_timeout(Duration::from_secs(20))
            .unwrap()
            .unwrap();
        service.shutdown_template_session();

        assert!(actions.iter().all(is_dart_surround));
        for kind in ["refactor.surround.block", "refactor.surround.tryCatch"] {
            let edit = actions
                .iter()
                .find_map(|action| match action {
                    CodeActionOrCommand::CodeAction(action)
                        if action
                            .kind
                            .as_ref()
                            .is_some_and(|actual| actual.as_str() == kind) =>
                    {
                        action.edit.as_ref()
                    }
                    _ => None,
                })
                .expect(kind);
            let files = crate::code_action_preview::edit_files(edit).unwrap();
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].path, path);
            let edits = &files[0].edits;
            let preview = crate::code_action_preview::edited(source, edits).unwrap();
            let mut buffer = Buffer::new(source);
            let replacements = edits
                .iter()
                .map(|edit| {
                    let start = buffer.offset_of_position(&edit.range.start);
                    let end = buffer.offset_of_position(&edit.range.end);
                    (Selection::region(start, end), edit.new_text.as_str())
                })
                .collect::<Vec<_>>();
            buffer.edit(replacements, EditType::Completion);
            assert_eq!(buffer.text().to_string(), preview);
            assert!(preview.contains("    print('🙂');\n    print(2);"));
            buffer.do_undo().unwrap();
            assert_eq!(buffer.text().to_string(), source);
        }
    }

    #[test]
    fn fixes_precede_source_tools_and_disabled_actions() {
        let action = |kind, preferred: bool, disabled: bool| {
            CodeActionOrCommand::CodeAction(lsp_types::CodeAction {
                title: String::new(),
                kind: Some(lsp_types::CodeActionKind::new(kind)),
                is_preferred: Some(preferred),
                disabled: disabled.then(|| lsp_types::CodeActionDisabled {
                    reason: "Unavailable".into(),
                }),
                ..Default::default()
            })
        };
        assert!(
            action_priority(&action("quickfix", false, false))
                < action_priority(&action("source.organizeImports", false, false))
        );
        assert!(
            action_priority(&action("quickfix", true, false))
                < action_priority(&action("quickfix", false, false))
        );
        assert!(
            action_priority(&action("quickfix", true, true))
                > action_priority(&action("source", false, false))
        );
    }
}
