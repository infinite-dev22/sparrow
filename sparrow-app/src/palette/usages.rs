use std::{path::Path, rc::Rc};

use floem::{
    ext_event::create_ext_action,
    reactive::{SignalGet, SignalUpdate, SignalWith, batch},
};
use im::Vector;
use lsp_types::Location;
use sparrow_core::rope_text_pos::RopeTextPosition;

use super::{
    PaletteData, PaletteStatus,
    item::{PaletteItem, PaletteItemContent},
    kind::PaletteKind,
};
use crate::editor::location::{EditorLocation, EditorPosition};

impl PaletteData {
    pub(super) fn get_usages(&self) {
        self.items.set(Vector::new());
        self.filtered_items.set(Vector::new());
        let active_editor = self.main_split.active_editor;
        let Some(editor) = active_editor.get_untracked() else {
            self.source_message
                .set("Place the caret on a Dart symbol.".into());
            return;
        };
        let doc = editor.doc();
        let Some(path) = doc
            .content
            .with_untracked(|content| content.path().cloned())
            .filter(|path| doc.loaded() && crate::dart::is_dart_path(path))
        else {
            self.source_message
                .set("Place the caret on a Dart symbol.".into());
            return;
        };
        let lsp = &self.common.dart_lsp;
        if self.workspace.kind.is_remote() {
            self.source_message
                .set("Show Usages requires a local Dart analysis session.".into());
            return;
        }
        if !lsp.is_available() {
            self.source_message.set(lsp.unavailable_reason());
            return;
        }
        self.source_message.set("Finding Dart usages…".into());
        let offset = editor.cursor().with_untracked(|cursor| cursor.offset());
        let revision = doc.rev();
        let position = doc
            .buffer
            .with_untracked(|buffer| buffer.offset_to_position(offset));
        let run = self.run_id.get_untracked();
        let palette = self.clone();
        let editor_id = editor.id();
        let source_path = path.clone();
        let send = create_ext_action(
            self.common.scope,
            move |result: Result<Vec<Location>, String>| {
                if palette.status.get_untracked() == PaletteStatus::Inactive
                    || palette.kind.get_untracked() != PaletteKind::ShowUsages
                    || palette.run_id.get_untracked() != run
                {
                    return;
                }
                if doc.rev() != revision
                    || !active_editor.get_untracked().is_some_and(|editor| {
                        editor.id() == editor_id
                            && Rc::ptr_eq(&editor.doc(), &doc)
                            && editor
                                .cursor()
                                .with_untracked(|cursor| cursor.offset())
                                == offset
                    })
                {
                    palette.source_message.set(
                        "The source changed. Reopen Show Usages to search again."
                            .into(),
                    );
                    return;
                }
                match result {
                    Ok(locations) => {
                        let items = usage_items(
                            locations,
                            &source_path,
                            palette.workspace.path.as_deref(),
                        );
                        let message = if items.is_empty() {
                            "No usages found"
                        } else {
                            "No matching usages"
                        };
                        batch(|| {
                            palette.source_message.set(message.into());
                            palette.items.set(items);
                        });
                    }
                    Err(error) => palette.source_message.set(error),
                }
            },
        );
        lsp.references_result(&path, position, false, send);
    }
}

#[cfg(test)]
mod tests {
    use lsp_types::{Position, Range, Url};

    use super::*;

