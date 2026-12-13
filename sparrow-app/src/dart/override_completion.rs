use std::path::Path;

use lsp_types::{CompletionItem, CompletionTextEdit, Position};

use super::DartLspService;

impl DartLspService {
    pub(crate) fn override_completions(
        &self,
        path: &Path,
        position: Position,
        callback: impl FnOnce(Vec<CompletionItem>) + Send + 'static,
    ) {
        let service = self.clone();
        let request_path = path.to_path_buf();
        self.completion_with_trigger(
            path,
            position.line,
            position.character,
            1, // Invoked explicitly.
            None,
            move |items, incomplete| {
                let overrides = filter_overrides(items);
                if overrides.is_empty() && incomplete {
                    // The analyzer can time out before computing overrides.
                    service.completion_with_trigger(
                        &request_path,
                        position.line,
                        position.character,
                        3, // Trigger for an incomplete completion list.
                        None,
                        move |items, _| callback(filter_overrides(items)),
                    );
                } else {
                    callback(overrides);
                }
            },
        );
    }
}

fn filter_overrides(items: Option<Vec<CompletionItem>>) -> Vec<CompletionItem> {
    let mut items = items.unwrap_or_default();
    items.retain(is_override);
    items
}

/// The Dart analyzer labels generated member completions with this prefix.
/// Its ordinary identifier completions use the member name alone.
pub(crate) fn is_override(item: &CompletionItem) -> bool {
    item.label.starts_with("override ")
}

pub(crate) fn has_override_text(item: &CompletionItem) -> bool {
    let text = match &item.text_edit {
        Some(CompletionTextEdit::Edit(edit)) => Some(edit.new_text.as_str()),
        Some(CompletionTextEdit::InsertAndReplace(edit)) => {
            Some(edit.new_text.as_str())
        }
        None => item.insert_text.as_deref(),
    };
    text.is_some_and(|text| !text.trim().is_empty() && text != item.label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_override_stubs_from_annotation_and_plain_completion_labels() {
        for label in ["override", "describe()", "Override anything"] {
            assert!(!is_override(&CompletionItem::new_simple(
                label.into(),
                String::new()
            )));
        }
        let mut item = CompletionItem::new_simple(
            "override describe() { … }".into(),
            String::new(),
        );
        assert!(is_override(&item));
        assert!(!has_override_text(&item));
        item.insert_text = Some(item.label.clone());
        assert!(!has_override_text(&item));
        item.insert_text =
            Some("@override\nString describe() => super.describe();".into());
        assert!(has_override_text(&item));
    }

    #[test]
    #[ignore = "requires SPARROW_TEST_DART_SDK"]
    fn real_analyzer_resolves_optional_overrides_and_adds_required_imports() {
        use crate::dart::lsp::test_workspace;
        use std::{sync::mpsc::channel, time::Duration};

        let child = "import 'base.dart';\nclass Child extends Base<String> {\n  @override\n  String unchanged() => '';\n  \n}\n";
        let base = concat!(
            "import 'model.dart';\n",
            "class Base<T> {\n",
            "  T transform({required T value}) => value;\n",
            "  Model describe(Model value) => value;\n",
            "  String unchanged() => '';\n",
            "}\n",
        );
        let (service, root) = test_workspace(&[
            ("base.dart", base),
            ("model.dart", "class Model {}\n"),
            ("child.dart", child),
        ]);
        let path = root.path().join("child.dart");
        service.send_change(path.clone(), child.into(), 1);
        let timeout = Duration::from_secs(30);
        let (tx, rx) = channel();
        service.document_symbols(&path, move |symbols| tx.send(symbols).unwrap());
        assert!(
            rx.recv_timeout(timeout)
                .unwrap()
                .iter()
                .any(|symbol| symbol.name == "Child")
        );
        let (tx, rx) = channel();
        service.override_completions(&path, Position::new(4, 2), move |items| {
            tx.send(items).unwrap();
        });
        let candidates = rx.recv_timeout(timeout).unwrap();
        assert!(
            !candidates
                .iter()
                .any(|item| item.filter_text.as_deref() == Some("unchanged"))
        );
        let resolve = |name| {
            let item = candidates
                .iter()
                .find(|item| item.filter_text.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("missing override for {name}"))
                .clone();
            let (tx, rx) = channel();
            service.resolve_completion(item, move |item| tx.send(item).unwrap());
            rx.recv_timeout(timeout).unwrap().unwrap()
        };
        let generic = resolve("transform");
        let Some(CompletionTextEdit::Edit(edit)) = generic.text_edit else {
            panic!("expected a replacement edit for transform")
        };
        assert!(
            edit.new_text
                .contains("String transform({required String value})"),
            "{edit:?}"
        );
        assert!(
            edit.new_text.contains("super.transform(value: value)"),
            "{edit:?}"
        );

        let imported = resolve("describe");
        assert!(has_override_text(&imported));
        let Some(CompletionTextEdit::Edit(main_edit)) = imported.text_edit else {
            panic!("expected a replacement edit for describe")
        };
        let mut edits = imported.additional_text_edits.unwrap_or_default();
        edits.push(main_edit);
        let result = crate::code_action_preview::edited(child, &edits).unwrap();
        assert!(result.contains("import 'model.dart';"), "{result}");
        assert!(result.contains("Model describe(Model value)"), "{result}");
    }
}
