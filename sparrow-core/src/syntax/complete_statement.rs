use lapce_xi_rope::Rope;
use tree_sitter::{Node, Parser, Tree};

use super::Syntax;
use crate::{buffer::rope_text::RopeText, language::SparrowLanguage};

#[derive(Debug, PartialEq, Eq)]
pub struct StatementCompletion {
    pub semicolon: Option<usize>,
    pub newline: Option<usize>,
    pub indent_line: usize,
}

impl Syntax {
    pub fn complete_dart_statement(
        &self,
        caret: usize,
    ) -> Option<StatementCompletion> {
        if self.language != SparrowLanguage::Dart || caret > self.text.len() {
            return None;
        }
        let tree = self.layers.as_ref()?.try_tree()?;
        let root = tree.root_node();
        let caret_line = self.text.line_of_offset(caret);
        let code_end = line_code_end(root, &self.text, caret_line);
        let direct = statement_at(root, caret, caret).or_else(|| {
            let start = self.text.offset_of_line(caret_line);
            (start < code_end)
                .then(|| statement_at(root, code_end - 1, code_end))
                .flatten()
        });

        let (start, end, missing) = if let Some((statement, terminator)) = direct {
            if caret < statement.start_byte()
                && !self
                    .text
                    .slice_to_cow(caret..statement.start_byte())
                    .trim()
                    .is_empty()
            {
                return None;
            }
            (
                statement.start_byte(),
                terminator.end_byte(),
                terminator.is_missing(),
            )
        } else {
            // Recovery can put a valid expression in an ERROR node when a
            // comment or another statement follows it. Check the proposed edit.
            if code_end == self.text.offset_of_line(caret_line) {
                return None;
            }
            let (start, end) = recover_statement(tree, &self.text, caret, code_end)?;
            (start, end, true)
        };

        let end_line = self.text.line_of_offset(end);
        let newline = (line_code_end(root, &self.text, end_line) == end)
            .then(|| self.text.line_end_offset(end_line, true));
        if !missing && newline.is_none() {
            return None;
        }
        Some(StatementCompletion {
            semicolon: missing.then_some(end),
            newline,
            indent_line: self.text.line_of_offset(start),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete(source: &str, word: &str) -> Option<StatementCompletion> {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        syntax.complete_dart_statement(source.find(word).unwrap())
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn completes_multiline_statements_at_the_actual_terminator() {
        let source =
            "void f() {\r\n\tfinal item = Text(\r\n\t  'café',\r\n\t)\r\n}\r\n";
        let end = source.find(")\r\n}").unwrap() + 1;
        assert_eq!(
            complete(source, "café"),
            Some(StatementCompletion {
                semicolon: Some(end),
                newline: Some(end),
                indent_line: 1
            })
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn recovers_a_missing_semicolon_before_a_line_comment() {
        let source = "void f() {\n  show() // note\n  finish();\n}\n";
        let semicolon = source.find(" // note").unwrap();
        let newline = source.find("\n  finish()").unwrap();
        assert_eq!(
            complete(source, "show"),
            Some(StatementCompletion {
                semicolon: Some(semicolon),
                newline: Some(newline),
                indent_line: 1
            })
        );
        let complete_source = "void f() {\n  show(); // note\n}\n";
        let end = complete_source.find("\n}").unwrap();
        assert_eq!(
            complete(complete_source, "show"),
            Some(StatementCompletion {
                semicolon: None,
                newline: Some(end),
                indent_line: 1
            })
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn leaves_unfinished_expressions_and_empty_lines_alone() {
        assert_eq!(complete("void f() {\n  show(42\n}\n", "show"), None);
        assert_eq!(complete("void f() {\n  if (enabled)\n}\n", "enabled"), None);
        assert_eq!(complete("void f() {\n  // Nothing\n}\n", "Nothing"), None);
        let inline = "void f() { show() }";
        let end = inline.find(" }").unwrap();
        assert_eq!(
            complete(inline, "show"),
            Some(StatementCompletion {
                semicolon: Some(end),
                newline: None,
                indent_line: 0
            })
        );
    }
}

fn statement_at(
    root: Node<'_>,
    start: usize,
    end: usize,
) -> Option<(Node<'_>, Node<'_>)> {
    let mut node = root.descendant_for_byte_range(start, end)?;
    loop {
        if matches!(
            node.kind(),
            "expression_statement"
                | "local_variable_declaration"
                | "return_statement"
                | "yield_statement"
                | "break_statement"
                | "continue_statement"
                | "assert_statement"
        ) {
            let mut cursor = node.walk();
            let terminator = node
                .children(&mut cursor)
                .filter(|child| !child.is_extra())
                .last()?;
            return (terminator.kind() == ";"
                && node.children(&mut cursor).all(|child| {
                    child == terminator
                        || (!child.has_error() && !child.is_missing())
                }))
            .then_some((node, terminator));
        }
        if matches!(
            node.kind(),
            "function_body" | "function_expression_body" | "lambda_expression"
        ) {
            return None;
        }
        node = node.parent()?;
    }
}

fn line_code_end(root: Node<'_>, text: &Rope, line: usize) -> usize {
    let start = text.offset_of_line(line);
    let end = text.line_end_offset(line, true);
    if start == end {
        return start;
    }
    let line_text = text.slice_to_cow(start..end);
    let trimmed_end = start + line_text.trim_end().len();
    if trimmed_end == start {
        return start;
    }
    let mut node = root.descendant_for_byte_range(trimmed_end - 1, trimmed_end);
    while let Some(token) = node {
        if matches!(token.kind(), "comment" | "documentation_comment")
            && token.start_byte() >= start
            && text.slice_to_cow(token.byte_range()).starts_with("//")
        {
            let before = text.slice_to_cow(start..token.start_byte());
            return start + before.trim_end().len();
        }
        node = token.parent();
    }
    trimmed_end
}

fn check_inserted_semicolon(
    tree: &Tree,
    source: &Rope,
    offset: usize,
) -> Option<usize> {
    let mut edited = source.clone();
    edited.edit(offset..offset, ";");
    let mut parser = Parser::new();
    parser.set_language(&tree.language()).ok()?;
    parser.set_timeout_micros(25_000);
    let checked = parser.parse_with(
        &mut |byte, _| {
            edited
                .iter_chunks(byte.min(edited.len())..)
                .next()
                .unwrap_or("")
                .as_bytes()
        },
        None,
    )?;
    let (statement, terminator) =
        statement_at(checked.root_node(), offset, offset + 1)?;
    (!terminator.is_missing() && terminator.start_byte() == offset)
        .then_some(statement.start_byte())
}

fn recover_statement(
    tree: &Tree,
    text: &Rope,
    caret: usize,
    code_end: usize,
) -> Option<(usize, usize)> {
    let mut candidates = vec![code_end];
    let mut node = tree.root_node().descendant_for_byte_range(caret, caret);
    // Without the semicolon a call can parse as a signature or a whole
    // multiline declaration can be recovered as one error.
    while let Some(current) = node {
        let end = current.end_byte();
        if matches!(current.kind(), "ERROR" | "function_signature")
            && caret < end
            && !candidates.contains(&end)
        {
            candidates.push(end);
        }
        if candidates.len() == 3 || current.kind() == "block" {
            break;
        }
        node = current.parent();
    }
    candidates.into_iter().find_map(|end| {
        let start = check_inserted_semicolon(tree, text, end)?;
        (start <= caret || text.slice_to_cow(caret..start).trim().is_empty())
            .then_some((start, end))
    })
}
