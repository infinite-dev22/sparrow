use floem::reactive::{SignalGet, SignalUpdate, SignalWith, batch};
use sparrow_core::{
    buffer::{Buffer, rope_text::RopeText},
    cursor::CursorMode,
    editor::EditType,
    selection::Selection,
    syntax::{PostfixKind, PostfixTemplate},
};

use super::EditorData;

fn postfix_expansion(buffer: &Buffer, template: PostfixTemplate) -> (String, usize) {
    let original = buffer.text().slice(template.expression);
    let ending = buffer.line_ending();
    let expression = ending.normalize(&original);
    let indent = buffer.indent_on_line(buffer.line_of_offset(template.target.start));
    let newline = ending.get_chars();
    let body_indent = buffer.indent_unit();
    let header = match template.kind {
        PostfixKind::If => format!("if ({expression})"),
        PostfixKind::Null => format!("if (({expression}) == null)"),
        PostfixKind::NotNull => format!("if (({expression}) != null)"),
        PostfixKind::For => format!("for (final item in {expression})"),
    };
    let mut replacement = format!("{header} {{{newline}{indent}{body_indent}");
    let destination = template.target.start + replacement.len();
    replacement.push_str(newline);
    replacement.push_str(&indent);
    replacement.push('}');
    (replacement, destination)
}

impl EditorData {
    pub(crate) fn expand_dart_postfix(&self) -> bool {
        let doc = self.doc();
        if !doc.loaded()
            || !doc.content.with_untracked(|content| {
                !content.read_only()
                    && content
                        .path()
                        .is_some_and(|path| crate::dart::is_dart_path(path))
            })
        {
            return false;
        }
        let mut cursor = self.cursor().get_untracked();
        let before = cursor.mode.clone();
        let CursorMode::Insert(selection) = &before else {
            return false;
        };
        if selection.len() != 1 || !selection.is_caret() {
            return false;
        }

        let edit = doc.buffer.with_untracked(|buffer| {
            let template = doc.syntax.with_untracked(|syntax| {
                syntax.dart_postfix_template(buffer.text(), selection.min_offset())
            })?;
            let target =
                Selection::region(template.target.start, template.target.end);
            let (replacement, destination) = postfix_expansion(buffer, template);
            Some((target, replacement, destination))
        });
        let Some((target, replacement, destination)) = edit else {
            return false;
        };
        batch(|| {
            let Some(delta) =
                doc.do_raw_edit(&[(target, replacement.as_str())], EditType::Other)
            else {
                return false;
            };
            cursor.mode = CursorMode::Insert(Selection::caret(destination));
            cursor.horiz = None;
            doc.buffer.update(|buffer| {
                buffer.set_cursor_before(before);
                buffer.set_cursor_after(cursor.mode.clone());
            });
            self.cursor().set(cursor);
            self.snippet.set(None);
            self.cancel_completion();
            self.cancel_inline_completion();
            self.cancel_signature_help();
            self.apply_deltas(&[delta]);
            true
        })
    }
}

#[cfg(test)]
mod tests;
