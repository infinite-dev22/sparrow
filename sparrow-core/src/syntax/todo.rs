use crate::language::SparrowLanguage;

use super::{MoveDirection, Syntax};

const TODO_MARKERS: [&str; 2] = ["todo", "fixme"];

impl Syntax {
    pub fn dart_todo_positions(&self) -> Vec<usize> {
        if self.language != SparrowLanguage::Dart {
            return Vec::new();
        }
        let Some(tree) = self.layers.as_ref().and_then(|layers| layers.try_tree())
        else {
            return Vec::new();
        };

        let mut positions = Vec::new();
        collect_comment_markers(tree.root_node(), &self.text, &mut positions);
        positions.sort_unstable();
        positions.dedup();
        positions
    }

    pub fn dart_todo_position(
        &self,
        offset: usize,
        direction: MoveDirection,
    ) -> Option<usize> {
        let positions = self.dart_todo_positions();
        match direction {
            MoveDirection::Later => positions
                .iter()
                .copied()
                .find(|position| *position > offset)
                .or_else(|| positions.first().copied()),
            MoveDirection::Earlier => positions
                .iter()
                .copied()
                .rev()
                .find(|position| *position < offset)
                .or_else(|| positions.last().copied()),
        }
    }
}

fn collect_comment_markers(
    node: tree_sitter::Node<'_>,
    text: &lapce_xi_rope::Rope,
    positions: &mut Vec<usize>,
) {
    if matches!(node.kind(), "comment" | "documentation_comment") {
        let range = node.byte_range();
        let comment = text.slice_to_cow(range.clone());
        positions.extend(
            marker_positions(&comment)
                .into_iter()
                .map(|position| range.start + position),
        );
        return;
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_comment_markers(child, text, positions);
    }
}

fn marker_positions(comment: &str) -> Vec<usize> {
    let mut positions = Vec::new();
    let normalized = comment.to_ascii_lowercase();
    for marker in TODO_MARKERS {
        for (start, _) in normalized.match_indices(marker) {
            let end = start + marker.len();
            let before = comment[..start].chars().next_back();
            let after = comment[end..].chars().next();
            if before.is_none_or(|character| !is_identifier_character(character))
                && after.is_none_or(|character| !is_identifier_character(character))
            {
                positions.push(start);
            }
        }
    }
    positions.sort_unstable();
    positions
}

fn is_identifier_character(character: char) -> bool {
    character == '_' || character.is_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lapce_xi_rope::Rope;

    #[test]
    fn marker_matching_respects_identifier_boundaries() {
        let comment = "// todo: one; FiXmE later; TODOist is not a marker";
        assert_eq!(
            marker_positions(comment),
            vec![
                comment.find("todo").unwrap(),
                comment.find("FiXmE").unwrap()
            ]
        );
    }

    #[test]
    fn scans_dart_comments_but_not_string_literals() {
        let source = "void f() {\n  // TODO: first\n  final value = 'FIXME';\n  /* FIXME: second */\n}";
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);

        assert_eq!(
            syntax.dart_todo_positions(),
            vec![source.find("TODO").unwrap(), source.rfind("FIXME").unwrap()]
        );
    }

    #[test]
    fn todo_navigation_wraps_in_both_directions() {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        let source = "// TODO: first\n// FIXME: second";
        syntax.parse(1, Rope::from(source), None);
        let positions = syntax.dart_todo_positions();
        let first = source.find("TODO").unwrap();
        let second = source.find("FIXME").unwrap();

        assert_eq!(
            syntax.dart_todo_position(first, MoveDirection::Later),
            Some(second)
        );
        assert_eq!(
            syntax.dart_todo_position(first, MoveDirection::Earlier),
            Some(second)
        );
        assert_eq!(
            syntax.dart_todo_position(second, MoveDirection::Later),
            Some(first)
        );
        assert_eq!(positions, vec![first, second]);
    }

    #[test]
    fn non_dart_documents_have_no_dart_todos() {
        let syntax = Syntax::plaintext();
        assert!(syntax.dart_todo_positions().is_empty());
        assert_eq!(syntax.dart_todo_position(0, MoveDirection::Later), None);
    }
}
