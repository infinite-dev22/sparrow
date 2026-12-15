use super::*;

fn marks() -> Bookmarks {
    BTreeMap::from([
        (PathBuf::from("lib/c.dart"), BTreeSet::from([2, 12])),
        (PathBuf::from("lib/a.dart"), BTreeSet::from([0, 5, 20])),
    ])
}

#[test]
fn traverses_lines_then_files_in_palette_order_and_wraps() {
    let marks = marks();
    let a = Path::new("lib/a.dart");
    let c = Path::new("lib/c.dart");
    let order = [(a, 0), (a, 5), (a, 20), (c, 2), (c, 12)];
    for (index, &here) in order.iter().enumerate() {
        let next = order[(index + 1) % order.len()];
        assert_eq!(
            adjacent(&marks, Some(here), false, |_| Some(usize::MAX)),
            Some(next)
        );
        assert_eq!(
            adjacent(&marks, Some(next), true, |_| Some(usize::MAX)),
            Some(here)
        );
    }
}

#[test]
fn unmarked_positions_use_the_nearest_bookmark_in_each_direction() {
    let marks = marks();
    let a = Path::new("lib/a.dart");
    let b = Path::new("lib/b.dart");
    let c = Path::new("lib/c.dart");
    for (here, before, after) in [
        ((a, 4), (a, 0), (a, 5)),
        ((b, 1), (a, 20), (c, 2)),
        ((c, 30), (c, 12), (a, 0)),
    ] {
        assert_eq!(
            adjacent(&marks, Some(here), true, |_| Some(usize::MAX)),
            Some(before)
        );
        assert_eq!(
            adjacent(&marks, Some(here), false, |_| Some(usize::MAX)),
            Some(after)
        );
    }
}

#[test]
fn no_active_file_starts_at_the_first_or_last_bookmark() {
    let marks = marks();
    assert_eq!(
        adjacent(&marks, None, false, |_| Some(usize::MAX)),
        Some((Path::new("lib/a.dart"), 0))
    );
    assert_eq!(
        adjacent(&marks, None, true, |_| Some(usize::MAX)),
        Some((Path::new("lib/c.dart"), 12))
    );
}

#[test]
fn skips_unavailable_files_and_stale_lines_but_includes_the_last_line() {
    let mut marks = marks();
    let a = Path::new("lib/a.dart");
    let c = Path::new("lib/c.dart");
    marks.insert(PathBuf::from("lib/b.dart"), BTreeSet::from([1]));
    let lengths = |path: &Path| {
        if path == a {
            Some(5)
        } else if path == c {
            Some(2)
        } else {
            None
        }
    };
    assert_eq!(adjacent(&marks, Some((a, 5)), false, lengths), Some((c, 2)));
    assert_eq!(adjacent(&marks, Some((c, 2)), true, lengths), Some((a, 5)));
    assert_eq!(adjacent(&marks, None, true, lengths), Some((c, 2)));
    assert_eq!(adjacent(&marks, None, false, |_| None), None);
}

#[test]
fn no_destination_when_empty_or_only_current_mark_is_available() {
    let a = Path::new("lib/a.dart");
    for backward in [false, true] {
        let mut marks = Bookmarks::new();
        assert_eq!(adjacent(&marks, None, backward, |_| Some(0)), None);
        marks.insert(PathBuf::from("lib/b.dart"), BTreeSet::new());
        assert_eq!(adjacent(&marks, None, backward, |_| Some(0)), None);
        marks.insert(a.to_path_buf(), BTreeSet::from([0, 7]));
        assert_eq!(adjacent(&marks, Some((a, 0)), backward, |_| Some(0)), None);
    }
}

#[test]
fn removing_the_last_bookmark_cleans_up_only_its_file() {
    let mut marks = Bookmarks::new();
    let a = PathBuf::from("lib/a.dart");
    let b = PathBuf::from("lib/b.dart");
    toggle(&mut marks, a.clone(), 0);
    toggle(&mut marks, a.clone(), 4);
    toggle(&mut marks, b.clone(), 7);
    toggle(&mut marks, a.clone(), 4);
    assert_eq!(marks[&a], BTreeSet::from([0]));
    toggle(&mut marks, a, 0);
    assert_eq!(marks, BTreeMap::from([(b, BTreeSet::from([7]))]));
}

#[test]
fn wraps_inside_one_file_when_other_paths_are_unavailable() {
    let marks = marks();
    let path = Path::new("lib/a.dart");
    let available = |p: &Path| (p == path).then_some(5);
    assert_eq!(
        adjacent(&marks, Some((path, 5)), false, available),
        Some((path, 0))
    );
    assert_eq!(
        adjacent(&marks, Some((path, 0)), true, available),
        Some((path, 5))
    );
}

#[test]
fn jumps_to_the_first_nonblank_character_on_the_bookmarked_line() {
    let source = "void main() {\n  runApp(const App());\n}";
    let target = location(Path::new("lib/main.dart"), 1);
    assert_eq!(
        target
            .position
            .unwrap()
            .to_offset(&lapce_xi_rope::Rope::from(source)),
        source.find("runApp").unwrap()
    );
}

#[test]
fn numbered_bookmarks_replace_toggle_and_keep_slots_independent() {
    let mut marks = NumberedBookmarks::default();
    let first = BookmarkTarget {
        path: "lib/a.dart".into(),
        line: 4,
    };
    let second = BookmarkTarget {
        path: "lib/b.dart".into(),
        line: 12,
    };
    toggle_numbered(&mut marks, 3, first.clone());
    toggle_numbered(&mut marks, 7, second.clone());
    assert_eq!(marks[&3], first);
    assert_eq!(marks[&7], second);
    let replacement = BookmarkTarget {
        path: "lib/c.dart".into(),
        line: 2,
    };
    toggle_numbered(&mut marks, 3, replacement.clone());
    assert_eq!(marks[&3], replacement.clone());
    toggle_numbered(&mut marks, 3, replacement);
    assert!(!marks.contains_key(&3));
    assert!(marks.contains_key(&7));
    toggle_numbered(&mut marks, 0, first);
    assert_eq!(marks.len(), 1);
}
