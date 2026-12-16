use std::time::Duration;

use floem::action::exec_after;
use lsp_types::{SymbolInformation, SymbolKind};

use super::*;

impl PaletteData {
    pub(super) fn get_workspace_symbols(&self, kind: PaletteKind) {
        let classes = kind == PaletteKind::WorkspaceClass;
        let noun = if classes {
            "classes and types"
        } else {
            "symbols"
        };
        self.items.set(Vector::new());
        self.filtered_items.set(Vector::new());
        let query = self.input.get_untracked().input.trim().to_owned();
        if query.is_empty() {
            self.source_message
                .set(format!("Type a name to search for {noun}"));
            return;
        }

        self.source_message.set(format!("Searching for {noun}…"));
        let run = self.run_id.get_untracked();
        let palette = self.clone();
        exec_after(Duration::from_millis(120), move |_| {
            if !palette.query_active(run) {
                return;
            }
            let target = palette.clone();
            let send = create_ext_action(
                palette.common.scope,
                move |symbols: Vec<SymbolInformation>| {
                    if !target.query_active(run) {
                        return;
                    }
                    let items = symbols
                        .into_iter()
                        .filter(|symbol| {
                            !classes || is_type_declaration(symbol.kind)
                        })
                        .filter_map(workspace_symbol_item)
                        .collect();
                    target.source_message.set(format!("No matching {noun}"));
                    target.items.set(items);
                },
            );
            let analyzer = &palette.common.dart_lsp;
            if analyzer.is_available() {
                analyzer.workspace_symbols(&query, send);
            } else {
                // Keep the existing plugin provider for workspaces without Dart.
                palette
                    .common
                    .proxy
                    .get_workspace_symbols(query, move |result| {
                        send(match result {
                            Ok(ProxyResponse::GetWorkspaceSymbols { symbols }) => {
                                symbols
                            }
                            _ => Vec::new(),
                        });
                    });
            }
        });
    }
}

fn is_type_declaration(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::CLASS
            | SymbolKind::INTERFACE
            | SymbolKind::ENUM
            | SymbolKind::STRUCT
    )
}

fn workspace_symbol_item(symbol: SymbolInformation) -> Option<PaletteItem> {
    let path = symbol.location.uri.to_file_path().ok()?;
    Some(PaletteItem {
        filter_text: symbol.name.clone(),
        content: PaletteItemContent::WorkspaceSymbol {
            kind: symbol.kind,
            name: symbol.name,
            container_name: symbol.container_name,
            location: EditorLocation {
                path,
                position: Some(EditorPosition::Position(
                    symbol.location.range.start,
                )),
                scroll_offset: None,
                ignore_unconfirmed: false,
                same_editor_tab: false,
            },
        },
        score: 0,
        indices: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_class_distinguishes_types_from_members() {
        for kind in [
            SymbolKind::CLASS,
            SymbolKind::ENUM,
            SymbolKind::INTERFACE,
            SymbolKind::STRUCT,
        ] {
            assert!(is_type_declaration(kind));
        }
        for kind in [
            SymbolKind::ENUM_MEMBER,
            SymbolKind::METHOD,
            SymbolKind::CONSTRUCTOR,
            SymbolKind::FUNCTION,
            SymbolKind::FIELD,
        ] {
            assert!(!is_type_declaration(kind));
        }
    }

    #[test]
    fn workspace_class_prefix_switches_back_to_symbol_and_file_search() {
        let mut input = PaletteInput {
            input: String::new(),
            kind: PaletteKind::File,
        };
        for (raw, kind, query) in [
            ("##", PaletteKind::WorkspaceClass, ""),
            ("##Café", PaletteKind::WorkspaceClass, "Café"),
            ("#Café", PaletteKind::WorkspaceSymbol, "Café"),
            ("Café", PaletteKind::File, "Café"),
        ] {
            input.update_input(raw.into(), PaletteKind::WorkspaceClass);
            assert_eq!(input.kind, kind);
            assert_eq!(input.input, query);
        }
    }

    #[test]
    fn workspace_symbol_keeps_container_and_destination() {
        let path = std::env::temp_dir().join("my widgets.dart");
        let mut symbol: SymbolInformation = serde_json::from_value(serde_json::json!({
            "name":"build()", "kind":6, "containerName":"Profile",
            "location":{"uri":url::Url::from_file_path(&path).unwrap(),
                "range":{"start":{"line":8,"character":4},"end":{"line":10,"character":1}}}
        })).unwrap();
        let item = workspace_symbol_item(symbol.clone()).unwrap();
        let mut second = symbol.clone();
        second.name = "build".into();
        let ranked = PaletteData::filter_items(
            Arc::new(AtomicU64::new(1)),
            1,
            "build",
            im::vector![item.clone(), workspace_symbol_item(second).unwrap()],
            &mut nucleo::Matcher::default(),
        )
        .unwrap();
        assert_eq!(ranked[0].filter_text, "build()");
        assert_eq!(ranked[1].filter_text, "build");
        let PaletteItemContent::WorkspaceSymbol {
            location,
            container_name,
            ..
        } = item.content
        else {
            panic!("expected workspace symbol");
        };
        assert_eq!(container_name.as_deref(), Some("Profile"));
        assert_eq!(location.path, path);
        assert_eq!(
            location.position,
            Some(EditorPosition::Position(lsp_types::Position::new(8, 4)))
        );
        symbol.location.uri = "dart:core".parse().unwrap();
        assert!(workspace_symbol_item(symbol).is_none());
    }
}
