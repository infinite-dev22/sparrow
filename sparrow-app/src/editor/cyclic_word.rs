use std::ops::Range;

use floem::reactive::{SignalGet, SignalUpdate, SignalWith};
use indexmap::IndexSet;
use lapce_xi_rope::Rope;
use sparrow_core::{cursor::CursorMode, selection::Selection};
use sparrow_rpc::buffer::BufferId;

use super::{EditorData, identifier_at};
use crate::{dart::is_identifier_continue, main_split::MainSplitData};

mod sources;
#[cfg(test)]
mod tests;

// Bound work on the editor thread, including when generated files are open.
const WINDOW: usize = 256 * 1024;
const MAX_WORDS: usize = 256;

#[derive(Debug)]
pub(super) struct Session {
    document: (BufferId, u64),
    cycle: Cycle,
}

#[derive(Debug)]
struct Cycle {
    start: usize,
    words: IndexSet<String>,
    index: usize,
    backward: bool,
}

fn collect_words(
    words: &mut IndexSet<String>,
    prefix: &str,
    text: &Rope,
    range: Range<usize>,
    reverse: bool,
) {
    let start = text.at_or_next_codepoint_boundary(range.start).unwrap();
    let end = text.at_or_prev_codepoint_boundary(range.end).unwrap();
    if start >= end {
        return;
    }
    let source = text.slice_to_cow(start..end);
    let mut tokens = source.split(|c| !is_identifier_continue(c));
    // Discard partial words cut by the scan budget.
    if start > 0 {
        tokens.next();
    }
    if end < text.len() {
        tokens.next_back();
    }
    while words.len() < MAX_WORDS {
        let token = if reverse {
            tokens.next_back()
        } else {
            tokens.next()
        };
        let Some(token) = token else { break };
        if token.len() > prefix.len()
            && token.starts_with(prefix)
            && !words.contains(token)
        {
            words.insert(token.to_owned());
        }
    }
}

impl Cycle {
    fn start(
        text: &Rope,
        mode: &CursorMode,
        backward: bool,
        others: impl FnOnce() -> Vec<Rope>,
    ) -> Option<Self> {
        let CursorMode::Insert(selection) = mode else {
            return None;
        };
        let caret = selection.current_caret()?;
        let region = identifier_at(text, caret);
        if region.is_caret() || region.end != caret {
            return None;
        }
        let start = region.start;
        let prefix = text.slice_to_cow(start..caret);
        let mut words = IndexSet::new();
        for before in [!backward, backward] {
            let range = if before {
                start.saturating_sub(WINDOW)..start
            } else {
                caret..(caret + WINDOW).min(text.len())
            };
            collect_words(&mut words, &prefix, text, range, before);
        }
        if words.len() < MAX_WORDS {
            let mut budget = 4 * WINDOW;
            for other in others() {
                let len = other.len().min(WINDOW).min(budget);
                collect_words(&mut words, &prefix, &other, 0..len, false);
                budget -= len;
                if budget == 0 || words.len() == MAX_WORDS {
                    break;
                }
            }
        }
        (!words.is_empty()).then_some(Self {
            start,
            words,
            index: 0,
            backward,
        })
    }

    fn word(&self) -> &str {
        &self.words[self.index]
    }

    fn advance(&mut self, backward: bool) {
        let len = self.words.len();
        let step = if backward == self.backward {
            1
        } else {
            len - 1
        };
        self.index = (self.index + step) % len;
    }
}

impl Session {
    fn matches(&self, document: (BufferId, u64), mode: &CursorMode) -> bool {
        self.document == document
            && matches!(mode, CursorMode::Insert(selection)
            if selection.current_caret() == Some(self.cycle.start + self.cycle.word().len()))
    }
}

impl EditorData {
    pub(crate) fn cyclic_expand_word(&self, split: &MainSplitData, backward: bool) {
        let doc = self.doc();
        if !doc.loaded() || doc.content.with_untracked(|c| c.read_only()) {
            return;
        }
        let cursor = self.cursor().get_untracked();
        let previous = self.word_cycle.try_update(Option::take).flatten();
        let cycle = if let Some(mut session) =
            previous.filter(|s| s.matches((doc.buffer_id, doc.rev()), &cursor.mode))
        {
            session.cycle.advance(backward);
            session.cycle
        } else {
            let Some(cycle) =
                Cycle::start(&self.text(), &cursor.mode, backward, || {
                    sources::other_texts(split, doc.buffer_id)
                })
            else {
                return;
            };
            cycle
        };

        let target = Selection::region(cycle.start, cursor.offset());
        let destination = cycle.start + cycle.word().len();
        self.apply_selection_edits(cursor, &[(target, cycle.word())], |_, _| {
            CursorMode::Insert(Selection::caret(destination))
        });
        self.word_cycle.set(Some(Session {
            document: (doc.buffer_id, doc.rev()),
            cycle,
        }));
    }
}
