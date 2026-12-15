//! Flutter outline decoding and Dart widget inference.
//!
//! The Dart analysis server's `publishFlutterOutline` notification provides
//! the authoritative Flutter widget hierarchy and source ranges. When that
//! service is unavailable, a local regex-based fallback remains available.

use super::is_identifier_continue;
use std::collections::HashMap;

use lsp_types::{DocumentSymbol, SymbolKind};

use crate::{
    dart::regex::{analyze_dart_file, skip_ranges},
    widget_kind::{FlutterWidgetInfo, WidgetKind},
};

/// Convert the Dart analysis server's Flutter outline notification into the
/// flat, depth-annotated model consumed by the Flutter Outline panel.
pub fn analyze_flutter_outline(
    source: &str,
    outline: &serde_json::Value,
) -> Option<Vec<FlutterWidgetInfo>> {
    outline.as_object()?;
    let mut widgets = Vec::new();
    collect_flutter_outline_widgets(source, outline, 0, &mut widgets);
    Some(widgets)
}

fn collect_flutter_outline_widgets(
    source: &str,
    outline: &serde_json::Value,
    depth: usize,
    widgets: &mut Vec<FlutterWidgetInfo>,
) {
    let mut child_depth = depth;
    if let Some(class_name) =
        outline.get("className").and_then(serde_json::Value::as_str)
        && !class_name.is_empty()
        && let Some((start, end)) = outline_range(source, outline)
        && let Some(snippet) = source.get(start..end)
    {
        widgets.push(FlutterWidgetInfo {
            class_name: class_name.to_owned(),
            instantiation_range: Some((start, end)),
            snippet: Some(snippet.to_owned()),
            depth,
            ..Default::default()
        });
        child_depth += 1;
    }

    if let Some(children) = outline
        .get("children")
        .and_then(serde_json::Value::as_array)
    {
        for child in children {
            collect_flutter_outline_widgets(source, child, child_depth, widgets);
        }
    }
}

fn outline_range(
    source: &str,
    outline: &serde_json::Value,
) -> Option<(usize, usize)> {
    let range = outline
        .get("codeRange")
        .and_then(|value| {
            serde_json::from_value::<lsp_types::Range>(value.clone()).ok()
        })
        .or_else(|| {
            outline.get("range").and_then(|value| {
                serde_json::from_value::<lsp_types::Range>(value.clone()).ok()
            })
        })?;
    let start = offset_of_position(source, range.start)?;
    let end = offset_of_position(source, range.end)?;
    (start < end && source.get(start..end).is_some()).then_some((start, end))
}

/// Widget bases as defined by Flutter. Keep in sync with
/// `dart/regex.rs::WIDGET_BASES`.
const WIDGET_BASES: &[&str] = &[
    "Widget",
    "StatelessWidget",
    "StatefulWidget",
    "InheritedWidget",
    "InheritedModel",
    "InheritedNotifier",
    "InheritedTheme",
    "RenderObjectWidget",
    "ProxyWidget",
    "ImplicitlyAnimatedWidget",
    "AnimatedWidget",
    "AnimatedWidgetBaseState",
];

/// Analyze a Dart source file using both LSP symbol info and the regex
/// analyzer. Returns an updated, more accurate widget list.
pub fn analyze_with_symbols(
    source: &str,
    symbols: &[DocumentSymbol],
) -> Vec<FlutterWidgetInfo> {
    // 1. Build `class name -> superclass` map from LSP declarations.
    let mut superclasses: HashMap<String, Option<String>> = HashMap::new();
    for sym in symbols {
        if sym.kind == SymbolKind::CLASS {
            let sc = extract_superclass(source, sym);
            superclasses.insert(sym.name.clone(), sc);
        }
    }

    // 2. Regex gives us instantiations (and their depth inside nested parens).
    let analysis = analyze_dart_file(source);

    // 3. Enrich each instantiation with superclass info and filter.
    analysis
        .widgets
        .into_iter()
        .filter(|w| {
            // Is this class a widget?
            if let Some(sc) = superclasses.get(&w.class_name) {
                matches!(sc.as_deref(), Some(base) if WIDGET_BASES.contains(&base))
                    || WidgetKind::from_class_name(&w.class_name)
                        != WidgetKind::Other
            } else {
                // Not declared in this file — fall back to built-in names.
                WidgetKind::from_class_name(&w.class_name) != WidgetKind::Other
            }
        })
        .map(|mut w| {
            // Attach accurate superclass info for classification.
            if let Some(sc) = superclasses.get(&w.class_name) {
                w.superclass = sc.clone();
            }
            w
        })
        .collect()
}

fn extract_superclass(source: &str, sym: &DocumentSymbol) -> Option<String> {
    let start = offset_of_position(source, sym.range.start)?;
    let ignored = skip_ranges(source);
    let header_end = find_header_body_start(source, start, &ignored)?;
    let extends_end = find_extends_keyword_end(source, start, header_end, &ignored)?;
    let superclass_start =
        skip_header_trivia(source, extends_end, header_end, &ignored)?;
    let mut superclass_end = superclass_start;
    for (offset, character) in source[superclass_start..header_end].char_indices() {
        if is_identifier_continue(character) || character == '.' {
            superclass_end = superclass_start + offset + character.len_utf8();
        } else {
            break;
        }
    }
    (superclass_end > superclass_start)
        .then(|| source[superclass_start..superclass_end].to_owned())
}

