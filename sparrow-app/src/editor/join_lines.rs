use floem::reactive::{SignalGet, SignalWith};
use lapce_xi_rope::Rope;
use sparrow_core::{
    buffer::rope_text::RopeText, cursor::CursorMode, selection::Selection,
    syntax::JoinBoundary,
};

use super::EditorData;

mod cursor;
#[cfg(test)]
mod tests;

impl EditorData {
    /// Only non-Dart documents should fall through to the generic editor join.
    pub(super) fn join_dart_lines(&self) -> bool {
        let doc = self.doc();
        if !doc.content.with_untracked(|c| {
            c.path().is_some_and(|p| crate::dart::is_dart_path(p))
        }) {
            return false;
        }
        if !doc.loaded()
            || self.editor.read_only.get_untracked()
            || doc.content.with_untracked(|c| c.read_only())
        {
            return true;
        }
        let caret = self.cursor().get_untracked();
        let edits = doc.syntax.with_untracked(|syntax| {
            if syntax.rev != doc.rev() {
                return Vec::new();
            }
            join_edits(&syntax.text, &caret.mode, |lf| {
                syntax.dart_join_boundary(lf)
            })
        });
        if !edits.is_empty() {
            self.apply_selection_edits(caret, &edits, cursor::after);
        }
        true
    }
}

fn comment_body(line: &str) -> Option<(&str, &str)> {
    let marker = if line.starts_with("///") { "///" } else { "//" };
    let body = line.strip_prefix(marker)?.trim_start();
    if body.is_empty()
        || body.starts_with("ignore:")
        || body.starts_with("ignore_for_file:")
        || body.starts_with("dart format")
        || body.starts_with("@dart")
    {
        return None;
    }
    Some((marker, body))
}

fn separator(left: &str, right: &str) -> &'static str {
    if right.is_empty()
        || left.ends_with(['(', '['])
        || right.starts_with([')', ']', '}', ',', ';'])
        || (right.starts_with('.')
            && !right.starts_with("...")
            && !left.ends_with(['.', '?']))
        || right.starts_with("?.")
        || (left.ends_with('.') && !left.ends_with("..."))
        || (left.ends_with('{') && !right.starts_with("//"))
    {
        ""
    } else {
        " "
    }
}

fn join_edits(
    text: &Rope,
    mode: &CursorMode,
    classify: impl Fn(usize) -> JoinBoundary,
) -> Vec<(Selection, &'static str)> {
    let mut lines = cursor::boundaries(text, mode).into_iter().peekable();
    let mut edits = Vec::new();
    while let Some(line) = lines.next() {
        let start = text.offset_of_line(line);
        let lf = text.offset_of_line(line + 1) - 1;
        let boundary = classify(lf);
        if matches!(boundary, JoinBoundary::Protected) {
            continue;
        }
        let body = text.slice_to_cow(start..lf);
        let left = body.trim_end();
        if left.is_empty() {
            // Keep the indentation of the first nonblank line.
            edits.push((Selection::region(start, lf + 1), ""));
            continue;
        }
        // Consume intervening blank lines once, so edits never overlap and
        // comment protection still applies across blank lines.
        let mut next = line + 1;
        let right_line = loop {
            let content = text.line_content(next);
            if !content.trim().is_empty()
                || lines.peek() != Some(&next)
                || matches!(
                    classify(text.offset_of_line(next + 1) - 1),
                    JoinBoundary::Protected
                )
            {
                break content;
            }
            lines.next();
            next += 1;
        };
        let right = right_line.trim_end_matches(['\r', '\n']);
        let mut rest = right.trim_start();
        let space = match boundary {
            JoinBoundary::Protected => unreachable!(),
            JoinBoundary::LineComment(offset) => {
                let Some((marker, _)) = comment_body(&left[offset - start..]) else {
                    continue;
                };
                let Some((prefix, body)) = comment_body(rest) else {
                    continue;
                };
                if marker != prefix {
                    continue;
                }
                rest = body;
                " "
            }
            JoinBoundary::Code => {
                if rest.starts_with("//") && comment_body(rest).is_none() {
                    continue;
                }
                separator(left, rest)
            }
        };
        let end = text.offset_of_line(next) + right.len() - rest.len();
        edits.push((Selection::region(start + left.len(), end), space));
    }
    edits
}
