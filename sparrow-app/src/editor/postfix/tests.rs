use sparrow_core::{
    buffer::{Buffer, rope_text::RopeText},
    editor::EditType,
    indent::IndentStyle,
    selection::Selection,
    syntax::{PostfixKind, PostfixTemplate},
};

use super::postfix_expansion;

#[test]
fn expands_each_template_and_places_the_caret_inside_the_block() {
    for (kind, receiver, suffix, header) in [
        (PostfixKind::If, "ready", "if", "if (ready)"),
        (
            PostfixKind::NotNull,
            "first ?? second",
            "notnull",
            "if ((first ?? second) != null)",
        ),
        (PostfixKind::Null, "value", "null", "if ((value) == null)"),
        (
            PostfixKind::For,
            "values",
            "for",
            "for (final item in values)",
        ),
    ] {
        let source = format!("void f() {{\n  {receiver}.{suffix}\n}}\n");
        let mut buffer = Buffer::new(source.as_str());
        buffer.detect_indent(|| IndentStyle::Spaces(2));
        let start = source.find(receiver).unwrap();
        let expression_end = start + receiver.len();
        let (replacement, destination) = postfix_expansion(
            &buffer,
            PostfixTemplate {
                kind,
                expression: start..expression_end,
                target: start..expression_end + suffix.len() + 1,
            },
        );

        let expected_body_start = format!("{header} {{\n    ");
        assert_eq!(replacement, format!("{expected_body_start}\n  }}"));
        assert_eq!(destination, start + expected_body_start.len());
    }
}

#[test]
fn preserves_multiline_receiver_bytes_and_undoes_the_crlf_edit() {
    let source = "void f() {\r\n\tcheck(\r\n\t\t'café',\r\n\t).if\r\n}\r\n";
    let mut buffer = Buffer::new(source);
    buffer.detect_indent(|| IndentStyle::Tabs);
    let start = source.find("check(").unwrap();
    let suffix = source.find(".if").unwrap();
    let end = suffix + ".if".len();
    let (replacement, destination) = postfix_expansion(
        &buffer,
        PostfixTemplate {
            kind: PostfixKind::If,
            expression: start..suffix,
            target: start..end,
        },
    );

    buffer.edit(
        [(Selection::region(start, end), replacement.as_str())],
        EditType::Other,
    );
    let changed = buffer.text().to_string();
    assert_eq!(
        changed,
        "void f() {\r\n\tif (check(\r\n\t\t'café',\r\n\t)) {\r\n\t\t\r\n\t}\r\n}\r\n",
    );
    assert_eq!(&changed[destination..], "\r\n\t}\r\n}\r\n");
    buffer.do_undo().unwrap();
    assert_eq!(buffer.text().to_string(), source);
}