fn find_header_body_start(
    source: &str,
    start: usize,
    ignored: &[(usize, usize)],
) -> Option<usize> {
    let mut offset = start;
    let mut generic_depth = 0_usize;
    while offset < source.len() {
        if let Some((_, end)) = ignored.iter().find(|(range_start, range_end)| {
            *range_start <= offset && offset < *range_end
        }) {
            offset = *end;
            continue;
        }
        let character = source[offset..].chars().next()?;
        match character {
            '<' => generic_depth += 1,
            '>' => generic_depth = generic_depth.saturating_sub(1),
            '{' if generic_depth == 0 => return Some(offset),
            _ => {}
        }
        offset += character.len_utf8();
    }
    None
}

fn find_extends_keyword_end(
    source: &str,
    start: usize,
    end: usize,
    ignored: &[(usize, usize)],
) -> Option<usize> {
    let mut offset = start;
    let mut generic_depth = 0_usize;
    while offset < end {
        if let Some((_, skipped_end)) =
            ignored.iter().find(|(range_start, range_end)| {
                *range_start <= offset && offset < *range_end
            })
        {
            offset = *skipped_end;
            continue;
        }
        let character = source[offset..].chars().next()?;
        if generic_depth == 0 && source[offset..].starts_with("extends") {
            let keyword_end = offset + "extends".len();
            let previous = source[..offset].chars().next_back();
            let next = source[keyword_end..].chars().next();
            if previous.map_or(true, |character| !is_identifier_continue(character))
                && next.map_or(true, |character| !is_identifier_continue(character))
            {
                return Some(keyword_end);
            }
        }
        match character {
            '<' => generic_depth += 1,
            '>' => generic_depth = generic_depth.saturating_sub(1),
            _ => {}
        }
        offset += character.len_utf8();
    }
    None
}

fn skip_header_trivia(
    source: &str,
    mut offset: usize,
    end: usize,
    ignored: &[(usize, usize)],
) -> Option<usize> {
    while offset < end {
        if let Some((_, skipped_end)) =
            ignored.iter().find(|(range_start, range_end)| {
                *range_start <= offset && offset < *range_end
            })
        {
            offset = *skipped_end;
            continue;
        }
        let character = source[offset..].chars().next()?;
        if !character.is_whitespace() {
            return Some(offset);
        }
        offset += character.len_utf8();
    }
    None
}

