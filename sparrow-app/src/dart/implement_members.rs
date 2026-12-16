use std::path::Path;

use lsp_types::{
    CodeActionKind, CodeActionOrCommand, Diagnostic, DocumentSymbol, Position,
    Range, SymbolKind,
};

use super::DartLspService;

impl DartLspService {
    pub(crate) fn missing_member_actions(
        &self,
        path: &Path,
        position: Position,
        diagnostics: Vec<Diagnostic>,
        callback: impl FnOnce(Result<Vec<CodeActionOrCommand>, String>) + Send + 'static,
    ) {
        if !self.is_available() {
            callback(Err(self.unavailable_reason()));
            return;
        }
        let service = self.clone();
        let request_path = path.to_path_buf();
        self.document_symbols(path, move |symbols| {
            let Some(range) = class_identifier(&symbols, position) else {
                callback(Err("Place the caret inside a Dart class.".into()));
                return;
            };
            let diagnostics: Vec<_> = diagnostics
                .into_iter()
                .filter(|diagnostic| {
                    diagnostic.range.start < range.end
                        && diagnostic.range.end > range.start
                })
                .collect();
            service.code_actions_range_result(
                &request_path,
                range,
                &diagnostics,
                Some(CodeActionKind::QUICKFIX.as_str()),
                move |result| {
                    callback(result.map(|mut actions| {
                        actions.retain(is_missing_member_fix);
                        actions
                    }));
                },
            );
        });
    }
}

fn class_identifier(
    symbols: &[DocumentSymbol],
    position: Position,
) -> Option<Range> {
    symbols.iter().find_map(|symbol| {
        if position < symbol.range.start || position >= symbol.range.end {
            return None;
        }
        if matches!(symbol.kind, SymbolKind::CLASS | SymbolKind::ENUM) {
            return Some(symbol.selection_range);
        }
        class_identifier(symbol.children.as_deref().unwrap_or_default(), position)
    })
}

/// The analyzer exposes this correction as a quick fix, without its internal
/// fix ID. Match its specific title so other class fixes stay in Quick Fix.
fn is_missing_member_fix(action: &CodeActionOrCommand) -> bool {
    let CodeActionOrCommand::CodeAction(action) = action else {
        return false;
    };
    if action.disabled.is_some() {
        return false;
    }
    let Some((count, suffix)) = action
        .title
        .strip_prefix("Create ")
        .and_then(|title| title.split_once(' '))
    else {
        return false;
    };
    count.parse::<usize>().is_ok_and(|count| count > 0)
        && matches!(
            suffix,
            "missing override" | "missing overrides" | "missing override(s)"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_includes_enabled_missing_override_fixes() {
        let action = |title: &str, disabled| {
            CodeActionOrCommand::CodeAction(lsp_types::CodeAction {
                title: title.into(),
                disabled,
                ..Default::default()
            })
        };
        assert!(is_missing_member_fix(&action(
            "Create 1 missing override",
            None
        )));
        assert!(is_missing_member_fix(&action(
            "Create 2 missing overrides",
            None
        )));
        assert!(!is_missing_member_fix(&action(
            "Make class Concrete abstract",
            None
        )));
        assert!(!is_missing_member_fix(&action(
            "Create 1 missing override",
            Some(lsp_types::CodeActionDisabled {
                reason: "Unavailable".into()
            }),
        )));
    }

    #[test]
    #[ignore = "requires SPARROW_TEST_DART_SDK"]
    fn real_analyzer_generates_missing_members_only_for_the_selected_class() {
        use std::{sync::mpsc::channel, time::Duration};

        use crate::dart::lsp::test_workspace;

        let source = concat!(
            "abstract class Base<T> {\n",
            "  T compute({required T value});\n",
            "  T get result;\n",
            "}\n",
            "class First implements Base<String> {\n",
            "  String get result => '';\n",
            "  void other() {}\n",
            "}\n",
            "class Second implements Base<int> {}\n",
        );
        let (service, root) = test_workspace(&[("members.dart", source)]);
        let path = root.path().join("members.dart");
        service.send_change(path.clone(), source.into(), 1);
        let (tx, rx) = channel();
        service.missing_member_actions(
            &path,
            Position::new(6, 9),
            Vec::new(),
            move |result| tx.send(result).unwrap(),
        );
        let actions = rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
        assert_eq!(actions.len(), 1, "{actions:#?}");
        let CodeActionOrCommand::CodeAction(action) = &actions[0] else {
            unreachable!();
        };
        let edit = action
            .edit
            .as_ref()
            .expect("Dart sends edits for this quick fix");
        let files = crate::code_action_preview::edit_files(edit).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, path);
        let edits = &files[0].edits;
        assert!(
            edits
                .iter()
                .all(|edit| (4..=7).contains(&edit.range.start.line))
        );
        let inserted: String =
            edits.iter().map(|edit| edit.new_text.as_str()).collect();
        assert!(inserted.contains("@override"), "{inserted}");
        assert!(
            inserted.contains("String compute({required String value})"),
            "{inserted}"
        );
        assert!(!inserted.contains("get result"), "{inserted}");
    }
}
