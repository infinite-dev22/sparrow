use super::*;
use sparrow_core::{
    buffer::{Buffer, rope_text::RopeText},
    editor::EditType,
    selection::SelRegion,
};

fn caret(offset: usize) -> CursorMode {
    CursorMode::Insert(Selection::caret(offset))
}

#[test]
fn forward_prefers_nearest_previous_words_and_reverses_across_wrap() {
    let source = "buildApp buildPage buildPage bu; buildView buildApp";
    let mode = caret(source.find(';').unwrap());
    let mut cycle = Cycle::start(&Rope::from(source), &mode, false, || {
        vec![Rope::from("buildPage buildRoute")]
    })
    .unwrap();
    assert_eq!(cycle.word(), "buildPage");
    for expected in ["buildApp", "buildView", "buildRoute", "buildPage"] {
        cycle.advance(false);
        assert_eq!(cycle.word(), expected);
    }
    cycle.advance(true);
    assert_eq!(cycle.word(), "buildRoute");
    cycle.advance(true);
    assert_eq!(cycle.word(), "buildView");
}

#[test]
fn backward_starts_after_caret_and_cycles_in_the_requested_direction() {
    let source = "itemCount it; itemIndex itemId";
    let mode = caret(source.find(';').unwrap());
    let mut cycle =
        Cycle::start(&Rope::from(source), &mode, true, Vec::new).unwrap();
    assert_eq!(cycle.word(), "itemIndex");
    for expected in ["itemId", "itemCount", "itemIndex"] {
        cycle.advance(true);
        assert_eq!(cycle.word(), expected);
    }
    cycle.advance(false);
    assert_eq!(cycle.word(), "itemCount");
}

#[test]
fn matches_whole_dart_identifiers_in_other_buffers_case_sensitively() {
    let source = "final value = _$é";
    let mut cycle =
        Cycle::start(&Rope::from(source), &caret(source.len()), false, || {
            vec![Rope::from("x_$état _$État _$é"), Rope::from("_$état2")]
        })
        .unwrap();
    assert_eq!(cycle.start, "final value = ".len());
    assert_eq!(cycle.word(), "_$état2");
    cycle.advance(false);
    assert_eq!(cycle.word(), "_$état2");
}

#[test]
fn requires_a_single_insert_caret_at_the_end_of_a_prefix() {
    let text = Rope::from("fooBar foo");
    let mut multiple = Selection::caret(6);
    multiple.add_region(SelRegion::caret(text.len()));
    for mode in [
        caret(0),
        caret(7),
        caret(9),
        CursorMode::Normal(text.len()),
        CursorMode::Insert(Selection::region(7, text.len())),
        CursorMode::Insert(multiple),
    ] {
        assert!(Cycle::start(&text, &mode, false, Vec::new).is_none());
    }
}

#[test]
fn requires_a_strictly_longer_matching_word() {
    let text = Rope::from("foo FooBar _fooBar foo");
    assert!(Cycle::start(&text, &caret(text.len()), false, Vec::new).is_none());
}

#[test]
fn unicode_prefix_replacement_preserves_surrounding_code_and_is_undoable() {
    let source = "caféLabel();\r\nreturn obj.café;";
    let end = source.len() - 1;
    let mut buffer = Buffer::new(source);
    let cycle = Cycle::start(buffer.text(), &caret(end), false, Vec::new).unwrap();
    let target = Selection::region(cycle.start, end);
    buffer.edit([(&target, cycle.word())], EditType::Other);
    assert_eq!(
        buffer.text().to_string(),
        "caféLabel();\r\nreturn obj.caféLabel;"
    );
    buffer.do_undo().unwrap();
    assert_eq!(buffer.text().to_string(), source);
}

#[test]
fn session_is_scoped_to_the_edited_buffer_revision_and_caret() {
    let text = Rope::from("buildPage bu");
    let id = BufferId::next();
    let session = Session {
        document: (id, 2),
        cycle: Cycle::start(&text, &caret(text.len()), false, Vec::new).unwrap(),
    };
    let end = "buildPage buildPage".len();
    assert!(session.matches((id, 2), &caret(end)));
    assert!(!session.matches((id, 2), &caret(end - 1)));
    assert!(!session.matches((id, 3), &caret(end)));
    assert!(!session.matches((BufferId::next(), 2), &caret(end)));
    assert!(!session.matches(
        (id, 2),
        &CursorMode::Insert(Selection::region(end - 1, end))
    ));
}

#[test]
fn scan_edges_inside_unicode_identifiers_never_produce_partial_words() {
    let text = Rope::from("ébuildPartial buildFull buildTailé");
    let mut words = IndexSet::new();
    collect_words(&mut words, "bu", &text, 1..text.len() - 1, false);
    assert_eq!(words.into_iter().collect::<Vec<_>>(), ["buildFull"]);
}

#[test]
fn bounded_cycle_keeps_the_closest_distinct_words() {
    let mut source = String::new();
    for i in 0..=MAX_WORDS {
        source.push_str(&format!("item{i} "));
    }
    source.push_str("it");
    let mode = caret(source.len());
    let cycle = Cycle::start(&Rope::from(source), &mode, false, || {
        panic!("a full cycle should not inspect other buffers")
    })
    .unwrap();
    assert_eq!(cycle.word(), format!("item{MAX_WORDS}"));
    assert_eq!(cycle.words.len(), MAX_WORDS);
    assert!(!cycle.words.contains("item0"));
}
