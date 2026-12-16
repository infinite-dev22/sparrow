use std::path::Path;

use lsp_types::{Position, TypeHierarchyItem};
use serde_json::{Value, json};

use super::DartLspService;

pub(crate) type Types = Result<Vec<TypeHierarchyItem>, String>;

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Super,
    Sub,
}

impl DartLspService {
    pub(crate) fn prepare_type_hierarchy(
        &self,
        path: &Path,
        position: Position,
        callback: impl FnOnce(Types) + Send + 'static,
    ) {
        let Ok(uri) = lsp_types::Url::from_file_path(path) else {
            callback(Err("The Dart file does not have a valid file URI.".into()));
            return;
        };
        self.request_async(
            "textDocument/prepareTypeHierarchy",
            json!({ "textDocument": { "uri": uri }, "position": position }),
            move |response| callback(parse_items(response)),
        );
    }

    pub(crate) fn related_types(
        &self,
        item: &TypeHierarchyItem,
        direction: Direction,
        callback: impl FnOnce(Types) + Send + 'static,
    ) {
        let method = match direction {
            Direction::Super => "typeHierarchy/supertypes",
            Direction::Sub => "typeHierarchy/subtypes",
        };
        self.request_async(method, json!({ "item": item }), move |response| {
            callback(parse_items(response));
        });
    }
}

fn parse_items(mut response: Value) -> Types {
    if let Some(error) = response.get("error") {
        return Err(error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Dart analysis could not resolve the type hierarchy.")
            .into());
    }
    match response
        .as_object_mut()
        .and_then(|response| response.remove("result"))
    {
        Some(Value::Null) => Ok(Vec::new()),
        Some(items) => serde_json::from_value(items)
            .map_err(|_| "Dart analysis returned an invalid type hierarchy.".into()),
        None => Err("Dart analysis did not return a type hierarchy.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_empty_hierarchies_from_errors_and_preserves_item_data() {
        assert!(parse_items(json!({ "result": null })).unwrap().is_empty());
        assert_eq!(
            parse_items(json!({ "error": { "message": "Analysis unavailable" } }))
                .unwrap_err(),
            "Analysis unavailable"
        );
        assert!(parse_items(json!({ "result": false })).is_err());
        let position = json!({ "line": 1, "character": 4 });
        let range = json!({ "start": position, "end": position });
        let data = json!({ "symbol": ["package:example/example.dart", "Base"] });
        let result = parse_items(json!({
            "result": [{
                "name": "Base", "kind": 5, "uri": "file:///example.dart",
                "range": range, "selectionRange": range, "data": data
            }]
        }))
        .unwrap();
        assert_eq!(json!(result[0])["data"], data);
    }

    #[test]
    #[ignore = "requires SPARROW_TEST_DART_SDK"]
    fn real_analyzer_resolves_and_traverses_dart_types() {
        use std::{sync::mpsc::channel, time::Duration};

        use crate::dart::lsp::test_workspace;

        let source = "abstract class Base {}\nabstract class A implements Base {}\nabstract class B extends A {}\nclass C extends B {}\n";
        let (service, root) = test_workspace(&[("types.dart", source)]);
        let path = root.path().join("types.dart");
        let timeout = Duration::from_secs(30);
        service.send_change(path.clone(), source.into(), 1);
        let (tx, rx) = channel();
        service.prepare_type_hierarchy(&path, Position::new(1, 15), move |items| {
            tx.send(items).unwrap();
        });
        let items = rx.recv_timeout(timeout).unwrap().unwrap();
        assert_eq!(items.len(), 1);
        let root = &items[0];
        assert_eq!(root.name, "A");

        let related = |item: &TypeHierarchyItem, direction| {
            let (tx, rx) = channel();
            service.related_types(item, direction, move |items| {
                tx.send(items).unwrap()
            });
            rx.recv_timeout(timeout).unwrap().unwrap()
        };
        assert!(
            related(root, Direction::Super)
                .iter()
                .any(|item| item.name == "Base")
        );
        let children = related(root, Direction::Sub);
        let child = children.iter().find(|item| item.name == "B").unwrap();
        let descendants = related(child, Direction::Sub);
        assert!(descendants.iter().any(|item| item.name == "C"));
    }
}
