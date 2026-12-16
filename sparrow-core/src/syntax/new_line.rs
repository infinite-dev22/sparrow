use super::Syntax;
use crate::{buffer::rope_text::RopeText, language::SparrowLanguage};

impl Syntax {
    /// Whether the next line should gain an indentation level. Inspect the
    /// last code token even when the enclosing call or block is incomplete.
    pub fn dart_line_opens_block(&self, line: usize) -> bool {
        if self.language != SparrowLanguage::Dart || line > self.text.last_line() {
            return false;
        }
        let start = self.text.offset_of_line(line);
        let content = self.text.line_content(line);
        let mut code = content.trim_end();
        while !code.is_empty() {
            let end = start + code.len();
            let comment = if self.layers.is_some() {
                let Some(node) = self.dart_syntax_node(&(end - 1..end)) else {
                    return false;
                };
                let mut comment = None;
                for token in std::iter::successors(Some(node), |n| n.parent()) {
                    match token.kind() {
                        "string_literal" => return false,
                        "comment" | "documentation_comment" => {
                            comment = Some(token.byte_range());
                        }
                        _ => {}
                    }
                }
                comment
            } else if let Some(styles) = &self.styles {
                // Without a grammar, parse() already built lexical spans.
                let token = styles
                    .iter_chunks(end - 1..end)
                    .find(|(span, _)| span.start() < end && span.end() >= end);
                match token.map(|(span, style)| (span, style.fg_color.as_deref())) {
                    Some((_, Some("string"))) => return false,
                    Some((span, Some("comment"))) => Some(span.start()..span.end()),
                    _ => None,
                }
            } else {
                return false;
            };
            let Some(comment) = comment else {
                return code.ends_with(['(', '[', '{']) || code.ends_with("=>");
            };
            if comment.start <= start || comment.end > start + content.len() {
                return false;
            }
            code = code[..comment.start - start].trim_end();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lapce_xi_rope::Rope;

    fn check(mut syntax: Syntax) {
        let cases = [
            ("void f() { // café\r", true),
            ("  print( /* a */ // b", true),
            ("    '🌟');", false),
            ("  final list = [  ", true),
            ("  ];", false),
            ("  // (", false),
            ("  /// =>", false),
            ("  /* [", false),
            ("    {", false),
            ("  */", false),
            ("  final s = '''", false),
            ("    (", false),
            ("  ''';", false),
            ("}", false),
            ("int f2() =>", true),
        ];
        let source = cases.map(|(text, _)| text).join("\n");
        syntax.parse(1, Rope::from(source), None);
        for (line, (text, expected)) in cases.into_iter().enumerate() {
            assert_eq!(syntax.dart_line_opens_block(line), expected, "{text}");
        }
        assert!(!syntax.dart_line_opens_block(usize::MAX));
        syntax.parse(2, Rope::from("Widget build() => Column("), None);
        assert!(syntax.dart_line_opens_block(0));
    }

    #[test]
    fn dart_line_uses_lexical_spans_without_a_grammar() {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.layers = None;
        check(syntax);
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn dart_line_checks_trailing_comments_literals_and_incomplete_code() {
        let syntax = Syntax::from_language(SparrowLanguage::Dart);
        assert!(syntax.layers.is_some());
        check(syntax);
    }
}
