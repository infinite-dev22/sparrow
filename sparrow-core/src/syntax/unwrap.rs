use std::ops::Range;

use tree_sitter::Node;

use super::Syntax;

#[derive(Debug, PartialEq, Eq)]
pub struct UnwrapEdit {
    pub title: &'static str,
    pub target: Range<usize>,
    pub keep: Option<Range<usize>>,
}

impl Syntax {
    pub fn dart_unwrap_edits(&self, offset: usize) -> Vec<UnwrapEdit> {
        let Some(node) = self.dart_syntax_node(&(offset..offset)) else {
            return Vec::new();
        };
        let mut current = Some(node);
        while let Some(statement) = current {
            current = statement.parent();
            if matches!(
                statement.kind(),
                "function_body" | "function_expression_body" | "lambda_expression"
            ) {
                break;
            }
            if matches!(statement.kind(), "if_statement" | "try_statement")
                && !statement.has_error()
                && current.is_some_and(|parent| {
                    matches!(
                        parent.kind(),
                        "block"
                            | "switch_statement_case"
                            | "switch_statement_default"
                    )
                })
            {
                return alternatives(statement);
            }
        }
        Vec::new()
    }
}

fn alternatives(statement: Node<'_>) -> Vec<UnwrapEdit> {
    let (bodies, remove): (&[(&str, &str)], _) = match statement.kind() {
        "if_statement" => (
            &[
                ("consequence", "Unwrap if and keep the then block"),
                ("alternative", "Unwrap if and keep the else block"),
            ],
            "Remove if statement",
        ),
        "try_statement" => (
            &[("body", "Unwrap try and keep its body")],
            "Remove try statement",
        ),
        _ => return Vec::new(),
    };
    let target = statement.byte_range();
    let binds_pattern = statement.kind() == "if_statement"
        && statement
            .children(&mut statement.walk())
            .any(|child| child.kind() == "case");
    let mut edits = bodies
        .iter()
        .filter_map(|&(field, title)| {
            if field == "consequence" && binds_pattern {
                // Bindings from an if-case condition are unavailable after unwrapping.
                return None;
            }
            let body = statement.child_by_field_name(field)?;
            // A standalone block retains the original branch's variable scope and
            // preserves whitespace in any multiline string literals.
            (body.kind() == "block").then(|| UnwrapEdit {
                title,
                target: target.clone(),
                keep: Some(body.byte_range()),
            })
        })
        .collect::<Vec<_>>();
    edits.push(UnwrapEdit {
        title: remove,
        target,
        keep: None,
    });
    edits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::SparrowLanguage;
    use lapce_xi_rope::Rope;

    fn edits_at(source: &str, word: &str) -> Vec<UnwrapEdit> {
        let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
        syntax.parse(1, Rope::from(source), None);
        syntax.dart_unwrap_edits(source.find(word).unwrap())
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn unwraps_nearest_braced_branches_and_can_remove_the_statement() {
        let source =
            "void f() { if (outer) { if (inner) { keep(); } else { other(); } } }";
        let edits = edits_at(source, "keep");
        assert_eq!(edits.len(), 3);
        assert_eq!(
            &source[edits[0].target.clone()],
            "if (inner) { keep(); } else { other(); }"
        );
        assert_eq!(&source[edits[0].keep.clone().unwrap()], "{ keep(); }");
        assert_eq!(&source[edits[1].keep.clone().unwrap()], "{ other(); }");
        assert!(edits[2].keep.is_none());
    }

    #[test]
    #[ignore = "requires Sparrow's installed Dart tree-sitter grammar"]
    fn keeps_only_the_try_body_and_leaves_pattern_bindings_in_scope() {
        let source = "void f() { try { run(); } on Error catch (e) { log(e); } finally { cleanup(); } }";
        let edits = edits_at(source, "log");
        assert_eq!(edits.len(), 2);
        assert_eq!(&source[edits[0].keep.clone().unwrap()], "{ run(); }");
        assert!(edits[1].keep.is_none());

        let source =
            "void f(Object x) { if (x case int n) { show(n); } else { other(); } }";
        let edits = edits_at(source, "show");
        assert_eq!(edits.len(), 2);
        assert_eq!(&source[edits[0].keep.clone().unwrap()], "{ other(); }");
        assert!(edits[1].keep.is_none());
    }
}
