use crate::dart::is_identifier_continue;
use lapce_xi_rope::{
    Cursor as RopeCursor, Rope,
    find::{CaseMatching, find},
};
use sparrow_core::{
    command::MultiSelectionCommand::{self, *},
    cursor::{Cursor, CursorMode},
    selection::{SelRegion, Selection},
};

#[cfg(test)]
mod tests;

fn expand(text: &Rope, region: SelRegion) -> SelRegion {
    if !region.is_caret() {
        return region;
    }
    let mut start = region.start;
    let mut end = start;
    let mut pos = RopeCursor::new(text, start);
    while start > 0 && pos.prev_codepoint().is_some_and(is_identifier_continue) {
        start = pos.pos();
    }
    pos.set(end);
    while end < text.len()
        && pos.next_codepoint().is_some_and(is_identifier_continue)
    {
        end = pos.pos();
    }
    SelRegion::new(start, end, None)
}

fn inside_word(text: &Rope, offset: usize) -> bool {
    offset > 0
        && offset < text.len()
        && RopeCursor::new(text, offset)
            .prev_codepoint()
            .is_some_and(is_identifier_continue)
        && RopeCursor::new(text, offset)
            .next_codepoint()
            .is_some_and(is_identifier_continue)
}

pub(super) fn select(
    text: &Rope,
    cursor: &mut Cursor,
    cmd: &MultiSelectionCommand,
    case_sensitive: bool,
    whole_words: bool,
) {
    let CursorMode::Insert(original) = &cursor.mode else {
        return;
    };
    let Some(&active) = original.last_inserted() else {
        return;
    };
    let seed = expand(text, active);
    let mut selection = original.clone();
    if *cmd == SelectNextCurrent && original.regions().iter().any(|r| r.is_caret()) {
        // Rebuild so two carets on the same identifier become one selection.
        selection = Selection::new();
        for &r in original.regions().iter().filter(|&&r| r != active) {
            selection.add_region(expand(text, r));
        }
        selection.add_region(seed);
    } else if !seed.is_caret() {
        if active.is_caret() {
            selection.replace_last_inserted_region(seed);
        }
        if !active.is_caret() || *cmd == SelectAllCurrent {
            select_matches(
                text,
                &mut selection,
                seed,
                cmd,
                case_sensitive,
                whole_words,
            );
        }
    }
    if selection != *original {
        cursor.set_insert(selection);
    }
}

fn select_matches(
    text: &Rope,
    selection: &mut Selection,
    seed: SelRegion,
    cmd: &MultiSelectionCommand,
    case_sensitive: bool,
    whole_words: bool,
) {
    let case = if case_sensitive {
        CaseMatching::Exact
    } else {
        CaseMatching::CaseInsensitive
    };
    let needle = text.slice_to_cow(seed.min()..seed.max());
    // Search the rope literally without changing the Find panel or using
    // its regex settings. Stop after one wrap, even at exhaustion.
    let mut scan = |range: std::ops::Range<usize>| {
        let mut pos = RopeCursor::new(text, range.start);
        let mut lines = text.lines_raw(range.start..text.len());
        while pos.pos() < range.end {
            let Some(start) = find(&mut pos, &mut lines, case, &needle, None) else {
                break;
            };
            let end = pos.pos();
            if end > range.end {
                break;
            }
            if whole_words && (inside_word(text, start) || inside_word(text, end)) {
                continue;
            }
            if let Some(taken) = selection
                .regions_in_range(start, end)
                .iter()
                .find(|r| r.min() < end && r.max() > start)
            {
                pos.set(taken.max());
                continue;
            }
            let region = SelRegion::new(start, end, None);
            if *cmd == SelectSkipCurrent {
                selection.replace_last_inserted_region(region);
            } else {
                selection.add_region(region);
            }
            if *cmd != SelectAllCurrent {
                return true;
            }
        }
        false
    };
    if *cmd == SelectAllCurrent {
        scan(0..seed.min());
        scan(seed.max()..text.len());
    } else if !scan(seed.max()..text.len()) {
        scan(0..seed.min());
    }
}
