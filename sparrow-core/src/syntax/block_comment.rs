use std::ops::Range;

use tree_sitter::Node;

use super::Syntax;
use crate::buffer::rope_text::RopeText;

#[derive(Debug, PartialEq, Eq)]
pub enum BlockComment {
    Wrap(Range<usize>),
    Unwrap(Range<usize>),
}

impl Syntax {
    pub fn dart_block_comment(
        &self,
        selection: Range<usize>,
    ) -> Option<BlockComment> {
        let mut node = self.dart_syntax_node(&selection)?;
        loop {
            if is_comment(node) {
                let span = node.byte_range();
                let comment = self.text.slice_to_cow(span.clone());
                if let Some(body) = comment
                    .strip_prefix("/*")
                    .and_then(|s| s.strip_suffix("*/"))
                    && balanced_delimiters(body.as_bytes())
                {
                    return Some(BlockComment::Unwrap(span));
                }
                return None;
            }
            let Some(parent) = node.parent() else { break };
            node = parent;
        }

        let span = if selection.is_empty() {
            let line = self.text.line_of_offset(selection.start);
            self.text.first_non_blank_character_on_line(line)
                ..self.text.line_end_offset(line, true)
        } else {
            selection
        };
        if span.start > span.end
            || (span.start > 0 && self.text.byte_at(span.start - 1) == b'/')
            || endpoint_is_protected(node, span.start, true, &self.text)
            || endpoint_is_protected(node, span.end, false, &self.text)
            || !balanced_delimiters(self.text.slice_to_cow(span.clone()).as_bytes())
        {
            return None;
        }
        Some(BlockComment::Wrap(span))
    }
}

fn is_comment(node: Node<'_>) -> bool {
    matches!(node.kind(), "comment" | "documentation_comment")
}

fn endpoint_is_protected(
    root: Node<'_>,
    offset: usize,
    opening: bool,
    text: &lapce_xi_rope::Rope,
) -> bool {
    // Check both adjacent tokens so an insertion at the end of a line comment
    // cannot be swallowed by that comment.
    [
        offset.saturating_sub(1)..offset,
        offset..offset.saturating_add(1),
    ]
    .into_iter()
    .filter_map(|range| root.descendant_for_byte_range(range.start, range.end))
    .any(|mut node| {
        loop {
            let mut span = node.byte_range();
            let line_comment = is_comment(node)
                && text.slice_to_cow(span.clone()).starts_with("//");
            if line_comment
                && span.end < text.len()
                && text.byte_at(span.end - 1) == b'\r'
                && text.byte_at(span.end) == b'\n'
            {
                span.end -= 1;
            }
            if (is_comment(node) || node.kind() == "string_literal")
                && span.start < offset
                && offset < span.end
            {
                break true;
            }
            if opening && line_comment && span.end == offset {
                break true;
            }
            let Some(parent) = node.parent() else {
                break false;
            };
            node = parent;
        }
    })
}

fn balanced_delimiters(mut bytes: &[u8]) -> bool {
    let mut depth = 0usize;
    while bytes.len() >= 2 {
        match &bytes[..2] {
            b"/*" => {
                depth += 1;
                bytes = &bytes[2..];
            }
            b"*/" if depth == 0 => return false,
            b"*/" => {
                depth -= 1;
                bytes = &bytes[2..];
            }
            _ => bytes = &bytes[1..],
        }
    }
    // A remaining slash would consume the first byte of the closing delimiter.
    depth == 0 && bytes != b"/"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::SparrowLanguage;
    use lapce_xi_rope::Rope;

    fn plan(source: &str, selection: Range<usize>) -> Option<BlockComment> {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        syntax.dart_block_comment(selection)
    }

    #[test]
    fn checks_dart_nested_comment_delimiters() {
        assert!(balanced_delimiters(b"x /* outer /* inner */ */"));
        assert!(!balanced_delimiters(b"/* unfinished"));
        assert!(!balanced_delimiters(b"*/ then /*"));
        assert!(!balanced_delimiters(b"x /"));
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn toggles_inline_and_nested_comments() {
        let source = "void f() { print(1 + 2); }";
        let start = source.find("1 + 2").unwrap();
        assert_eq!(
            plan(source, start..start + 5),
            Some(BlockComment::Wrap(start..start + 5))
        );
        let source = "void f() { /* first(); /* inner */ second(); */ }";
        let start = source.find("/*").unwrap();
        let end = source.rfind("*/").unwrap() + 2;
        let cursor = source.find("second").unwrap();
        assert_eq!(
            plan(source, cursor..cursor),
            Some(BlockComment::Unwrap(start..end))
        );
        let source = "void f() { /**/ }";
        let start = source.find("/**/").unwrap();
        assert_eq!(
            plan(source, start + 2..start + 2),
            Some(BlockComment::Unwrap(start..start + 4))
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn checks_strings_and_line_comment_boundaries() {
        let source = "void f() { print('text'); }";
        let start = source.find("text").unwrap();
        assert_eq!(plan(source, start..start + 4), None);
        let source = "void f() { print('*/'); }";
        let start = source.find("print").unwrap();
        assert_eq!(plan(source, start..source.find(';').unwrap() + 1), None);
        let source = "void f() {\r\n  print(1); // note\r\n}\r\n";
        let start = source.find("print").unwrap();
        let end = source.find("note").unwrap() + 4;
        assert_eq!(
            plan(source, start..start),
            Some(BlockComment::Wrap(start..end))
        );
        let start = source.find("note").unwrap();
        assert_eq!(plan(source, start..end), None);
    }
}
