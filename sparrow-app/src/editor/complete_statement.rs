use floem::reactive::{SignalGet, SignalUpdate, SignalWith, batch};
use sparrow_core::{
    buffer::{Buffer, rope_text::RopeText},
    cursor::CursorMode,
    editor::EditType,
    selection::Selection,
    syntax::StatementCompletion,
};

use super::EditorData;

fn statement_edits(
    buffer: &Buffer,
    completion: StatementCompletion,
) -> (Vec<(Selection, String)>, usize) {
    let mut edits = Vec::new();
    if let Some(semicolon) = completion.semicolon {
        edits.push((Selection::caret(semicolon), String::from(";")));
    }
    let destination = if let Some(newline) = completion.newline {
        let indent = buffer.indent_on_line(completion.indent_line);
        let inserted = format!("{}{indent}", buffer.line_ending().get_chars());
        let destination = newline + edits.len() + inserted.len();
        if let Some((_, semicolon)) = edits
            .last_mut()
            .filter(|(selection, _)| selection.min_offset() == newline)
        {
            semicolon.push_str(&inserted);
        } else {
            edits.push((Selection::caret(newline), inserted));
        }
        destination
    } else {
        completion.semicolon.expect("completion contains an edit") + 1
    };
    (edits, destination)
}

impl EditorData {
    pub(crate) fn complete_current_statement(&self) {
        let doc = self.doc();
        let mut cursor = self.cursor().get_untracked();
        let before = cursor.mode.clone();
        let offset = match &before {
            CursorMode::Normal(offset) => *offset,
            CursorMode::Insert(selection)
                if selection.regions().len() == 1 && selection.is_caret() =>
            {
                selection.min_offset()
            }
            _ => return,
        };
        let completion = doc.syntax.with_untracked(|syntax| {
            (syntax.rev == doc.rev())
                .then(|| syntax.complete_dart_statement(offset))
                .flatten()
        });
        let Some(completion) = completion else {
            return;
        };
        let (edits, destination) = doc
            .buffer
            .with_untracked(|buffer| statement_edits(buffer, completion));
        let edits = edits
            .iter()
            .map(|(selection, text)| (selection, text.as_str()))
            .collect::<Vec<_>>();
        batch(|| {
            let Some(delta) = doc.do_raw_edit(&edits, EditType::Other) else {
                return;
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
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_the_semicolon_and_indented_crlf_line_as_one_edit() {
        let original = "void f() {\r\n\tshow() // note\r\n}\r\n";
        let mut buffer = Buffer::new(original);
        let completion = StatementCompletion {
            semicolon: Some(original.find(" // note").unwrap()),
            newline: Some(original.find("\r\n}").unwrap()),
            indent_line: 1,
        };
        let (edits, destination) = statement_edits(&buffer, completion);
        buffer.edit(
            edits
                .iter()
                .map(|(selection, text)| (selection, text.as_str())),
            EditType::Other,
        );
        let changed = buffer.text().to_string();
        assert_eq!(changed, "void f() {\r\n\tshow(); // note\r\n\t\r\n}\r\n");
        assert_eq!(&changed[destination..], "\r\n}\r\n");
        buffer.do_undo().unwrap();
        assert_eq!(buffer.text().to_string(), original);
    }
}
