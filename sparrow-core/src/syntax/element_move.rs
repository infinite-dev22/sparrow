//! Swaps of comma-separated elements in Dart expressions.

use std::ops::Range;

use tree_sitter::Node;

use super::{MoveDirection, Syntax, SyntaxMove};

impl Syntax {
    pub fn dart_element_move(
        &self,
        selection: Range<usize>,
        direction: MoveDirection,
    ) -> Option<SyntaxMove> {
        let mut node = self.dart_syntax_node(&selection)?;
        loop {
            if let Some((open, close)) = delimiters(node.kind()) {
                let mut cursor = node.walk();
                let mut children = node.children(&mut cursor);
                let opening = children.find(|child| child.kind() == open)?;
                let closing = node.child(node.child_count().checked_sub(1)?)?;
                if closing.kind() == close
                    && opening.end_byte() <= selection.start
                    && selection.end <= closing.start_byte()
                {
                    if node.has_error() {
                        return None;
                    }
                    let elements =
                        elements(children.take_while(|child| *child != closing))?;
                    return plan_move(&elements, &selection, direction);
                }
            }
            node = node.parent()?;
        }
    }
}

fn delimiters(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        "arguments" | "record_literal" => Some(("(", ")")),
        "list_literal" => Some(("[", "]")),
        "set_or_map_literal" => Some(("{", "}")),
        _ => None,
    }
}

struct Element {
    span: Range<usize>,
    named: bool,
    touches_comment: bool,
}

fn elements<'tree>(
    children: impl Iterator<Item = Node<'tree>>,
) -> Option<Vec<Element>> {
    let mut elements: Vec<Element> = Vec::new();
    let mut current: Option<Element> = None;
    let mut leading_comment = false;
    // A collection expression can span several sibling nodes, such as an
    // identifier and a call selector. Only direct commas separate elements.
    for child in children {
        match child.kind() {
            "," => elements.push(current.take()?),
            "comment" | "documentation_comment" => {
                if let Some(element) = &mut current {
                    element.touches_comment = true;
                } else {
                    // A comment after a comma can belong to either neighbor.
                    if let Some(previous) = elements.last_mut() {
                        previous.touches_comment = true;
                    }
                    leading_comment = true;
                }
            }
            _ => {
                if let Some(element) = &mut current {
                    element.span.end = child.end_byte();
                } else {
                    current = Some(Element {
                        span: child.byte_range(),
                        named: child.kind() == "named_argument"
                            || (child.kind() == "record_field"
                                && child
                                    .named_child(0)
                                    .is_some_and(|part| part.kind() == "label")),
                        touches_comment: std::mem::take(&mut leading_comment),
                    });
                }
            }
        }
    }
    elements.extend(current);
    Some(elements)
}

fn plan_move(
    elements: &[Element],
    selection: &Range<usize>,
    direction: MoveDirection,
) -> Option<SyntaxMove> {
    let first = elements.iter().position(|element| {
        element.span.contains(&selection.start)
            || (selection.is_empty() && element.span.end == selection.start)
    })?;
    let last = if selection.is_empty() {
        first
    } else {
        elements.iter().rposition(|element| {
            element.span.start < selection.end && selection.end <= element.span.end
        })?
    };
    let peer = match direction {
        MoveDirection::Earlier => first.checked_sub(1)?,
        MoveDirection::Later => last + 1,
    };
    let peer = elements.get(peer)?;
    let selected = elements.get(first..=last)?;
    if peer.touches_comment
        || selected
            .iter()
            .any(|element| element.touches_comment || element.named != peer.named)
    {
        return None;
    }
    let group = elements[first].span.start..elements[last].span.end;
    Some(match direction {
        MoveDirection::Earlier => SyntaxMove {
            earlier: peer.span.clone(),
            later: group,
        },
        MoveDirection::Later => SyntaxMove {
            earlier: group,
            later: peer.span.clone(),
        },
    })
}

#[cfg(test)]
mod tests {
    use lapce_xi_rope::Rope;

    use super::*;
    use crate::language::SparrowLanguage;

    fn move_marked(source: &str, direction: MoveDirection) -> Option<String> {
        let start = source.find('¦').unwrap();
        let mut source = source.replacen('¦', "", 1);
        let end = source.find('¦').unwrap_or(start);
        source = source.replacen('¦', "", 1);
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source.as_str()), None);
        let plan = syntax.dart_element_move(start..end, direction)?;
        let earlier = source[plan.earlier.clone()].to_owned();
        let later = source[plan.later.clone()].to_owned();
        source.replace_range(plan.later, &earlier);
        source.replace_range(plan.earlier, &later);
        Some(source)
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn reorders_widget_arguments_and_children() {
        assert_eq!(
            move_marked(
                "final w = Card(key: id, chi¦ld: Text('café'),);",
                MoveDirection::Earlier,
            ),
            Some("final w = Card(child: Text('café'), key: id,);".into())
        );
        assert_eq!(
            move_marked(
                "final w = Column(children: <Widget>[\r\n  const A¦(),\r\n  if (ok) B(),\r\n  ...others,\r\n]);",
                MoveDirection::Later,
            ),
            Some(
                "final w = Column(children: <Widget>[\r\n  if (ok) B(),\r\n  const A(),\r\n  ...others,\r\n]);"
                    .into()
            )
        );
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn reorders_selections_and_comma_separated_literals() {
        for (source, expected) in [
            (
                "final x = f(¦a, g(1, 2)¦, b);",
                "final x = f(b, a, g(1, 2));",
            ),
            (
                "final x = {'o¦ne': 1, 'two': 2};",
                "final x = {'two': 2, 'one': 1};",
            ),
            ("final x = <int>{¦1, 2};", "final x = <int>{2, 1};"),
            ("final x = (1, ¦a: 2, b: 3);", "final x = (1, b: 3, a: 2);"),
            (
                "final x = [/* documented */ a, ¦b, c];",
                "final x = [/* documented */ a, c, b];",
            ),
        ] {
            assert_eq!(
                move_marked(source, MoveDirection::Later),
                Some(expected.into()),
                "{source}"
            );
        }
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn respects_the_nearest_list_and_ambiguous_boundaries() {
        for source in [
            "final x = [f(0, ¦1), g()];",
            "final x = f(¦1, name: 2);",
            "final x = [¦a, // related to a\n b];",
            "final x = [a¦, ¦b];",
            "final x = [¦a, b + ];",
        ] {
            assert_eq!(move_marked(source, MoveDirection::Later), None, "{source}");
        }
    }
}
