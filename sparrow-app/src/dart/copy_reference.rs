use std::path::Path;

use lsp_types::{DocumentSymbol, Position, SymbolKind};

use super::DartLspService;

impl DartLspService {
    pub(crate) fn qualified_reference(
        &self,
        path: &Path,
        position: Position,
        callback: impl FnOnce(Result<String, String>) + Send + 'static,
    ) {
        let service = self.clone();
        let source = path.to_owned();
        self.definition_result(path, position, move |result| {
            let locations = match result {
                Ok(locations) => locations,
                Err(error) => return callback(Err(error)),
            };
            let (file, target) = match locations.as_slice() {
                // Some declarations have no separate definition target.
                [] => (source, position),
                [location] => {
                    let Ok(file) = location.uri.to_file_path() else {
                        return callback(Err("The declaration has no source file.".into()));
                    };
                    (file, location.range.start)
                }
                _ => return callback(Err("The symbol has multiple definitions.".into())),
            };
            service.document_symbols(&file, move |symbols| {
                callback(reference_at(&symbols, target).ok_or_else(|| {
                    "Place the caret on a top-level Dart declaration or type member.".into()
                }));
            });
        });
    }
}

fn reference_at(symbols: &[DocumentSymbol], target: Position) -> Option<String> {
    for symbol in symbols {
        if target < symbol.range.start || target >= symbol.range.end {
            continue;
        }
        // A local variable lies inside its method's range but must not copy
        // the enclosing method's name.
        if symbol.selection_range.start <= target
            && target < symbol.selection_range.end
        {
            return Some(symbol.name.clone());
        }
        if !matches!(
            symbol.kind,
            SymbolKind::CLASS
                | SymbolKind::INTERFACE
                | SymbolKind::STRUCT
                | SymbolKind::ENUM
                | SymbolKind::NAMESPACE
        ) {
            continue;
        }
        let children = symbol.children.as_deref().unwrap_or_default();
        if let Some(member) = children.iter().find(|child| {
            child.selection_range.start <= target
                && target < child.selection_range.end
        }) {
            // Dart already qualifies constructor names, including named ones.
            return Some(if member.kind == SymbolKind::CONSTRUCTOR {
                member.name.clone()
            } else {
                format!("{}.{}", symbol.name, member.name)
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn resolves_only_identifiers_in_the_outline() {
        let symbols = serde_json::from_value::<Vec<DocumentSymbol>>(serde_json::json!([{
            "name":"Counter","kind":5,
            "range":{"start":{"line":0,"character":0},"end":{"line":4,"character":1}},
            "selectionRange":{"start":{"line":0,"character":6},"end":{"line":0,"character":13}},
            "children":[
                {"name":"Counter.zero","kind":9,
                "range":{"start":{"line":1,"character":2},"end":{"line":1,"character":17}},
                "selectionRange":{"start":{"line":1,"character":10},"end":{"line":1,"character":14}}},
                {"name":"increment","kind":6,
                "range":{"start":{"line":2,"character":2},"end":{"line":3,"character":3}},
                "selectionRange":{"start":{"line":2,"character":7},"end":{"line":2,"character":16}}}
            ]
        }])).unwrap();
        let at = |line, col| reference_at(&symbols, Position::new(line, col));
        assert_eq!(at(0, 7).as_deref(), Some("Counter"));
        assert_eq!(at(1, 10).as_deref(), Some("Counter.zero"));
        assert_eq!(at(2, 7).as_deref(), Some("Counter.increment"));
        assert_eq!(at(2, 16), None);
        assert_eq!(at(3, 1), None);
    }

    #[test]
    #[ignore = "requires SPARROW_TEST_DART_SDK"]
    fn resolves_unsaved_usages_against_an_unopened_library() {
        let (service, root) = super::super::lsp::test_workspace(&[
            (
                "model.dart",
                "class Counter { Counter.zero(); int count = 0; void increment() { count++; } }\nenum Status { ready }\n",
            ),
            ("main.dart", ""),
        ]);
        let path = root.path().join("main.dart");
        let source = "import 'model.dart';\nvoid main() { final c = Counter.zero(); c.increment(); print(c.count); print(Status.ready); }";
        service.send_change(path.clone(), source.into(), 1);
        for (word, expected) in [
            ("main()", "main"),
            ("zero()", "Counter.zero"),
            ("increment()", "Counter.increment"),
            ("count)", "Counter.count"),
            ("ready", "Status.ready"),
        ] {
            let column = source.lines().nth(1).unwrap().find(word).unwrap();
            let (send, recv) = mpsc::channel();
            service.qualified_reference(
                &path,
                Position::new(1, column as u32),
                move |result| {
                    send.send(result).unwrap();
                },
            );
            assert_eq!(
                recv.recv_timeout(Duration::from_secs(20)).unwrap(),
                Ok(expected.to_owned()),
                "{word}"
            );
        }
    }
}
