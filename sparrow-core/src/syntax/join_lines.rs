use super::Syntax;
use crate::language::SparrowLanguage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinBoundary {
    Code,
    /// Byte offset of the first slash, including for trailing comments.
    LineComment(usize),
    Protected,
}

impl Syntax {
    /// Classify the LF byte of an LF or CRLF separator in a Dart document.
    pub fn dart_join_boundary(&self, newline: usize) -> JoinBoundary {
        use JoinBoundary::*;

        let text = &self.text;
        if self.language != SparrowLanguage::Dart
            || newline >= text.len()
            || text.byte_at(newline) != b'\n'
        {
            return Protected;
        }
        let Some(tree) = self.layers.as_ref().and_then(|layers| layers.try_tree())
        else {
            return Protected;
        };
        let root = tree.root_node();
        let start = text.offset_of_line(text.line_of_offset(newline));
        let line = text.slice_to_cow(start..newline);
        if start == 0 && line.trim_start_matches('\u{feff}').starts_with("#!") {
            return Protected;
        }

        // A newline can itself be part of a literal or comment, even when
        // the line is blank or ends in an interpolation.
        let mut node = root.descendant_for_byte_range(newline, newline + 1);
        while let Some(token) = node {
            if matches!(
                token.kind(),
                "string_literal" | "comment" | "documentation_comment"
            ) {
                return Protected;
            }
            node = token.parent();
        }

        // A line comment stops before the LF. Inspect its last nonblank
        // byte so the grammar's treatment of trailing CR and spaces is immaterial.
        let end = start + line.trim_end().len();
        if end > start {
            let mut node = root.descendant_for_byte_range(end - 1, end);
            while let Some(token) = node {
                if matches!(token.kind(), "comment" | "documentation_comment")
                    && token.start_byte() >= start
                    && text.slice_to_cow(token.byte_range()).starts_with("//")
                {
                    return LineComment(token.start_byte());
                }
                node = token.parent();
            }
        }
        Code
    }
}

#[cfg(test)]
mod tests {
    use super::{JoinBoundary::*, *};
    use lapce_xi_rope::Rope;

    fn boundaries(source: &str) -> Vec<JoinBoundary> {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        source
            .match_indices('\n')
            .map(|(i, _)| syntax.dart_join_boundary(i))
            .collect()
    }

    #[test]
    fn rejects_missing_grammar_and_invalid_separators() {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.text = Rope::from("x\n");
        syntax.layers = None;
        assert_eq!(syntax.dart_join_boundary(1), Protected);
        assert_eq!(syntax.dart_join_boundary(0), Protected);
        assert_eq!(syntax.dart_join_boundary(2), Protected);
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn distinguishes_comments_from_slashes_in_literals() {
        let source = "/// α  \r\n/// β\nvoid f() {\n  print('https://example'); // note \t\r\n  print('//');\n  //\n}\n";
        assert_eq!(
            boundaries(source),
            [
                LineComment(0),
                LineComment(source.find("/// β").unwrap()),
                Code,
                LineComment(source.find("// note").unwrap()),
                Code,
                LineComment(source.find("//\n").unwrap()),
                Code,
            ]
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn protects_shebangs_multiline_strings_and_nested_block_comments() {
        let source = "#!/usr/bin/env dart\nvoid f() {\n  print('''a\n\n// b\n''');\n  /* a\n  /* b */\n  c */\n}\n";
        assert_eq!(
            boundaries(source),
            [
                Protected, Code, Protected, Protected, Protected, Code, Protected,
                Protected, Code, Code,
            ]
        );
    }
}