    #[test]
    fn usage_rows_keep_unique_exact_positions_and_put_the_current_file_first() {
        let root = std::env::temp_dir().join("usage-sort");
        let current = root.join("z.dart");
        let other = root.join("a.dart");
        let located = |path: &Path, character| {
            let start = Position::new(2, character);
            Location::new(
                Url::from_file_path(path).unwrap(),
                Range::new(start, start),
            )
        };
        let items = usage_items(
            vec![
                located(&other, 4),
                located(&current, 7),
                located(&current, 1),
                located(&current, 7),
                Location::new(Url::parse("dart:core").unwrap(), Range::default()),
            ],
            &current,
            Some(&root),
        );
        let labels = items
            .iter()
            .map(|item| item.filter_text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(labels, ["z.dart:3:2", "z.dart:3:8", "a.dart:3:5"]);
        assert!(matches!(
            &items[1].content,
            PaletteItemContent::SourceLocation { location }
                if location.path == current
                    && matches!(location.position, Some(EditorPosition::Position(p)) if p == Position::new(2, 7))
        ));
    }

    #[test]
    #[ignore = "requires an installed Dart SDK"]
    fn dart_usages_include_cross_file_calls_and_exclude_the_declaration() {
        use std::{fs, sync::mpsc, time::Duration};

        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let source = root.join("source.dart");
        let consumer = root.join("consumer.dart");
        let source_text = concat!(
            "void target() {}\n",
            "void local() { print('🙂'); target(); target(); }\n",
            "void shadow(void Function() target) { target(); }\n",
        );
        let consumer_text = "import 'source.dart';\nvoid main() { target(); }\n";
        fs::write(&source, source_text).unwrap();
        fs::write(&consumer, consumer_text).unwrap();
        fs::write(
            root.join("pubspec.yaml"),
            "name: usages_test\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\n",
        )
        .unwrap();
        let (service, _notifications) =
            crate::dart::DartLspService::spawn_for_templates(root.into());
        service.sync_document(source.clone(), Some((source_text.into(), 1)));
        service.sync_document(consumer, Some((consumer_text.into(), 1)));
        let (send, ready) = mpsc::channel();
        service.request_async(
            "dart/workspace/analysis/complete",
            serde_json::Value::Null,
            move |response| {
                let _ = send.send(response);
            },
        );
        let response = ready.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(response.get("error").is_none(), "{response}");
        let (send, result) = mpsc::channel();
        service.references_result(
            &source,
            Position::new(0, 6),
            false,
            move |result| {
                let _ = send.send(result);
            },
        );
        let locations = result
            .recv_timeout(Duration::from_secs(20))
            .unwrap()
            .unwrap();
        let (send, result) = mpsc::channel();
        service.document_highlights(
            &source,
            Position::new(0, 6),
            move |highlights| {
                let _ = send.send(highlights);
            },
        );
        let mut highlights = result
            .recv_timeout(Duration::from_secs(20))
            .unwrap()
            .into_iter()
            .map(|highlight| highlight.range.start)
            .collect::<Vec<_>>();
        highlights.sort_unstable();
        service.shutdown_template_session();
        let items = usage_items(locations, &source, Some(root));
        let line = source_text.lines().nth(1).unwrap();
        let mut expected_highlights = vec![Position::new(0, 5)];
        expected_highlights.extend(line.match_indices("target").map(
            |(offset, _)| {
                Position::new(1, line[..offset].encode_utf16().count() as u32)
            },
        ));
        assert_eq!(highlights, expected_highlights);
        let mut expected = line
            .match_indices("target")
            .map(|(offset, _)| {
                format!(
                    "source.dart:2:{}",
                    line[..offset].encode_utf16().count() + 1
                )
            })
            .collect::<Vec<_>>();
        expected.push("consumer.dart:2:15".into());
        assert_eq!(
            items
                .iter()
                .map(|item| &item.filter_text)
                .collect::<Vec<_>>(),
            expected.iter().collect::<Vec<_>>()
        );
    }
}

fn usage_items(
    locations: Vec<Location>,
    source: &Path,
    workspace: Option<&Path>,
) -> Vector<PaletteItem> {
    let mut positions = locations
        .into_iter()
        .filter_map(|location| {
            let path = location.uri.to_file_path().ok()?;
            Some((path, location.range.start))
        })
        .collect::<Vec<_>>();
    positions.sort_unstable_by(|(a_path, a_pos), (b_path, b_pos)| {
        (a_path != source, a_path, a_pos).cmp(&(b_path != source, b_path, b_pos))
    });
    positions.dedup();
    positions
        .into_iter()
        .map(|(path, position)| {
            let relative = workspace
                .and_then(|root| path.strip_prefix(root).ok())
                .unwrap_or(&path);
            let filter_text = format!(
                "{}:{}:{}",
                relative.display(),
                position.line.saturating_add(1),
                position.character.saturating_add(1),
            );
            PaletteItem {
                content: PaletteItemContent::SourceLocation {
                    location: EditorLocation {
                        path,
                        position: Some(EditorPosition::Position(position)),
                        scroll_offset: None,
                        ignore_unconfirmed: false,
                        same_editor_tab: false,
                    },
                },
                filter_text,
                score: 0,
                indices: Vec::new(),
            }
        })
        .collect()
}
