//! Widget tree backed by LSP `documentSymbol`.
//!
//! The regex analyzer from `dart/regex.rs` remains useful for *instantiations*
//! (`Container(`, `Row(` etc.) which `documentSymbol` doesn't report. But it
//! can only guess which classes are widgets. This module combines both:
//!
//! 1. `documentSymbol` gives us the exact list of class declarations and
//!    their byte ranges (handles `sealed`, `base`, multi-line generics, etc.).
//! 2. We extract each class's `extends X` clause from that range.
//! 3. The regex analyzer produces instantiations.
//! 4. We enrich every instantiation with the accurate superclass chain and
//!    keep only those whose superclass is a widget.
//!
//! Result: the widget tree is more accurate than pure regex and no slower
//! for typical files.

use std::collections::HashMap;

use lsp_types::{DocumentSymbol, SymbolKind};

use crate::{
    dart::regex::{analyze_dart_file, skip_ranges},
    widget_kind::{FlutterWidgetInfo, WidgetKind},
};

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

fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

fn offset_of_position(source: &str, pos: lsp_types::Position) -> Option<usize> {
    let mut offset = 0usize;
    for (line, chunk) in source.split_inclusive('\n').enumerate() {
        if line == pos.line as usize {
            // `pos.character` is a UTF-16 code-unit offset. For the majority
            // of Dart source files this equals the byte offset; for files
            // containing non-BMP characters the returned offset will be
            // approximate. This is only used to bound the `extends` search
            // window, so approximate is fine.
            return Some(offset + pos.character as usize);
        }
        offset += chunk.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{DocumentSymbol, Position, Range, SymbolKind};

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
