use super::*;

fn insert(selection: Selection) -> Cursor {
    Cursor::new(CursorMode::Insert(selection), None, None)
}

fn ranges(cursor: &Cursor) -> Vec<(usize, usize)> {
    cursor.regions_iter().collect()
}

#[test]
fn next_wraps_and_skip_replaces_only_the_active_match() {
    let text = Rope::from("foo foo foo");
    let mut cursor = insert(Selection::caret(9));
    select(&text, &mut cursor, &SelectNextCurrent, true, true);
    assert_eq!(ranges(&cursor), [(8, 11)]);
    select(&text, &mut cursor, &SelectNextCurrent, true, true);
    assert_eq!(ranges(&cursor), [(0, 3), (8, 11)]);
    let before_skip = cursor.mode.clone();

    select(&text, &mut cursor, &SelectSkipCurrent, true, true);
    assert_eq!(ranges(&cursor), [(4, 7), (8, 11)]);
    assert_eq!(cursor.history_selections.len(), 3);
    assert_eq!(
        CursorMode::Insert(cursor.history_selections.pop().unwrap()),
        before_skip
    );
}

#[test]
fn next_expands_all_carets_but_skip_expands_only_the_active_one() {
    let text = Rope::from("foo bar");
    let mut selection = Selection::caret(1);
    selection.add_region(SelRegion::caret(5));
    let mut next = insert(selection.clone());
    let mut skip = insert(selection);
    select(&text, &mut next, &SelectNextCurrent, true, true);
    select(&text, &mut skip, &SelectSkipCurrent, true, true);
    assert_eq!(ranges(&next), [(0, 3), (4, 7)]);
    assert_eq!(ranges(&skip), [(1, 1), (4, 7)]);
}

#[test]
fn all_uses_the_active_selection_and_preserves_other_regions() {
    let text = Rope::from("foo bar foo bar");
    let mut selection = Selection::region(0, 3);
    selection.add_region(SelRegion::new(12, 15, None));
    let mut cursor = insert(selection);
    select(&text, &mut cursor, &SelectAllCurrent, true, true);
    assert_eq!(ranges(&cursor), [(0, 3), (4, 7), (12, 15)]);
}

#[test]
fn dart_identifier_boundaries_include_dollars_underscores_and_digits() {
    let text = Rope::from("id $id _id id2 obj.id $id");
    let mut cursor = Cursor::origin(false);
    select(&text, &mut cursor, &SelectAllCurrent, true, true);
    assert_eq!(ranges(&cursor), [(0, 2), (19, 21)]);
    let mut dollar = insert(Selection::caret(5));
    select(&text, &mut dollar, &SelectAllCurrent, true, true);
    assert_eq!(ranges(&dollar), [(3, 6), (22, 25)]);
}

#[test]
fn explicit_selection_matches_regex_metacharacters_literally() {
    let text = Rope::from("a.b() axb() a.b()");
    let mut cursor = insert(Selection::region(0, 5));
    select(&text, &mut cursor, &SelectAllCurrent, true, true);
    assert_eq!(ranges(&cursor), [(0, 5), (12, 17)]);
}

#[test]
fn case_and_word_settings_are_independent_and_offsets_are_utf8_bytes() {
    let text = Rope::from("é É été");
    for (case, whole, expected) in [
        (true, true, vec![(0, 2)]),
        (false, true, vec![(0, 2), (3, 5)]),
        (true, false, vec![(0, 2), (6, 8), (9, 11)]),
        (false, false, vec![(0, 2), (3, 5), (6, 8), (9, 11)]),
    ] {
        let mut cursor = insert(Selection::region(0, 2));
        select(&text, &mut cursor, &SelectAllCurrent, case, whole);
        assert_eq!(ranges(&cursor), expected);
    }
}

#[test]
fn exhausted_matches_and_empty_documents_preserve_cursor_and_history() {
    for command in [SelectNextCurrent, SelectSkipCurrent, SelectAllCurrent] {
        for (text, mut cursor) in [
            (Rope::from(""), Cursor::origin(false)),
            (Rope::from("foo"), insert(Selection::region(0, 3))),
            (Rope::from("foo"), Cursor::origin(true)),
        ] {
            let before = cursor.clone();
            select(&text, &mut cursor, &command, true, true);
            assert_eq!(cursor, before);
        }
    }
}
