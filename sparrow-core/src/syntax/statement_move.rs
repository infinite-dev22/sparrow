//! Syntax ranges for moving complete statements within a Dart block.
use std::ops::Range;

use lapce_xi_rope::Rope;
use tree_sitter::Node;

use super::Syntax;
use crate::{buffer::rope_text::RopeText, language::SparrowLanguage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementDirection {
    Up,
    Down,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StatementMove {
    pub earlier: Range<usize>,
    pub later: Range<usize>,
}

impl Syntax {
    pub fn dart_statement_move(
        &self,
        selection: Range<usize>,
        direction: StatementDirection,
    ) -> Option<StatementMove> {
        if self.language != SparrowLanguage::Dart
            || selection.start > selection.end
            || selection.end > self.text.len()
        {
            return None;
        }
        let tree = self.layers.as_ref()?.try_tree()?;
        let node = tree
            .root_node()
            .descendant_for_byte_range(selection.start, selection.end)?;
        let (scope, start) = statement_scope(node)?;
        plan_move(
            &self.text,
            &statements(&self.text, scope, start),
            selection,
            direction,
        )
    }
}

fn statement_scope(mut node: Node<'_>) -> Option<(Node<'_>, usize)> {
    loop {
        match node.kind() {
            "block" => return Some((node, node.start_byte())),
            "switch_statement_case" | "switch_statement_default" => {
                let colon = node
                    .children(&mut node.walk())
                    .find(|child| child.kind() == ":")?;
                return Some((node, colon.end_byte()));
            }
            _ => node = node.parent()?,
        }
    }
}

struct Statement {
    raw: Range<usize>,
    lines: Option<Range<usize>>,
}

fn statements(text: &Rope, scope: Node<'_>, start: usize) -> Vec<Statement> {
    let mut parts: Vec<(Range<usize>, bool)> = Vec::new();
    let mut leading: Option<Range<usize>> = None;
    for child in scope.named_children(&mut scope.walk()) {
        let mut span = child.byte_range();
        if span.start < start {
            continue;
        }
        if matches!(child.kind(), "comment" | "documentation_comment") {
            // A line comment token can include the CR of a CRLF ending.
            if span.end > span.start
                && span.end < text.len()
                && text.byte_at(span.end - 1) == b'\r'
                && text.byte_at(span.end) == b'\n'
            {
                span.end -= 1;
            }
            if let Some((previous, _)) = parts.last_mut()
                && text.line_of_offset(previous.end) == child.start_position().row
            {
                previous.end = span.end;
                leading = None;
            } else {
                let start = leading
                    .take()
                    .filter(|comment| {
                        text.line_of_offset(comment.end) + 1
                            == child.start_position().row
                    })
                    .map_or(span.start, |comment| comment.start);
                leading = Some(start..span.end);
            }
        } else {
            let start = leading
                .take()
                .filter(|comment| {
                    text.line_of_offset(comment.end) + 1
                        == child.start_position().row
                })
                .map_or(span.start, |comment| comment.start);
            parts.push((start..span.end, !child.has_error() && !child.is_missing()));
        }
    }
    parts
        .into_iter()
        .map(|(raw, valid)| Statement {
            lines: valid.then(|| complete_lines(text, &raw)).flatten(),
            raw,
        })
        .collect()
}

fn complete_lines(text: &Rope, raw: &Range<usize>) -> Option<Range<usize>> {
    let start = text.offset_of_line(text.line_of_offset(raw.start));
    let end = text.line_end_offset(text.line_of_offset(raw.end), true);
    (raw.end <= end
        && whitespace(text, start..raw.start)
        && whitespace(text, raw.end..end))
    .then_some(start..end)
}

fn whitespace(text: &Rope, span: Range<usize>) -> bool {
    text.iter_chunks(span)
        .all(|chunk| chunk.bytes().all(|byte| byte.is_ascii_whitespace()))
}

fn plan_move(
    text: &Rope,
    statements: &[Statement],
    selection: Range<usize>,
    direction: StatementDirection,
) -> Option<StatementMove> {
    let selected = |statement: &Statement| {
        let span = statement.lines.as_ref().unwrap_or(&statement.raw);
        if selection.is_empty() {
            span.start <= selection.start && selection.start <= span.end
        } else {
            span.start < selection.end && selection.start < span.end
        }
    };
    let first = statements.iter().position(selected)?;
    let last = statements.iter().rposition(selected)?;
    let (first_with_peer, last_with_peer) = match direction {
        StatementDirection::Up => (first.checked_sub(1)?, last),
        StatementDirection::Down => (first, last + 1),
    };
    let spans = statements
        .get(first_with_peer..=last_with_peer)?
        .iter()
        .map(|statement| statement.lines.as_ref())
        .collect::<Option<Vec<_>>>()?;
    if spans.windows(2).any(|pair| {
        pair[0].end >= pair[1].start || !whitespace(text, pair[0].end..pair[1].start)
    }) {
        return None;
    }
    let first_line = statements[first].lines.as_ref()?;
    let last_line = statements[last].lines.as_ref()?;
    let end_of_selection =
        text.offset_of_line(text.line_of_offset(last_line.end) + 1);
    if selection.start < first_line.start || selection.end > end_of_selection {
        return None;
    }

    let (earlier, later) = match direction {
        StatementDirection::Up => (
            statements[first - 1].lines.clone()?,
            first_line.start..last_line.end,
        ),
        StatementDirection::Down => (
            first_line.start..last_line.end,
            statements[last + 1].lines.clone()?,
        ),
    };
    Some(StatementMove { earlier, later })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_lines_reject_inline_code_and_preserve_crlf_indentation() {
        let text = Rope::from("  a();  \r\n  b(); c();\r\n");
        assert_eq!(complete_lines(&text, &(2..6)), Some(0..8));
        assert_eq!(complete_lines(&text, &(12..16)), None);
        assert_eq!(complete_lines(&text, &(17..21)), None);
    }

    fn swap(
        source: &str,
        syntax: &Syntax,
        selection: Range<usize>,
        direction: StatementDirection,
    ) -> Option<String> {
        let plan = syntax.dart_statement_move(selection, direction)?;
        use crate::{buffer::Buffer, editor::EditType, selection::Selection};
        let mut buffer = Buffer::new(source);
        buffer.edit(
            [
                (
                    Selection::region(plan.earlier.start, plan.earlier.end),
                    &source[plan.later.clone()],
                ),
                (
                    Selection::region(plan.later.start, plan.later.end),
                    &source[plan.earlier.clone()],
                ),
            ],
            EditType::MoveLine,
        );
        let result = buffer.text().to_string();
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), source);
        Some(result)
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn moves_dart_statements_with_comments_without_crossing_scope() {
        let source = concat!(
            "void main() {\r\n",
            "  // Build the widget.\r\n",
            "  final item = Widget(\r\n",
            "    'café',\r\n",
            "  ); // preview\r\n",
            "\r\n",
            "  if (enabled) {\r\n",
            "    show(item);\r\n",
            "    debug(item);\r\n",
            "  }\r\n",
            "  finish();\r\n",
            "}\r\n",
        );
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        let inside = source.find("café").unwrap();
        let changed =
            swap(source, &syntax, inside..inside, StatementDirection::Down).unwrap();
        assert!(changed.starts_with("void main() {\r\n  if (enabled) {"));
        assert!(changed.contains("  }\r\n\r\n  // Build the widget.\r\n  final item = Widget(\r\n    'café',\r\n  ); // preview\r\n  finish();"));
        let mut moved_syntax = Syntax::from_language(SparrowLanguage::Dart);
        moved_syntax.parse(1, Rope::from(changed.as_str()), None);
        let moved = changed.find("café").unwrap();
        assert_eq!(
            swap(
                &changed,
                &moved_syntax,
                moved..moved,
                StatementDirection::Up
            ),
            Some(source.into())
        );
        let inner = source.find("show(item)").unwrap();
        assert!(
            swap(source, &syntax, inner..inner, StatementDirection::Up).is_none()
        );
        let changed =
            swap(source, &syntax, inner..inner, StatementDirection::Down).unwrap();
        assert!(changed.contains("    debug(item);\r\n    show(item);"));
        let last = source.find("finish()").unwrap();
        assert!(
            swap(source, &syntax, last..last, StatementDirection::Down).is_none()
        );
        let first = source.find("final item").unwrap() - 2;
        let through_if = source.find("  finish()").unwrap();
        let changed =
            swap(source, &syntax, first..through_if, StatementDirection::Down)
                .unwrap();
        assert!(
            changed.starts_with(
                "void main() {\r\n  finish();\r\n  // Build the widget."
            )
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn treats_switch_cases_as_separate_scopes() {
        let source = "void f(int n) {\n  switch (n) {\n    case 1:\n      first();\n      second();\n    default:\n      third();\n  }\n}\n";
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        let first = source.find("first()").unwrap();
        let second = source.find("second()").unwrap();
        assert!(
            swap(source, &syntax, first..first, StatementDirection::Up).is_none()
        );
        assert!(
            swap(source, &syntax, second..second, StatementDirection::Down)
                .is_none()
        );
        assert!(
            swap(source, &syntax, first..first, StatementDirection::Down)
                .unwrap()
                .contains("case 1:\n      second();\n      first();\n    default:")
        );
    }
}
