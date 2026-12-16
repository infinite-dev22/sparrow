use std::ops::Range;

use lapce_xi_rope::Rope;

use super::{Syntax, util::parse_trial};
use crate::{buffer::rope_text::RopeText, language::SparrowLanguage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostfixKind {
    If,
    NotNull,
    Null,
    For,
}

const SUFFIXES: &[(&str, PostfixKind)] = &[
    (".if", PostfixKind::If),
    (".notnull", PostfixKind::NotNull),
    (".nn", PostfixKind::NotNull),
    (".null", PostfixKind::Null),
    (".for", PostfixKind::For),
];

#[derive(Debug, PartialEq, Eq)]
pub struct PostfixTemplate {
    pub kind: PostfixKind,
    pub expression: Range<usize>,
    pub target: Range<usize>,
}

impl Syntax {
    pub fn dart_postfix_template(
        &self,
        text: &Rope,
        caret: usize,
    ) -> Option<PostfixTemplate> {
        if self.language != SparrowLanguage::Dart
            || caret > text.len()
            || !text.is_codepoint_boundary(caret)
        {
            return None;
        }
        let line = text.line_of_offset(caret);
        let line_end = text.line_end_offset(line, true);
        if caret > line_end {
            return None;
        }
        let before = text.slice_to_cow(text.offset_of_line(line)..caret);
        let &(suffix, kind) = SUFFIXES
            .iter()
            .find(|&&(suffix, _)| before.ends_with(suffix))?;
        let suffix_start = caret - suffix.len();

        let after = text.slice_to_cow(caret..line_end);
        let after_whitespace = after.trim_start_matches([' ', '\t']);
        let target_end = if after_whitespace.starts_with(';') {
            caret + after.len() - after_whitespace.len() + 1
        } else {
            caret
        };
        let tail = after[target_end - caret..].trim_start_matches([' ', '\t']);
        if !tail.is_empty() && !tail.starts_with("//") {
            return None;
        }

        // Use the live text because background syntax can lag behind typing.
        // Substituting a semicolon lets Dart's grammar validate the receiver.
        let mut edited = text.clone();
        edited.edit(suffix_start..target_end, ";");
        let layers = self.layers.as_ref()?;
        let tree =
            parse_trial(&layers.layers[layers.root].config.language, &edited)?;
        let terminator = tree
            .root_node()
            .descendant_for_byte_range(suffix_start, suffix_start + 1)?;
        if terminator.kind() != ";" || terminator.start_byte() != suffix_start {
            return None;
        }
        let statement = terminator.parent()?;
        if statement.kind() != "expression_statement"
            || statement.has_error()
            || !matches!(
                statement.parent()?.kind(),
                "block" | "switch_statement_case" | "switch_statement_default"
            )
        {
            return None;
        }
        let start = statement.start_byte();
        let indent_start = text.offset_of_line(text.line_of_offset(start));
        if !horizontal_whitespace(text, indent_start..start) {
            return None;
        }
        let mut expression = terminator.prev_named_sibling()?;
        while expression.is_extra() {
            expression = expression.prev_named_sibling()?;
        }
        let expression_end = expression.end_byte();
        if !horizontal_whitespace(text, expression_end..suffix_start) {
            return None;
        }
        Some(PostfixTemplate {
            kind,
            expression: start..expression_end,
            target: start..target_end,
        })
    }
}

fn horizontal_whitespace(text: &Rope, range: Range<usize>) -> bool {
    text.iter_chunks(range)
        .all(|chunk| chunk.bytes().all(|byte| matches!(byte, b' ' | b'\t')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(source: &str) -> Option<(PostfixKind, String, String)> {
        let caret = source.find('|').unwrap();
        let source = Rope::from(source.replacen('|', "", 1));
        let syntax = Syntax::from_language(SparrowLanguage::Dart);
        let template = syntax.dart_postfix_template(&source, caret)?;
        Some((
            template.kind,
            source.slice_to_cow(template.expression).into_owned(),
            source.slice_to_cow(template.target).into_owned(),
        ))
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn recognizes_postfix_templates_in_live_text() {
        for (suffix, kind) in SUFFIXES {
            let source = format!("void f() {{\n  state.value{suffix}|\n}}");
            assert_eq!(
                template(&source),
                Some((*kind, "state.value".into(), format!("state.value{suffix}")))
            );
        }
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn keeps_the_full_expression_and_excludes_the_line_comment() {
        assert_eq!(
            template(
                "void f() {\r\n\tcheck('café') &&\r\n\t  access.ready.if|  ; // note\r\n}"
            ),
            Some((
                PostfixKind::If,
                "check('café') &&\r\n\t  access.ready".into(),
                "check('café') &&\r\n\t  access.ready.if  ;".into(),
            ))
        );
        assert_eq!(
            template(
                "void f() {\n  switch (state) {\n    case 1:\n      items.where(accept).for|\n  }\n}"
            ),
            Some((
                PostfixKind::For,
                "items.where(accept)".into(),
                "items.where(accept).for".into(),
            ))
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn leaves_nested_expressions_and_unrelated_code_alone() {
        for source in [
            "void f() {\n  print(value.if|);\n}",
            "void f() {\n  final x = value.if|;\n}",
            "void f() {\n  if (ready)\n    value.if|\n}",
            "void f() {\n  value.if|; other();\n}",
            "void f() { value.if|; }",
            "void f() {\n  // value.if|\n}",
            "void f() {\n  'value.if|';\n}",
            "void f() {\n  value?.if|\n}",
            "void f() {\n  value..notnull|\n}",
            "void f() {\n  value.nn|more;\n}",
        ] {
            assert_eq!(template(source), None, "{source}");
        }
    }
}