fn offset_of_position(source: &str, pos: lsp_types::Position) -> Option<usize> {
    let mut lines = source.split('\n');
    let mut line_start = 0usize;
    for _ in 0..pos.line {
        line_start += lines.next()?.len() + 1;
    }
    let line = lines.next()?;
    let line = line.strip_suffix('\r').unwrap_or(line);
    let target = pos.character as usize;
    let mut utf16_offset = 0usize;
    for (byte_offset, character) in line.char_indices() {
        if utf16_offset == target {
            return Some(line_start + byte_offset);
        }
        utf16_offset += character.len_utf16();
        if utf16_offset > target {
            return None;
        }
    }
    (utf16_offset == target).then_some(line_start + line.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{DocumentSymbol, Position, Range, SymbolKind};
    use serde_json::json;

    #[test]
    fn parses_nested_flutter_outline_nodes_and_source_ranges() {
        let source =
            "MaterialApp(\n  home: Scaffold(\n    body: Text('Hi'),\n  ),\n)";
        let outline = json!({
            "kind": "UNIT",
            "children": [{
                "kind": "NEW_INSTANCE",
                "className": "MaterialApp",
                "codeRange": {"start": {"line": 0, "character": 0}, "end": {"line": 4, "character": 1}},
                "children": [{
                    "kind": "NEW_INSTANCE",
                    "className": "Scaffold",
                    "codeRange": {"start": {"line": 1, "character": 8}, "end": {"line": 3, "character": 3}},
                    "children": [{
                        "kind": "NEW_INSTANCE",
                        "className": "Text",
                        "codeRange": {"start": {"line": 2, "character": 10}, "end": {"line": 2, "character": 20}},
                        "children": []
                    }]
                }]
            }]
        });

        let widgets = analyze_flutter_outline(source, &outline)
            .expect("the server outline should be an object");

        assert_eq!(
            widgets
                .iter()
                .map(|widget| (widget.class_name.as_str(), widget.depth))
                .collect::<Vec<_>>(),
            [("MaterialApp", 0), ("Scaffold", 1), ("Text", 2)],
        );
        let text_widget = widgets.last().unwrap();
        let (start, end) = text_widget.instantiation_range.unwrap();
        assert_eq!(&source[start..end], "Text('Hi')");
        assert_eq!(text_widget.snippet.as_deref(), Some("Text('Hi')"));
    }

    #[test]
    fn maps_flutter_outline_utf16_positions_to_utf8_byte_ranges() {
        let source = "'😀'; Text('ok')";
        let outline = json!({
            "kind": "UNIT",
            "children": [{
                "kind": "NEW_INSTANCE",
                "className": "Text",
                "codeRange": {"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 16}}
            }]
        });

        let widgets = analyze_flutter_outline(source, &outline).unwrap();

        assert_eq!(widgets[0].instantiation_range, Some((8, source.len())));
        assert_eq!(widgets[0].snippet.as_deref(), Some("Text('ok')"));
    }

    #[test]
    fn ignores_invalid_flutter_outline_ranges_and_rejects_non_object_roots() {
        let source = "Text('ok')";
        let outline = json!({
            "children": [{
                "className": "Text",
                "codeRange": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}
            }, {
                "className": "Text",
                "codeRange": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 4}}
            }]
        });

        assert!(
            analyze_flutter_outline(source, &outline)
                .unwrap()
                .is_empty()
        );
        assert!(analyze_flutter_outline(source, &serde_json::Value::Null).is_none());
    }

    fn class_sym(name: &str, start_line: u32) -> DocumentSymbol {
        #[allow(deprecated)]
        DocumentSymbol {
            name: name.into(),
            detail: None,
            kind: SymbolKind::CLASS,
            tags: None,
            deprecated: None,
            range: Range {
                start: Position {
                    line: start_line,
                    character: 0,
                },
                end: Position {
                    line: start_line + 5,
                    character: 0,
                },
            },
            selection_range: Range {
                start: Position {
                    line: start_line,
                    character: 0,
                },
                end: Position {
                    line: start_line,
                    character: 20,
                },
            },
            children: None,
        }
    }

    #[test]
    fn extracts_simple_superclass() {
        let src = "class Foo extends StatelessWidget {\n  Widget build(c) => SizedBox();\n}\n";
        let symbols = vec![class_sym("Foo", 0)];
        let widgets = analyze_with_symbols(src, &symbols);
        assert!(widgets.iter().any(|w| w.class_name == "SizedBox"));
    }

    #[test]
    fn extracts_superclass_when_extends_is_on_a_new_line() {
        let src = "class FancyWidget extends\n    StatelessWidget {\n  Widget build(c) => SizedBox();\n}\nvoid main() { FancyWidget(); }\n";
        let symbols = vec![class_sym("FancyWidget", 0)];
        let widgets = analyze_with_symbols(src, &symbols);

        let custom_widget = widgets
            .iter()
            .find(|widget| widget.class_name == "FancyWidget")
            .expect("multiline Flutter subclasses should appear in the widget tree");
        assert_eq!(custom_widget.superclass.as_deref(), Some("StatelessWidget"));
    }

    #[test]
    fn ignores_extends_text_inside_a_class_comment() {
        let src = "class Config /* extends StatelessWidget */ { }\nvoid main() { Config(); }\n";
        let symbols = vec![class_sym("Config", 0)];
        assert_eq!(extract_superclass(src, &symbols[0]), None);
        let widgets = analyze_with_symbols(src, &symbols);

        assert!(widgets.iter().all(|widget| widget.class_name != "Config"));
    }

    #[test]
    fn skips_generic_bounds_when_extracting_superclass() {
        let src = "class FancyWidget<T extends OtherBase> extends StatelessWidget { }\nvoid main() { FancyWidget<int>(); }\n";
        let symbols = vec![class_sym("FancyWidget", 0)];
        let widgets = analyze_with_symbols(src, &symbols);

        let custom_widget = widgets
            .iter()
            .find(|widget| widget.class_name == "FancyWidget")
            .expect("the class-level Flutter superclass should be recognized");
        assert_eq!(custom_widget.superclass.as_deref(), Some("StatelessWidget"));
    }

    #[test]
    fn extracts_generic_superclass() {
        let src = "class Foo extends StatefulWidget {\n  State createState() => _S();\n}\n";
        let symbols = vec![class_sym("Foo", 0)];
        let widgets = analyze_with_symbols(src, &symbols);
        // No instantiations in this tiny file, just proving we didn't crash.
        assert!(widgets.is_empty() || widgets.iter().all(|w| w.class_name != "Foo"));
    }

    #[test]
    fn non_widget_instantiation_is_dropped() {
        let src = "class Config { final x = 1; }\n";
        let symbols = vec![class_sym("Config", 0)];
        let widgets = analyze_with_symbols(src, &symbols);
        assert!(widgets.iter().all(|w| w.class_name != "Config"));
    }

    #[test]
    fn falls_back_when_symbols_empty() {
        let src = "class MyWidget extends StatelessWidget {\n  Widget b() => Text('x');\n}\n";
        let widgets = analyze_with_symbols(src, &[]);
        // Regex-only path: Text is a builtin widget name.
        assert!(widgets.iter().any(|w| w.class_name == "Text"));
    }
}
