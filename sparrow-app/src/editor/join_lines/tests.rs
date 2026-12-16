use super::*;
use sparrow_core::{
    buffer::Buffer, editor::EditType, language::SparrowLanguage,
    selection::SelRegion, syntax::Syntax,
};

fn joined(
    source: &str,
    mode: CursorMode,
    classify: impl Fn(usize) -> JoinBoundary,
) -> String {
    let mut buffer = Buffer::new(source);
    let edits = join_edits(buffer.text(), &mode, classify);
    if edits.is_empty() {
        return source.to_owned();
    }
    let (_, delta, _) = buffer.edit(&edits, EditType::Other);
    let result = buffer.text().to_string();
    for (a, b) in cursor::after(&mode, &delta).regions_iter() {
        assert!(result.is_char_boundary(a) && result.is_char_boundary(b));
    }
    buffer.do_undo().unwrap();
    assert_eq!(buffer.text().to_string(), source);
    result
}

fn all(source: &str) -> CursorMode {
    CursorMode::Insert(Selection::region(0, source.len()))
}

#[test]
fn joins_widget_calls_and_chains_with_one_undo() {
    let source = "  return Center(  \r\n    child: Text(\r\n      name\r\n        ?.trim()\r\n        .toUpperCase()\r\n    ),\r\n  );\r\n";
    assert_eq!(
        joined(source, all(source), |_| JoinBoundary::Code),
        "  return Center(child: Text(name?.trim().toUpperCase()),);\r\n"
    );
}

#[test]
fn joins_only_selected_boundaries_and_keeps_utf8_offsets() {
    let source = "final café =\n  a +\n    b;\nnext()\n  ..run();";
    let mut selection = Selection::caret(source.find("next").unwrap());
    selection.add_region(SelRegion::caret(1));
    selection.add_region(SelRegion::caret(3));
    assert_eq!(
        joined(source, CursorMode::Insert(selection), |_| {
            JoinBoundary::Code
        }),
        "final café = a +\n    b;\nnext()..run();"
    );
}

#[test]
fn blank_lines_do_not_overlap_or_duplicate_spaces() {
    for (source, expected) in [
        ("  \n  int a =\n \n    \n  2;", "  int a = 2;"),
        (
            "final xs = [\n  a,\n  ...more,\n];",
            "final xs = [a, ...more,];",
        ),
        ("first();\nsecond();", "first(); second();"),
    ] {
        assert_eq!(
            joined(source, all(source), |_| JoinBoundary::Code),
            expected
        );
    }
}

#[test]
#[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
fn joins_matching_comments_without_swallowing_code_or_directives() {
    for (source, expected) in [
        (
            "/// café\r\n  /// next\r\nvoid f() {}",
            "/// café next\r\nvoid f() {}",
        ),
        ("// first\n// next\n/// docs", "// first next\n/// docs"),
        ("foo(); // note\n\nbar();", "foo(); // note\n\nbar();"),
        (
            "// note\n// ignore: foo\nbar();",
            "// note\n// ignore: foo\nbar();",
        ),
        ("// first\n//  \n// last", "// first\n//  \n// last"),
        (
            "final url = 'https://a'\n  .trim();",
            "final url = 'https://a'.trim();",
        ),
        (
            "final x = '''hello\n  world''';",
            "final x = '''hello\n  world''';",
        ),
        ("/* a\n  b */", "/* a\n  b */"),
    ] {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        assert_eq!(
            joined(source, all(source), |lf| syntax.dart_join_boundary(lf)),
            expected
        );
    }
}
