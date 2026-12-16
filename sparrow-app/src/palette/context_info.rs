use std::path::Path;

use floem::{
    ext_event::create_ext_action,
    reactive::{SignalGet, SignalUpdate, SignalWith, batch},
};
use sparrow_core::rope_text_pos::RopeTextPosition;

use super::{
    PaletteData, PaletteStatus,
    item::{PaletteItem, PaletteItemContent},
    kind::PaletteKind,
};
use crate::{
    editor::location::{EditorLocation, EditorPosition},
    outline::{DeclarationContext, OutlineSource, dart_outline_path},
};

impl PaletteData {
    pub(super) fn get_context_info(&self) {
        self.items.set(im::Vector::new());
        self.filtered_items.set(im::Vector::new());
        self.source_message
            .set("Open a Dart file to view its context.".into());
        let active_editor = self.main_split.active_editor;
        let Some(editor) = active_editor.get_untracked() else {
            return;
        };
        let doc = editor.doc();
        let Some(path) = dart_outline_path(&doc) else {
            return;
        };
        let offset = editor.cursor().with_untracked(|cursor| cursor.offset());
        let position = doc
            .buffer
            .with_untracked(|buffer| buffer.offset_to_position(offset));
        if let Some(context) = self.outline.context(&doc, position) {
            self.set_context_items(&path, context);
            return;
        }
        let lsp = &self.common.dart_lsp;
        if !lsp.is_available() {
            self.source_message.set(lsp.unavailable_reason());
            return;
        }
        self.source_message
            .set("Finding enclosing declarations…".into());
        let palette = self.clone();
        let run = self.run_id.get_untracked();
        let editor_id = editor.id();
        let source = OutlineSource::new(&doc);
        let requested_path = path.clone();
        let send = create_ext_action(self.common.scope, move |symbols| {
            if palette.status.get_untracked() == PaletteStatus::Inactive
                || palette.kind.get_untracked() != PaletteKind::ContextInfo
                || palette.run_id.get_untracked() != run
            {
                return;
            }
            if !active_editor.get_untracked().is_some_and(|editor| {
                editor.id() == editor_id
                    && OutlineSource::new(&editor.doc()) == source
                    && editor.cursor().with_untracked(|cursor| cursor.offset())
                        == offset
            }) {
                palette.source_message.set(
                    "The source changed. Reopen Context Info to refresh.".into(),
                );
                return;
            }
            let context =
                palette.outline.context(&doc, position).unwrap_or_else(|| {
                    palette.outline.apply_update(&doc, source, symbols);
                    palette.outline.context(&doc, position).unwrap_or_default()
                });
            palette.set_context_items(&requested_path, context);
        });
        lsp.document_symbols(&path, send);
    }

    fn set_context_items(&self, path: &Path, context: Vec<DeclarationContext>) {
        let message = if context.is_empty() {
            "No enclosing declaration at the caret."
        } else {
            "No matching declarations"
        };
        let items = context
            .into_iter()
            .map(|declaration| PaletteItem {
                content: PaletteItemContent::SourceLocation {
                    location: EditorLocation {
                        path: path.to_path_buf(),
                        position: Some(EditorPosition::Position(
                            declaration.position,
                        )),
                        scroll_offset: None,
                        ignore_unconfirmed: false,
                        same_editor_tab: false,
                    },
                },
                filter_text: format!(
                    "{}  ·  Line {}",
                    declaration.name.replace(['\n', '\r'], " "),
                    declaration.position.line.saturating_add(1),
                ),
                score: 0,
                indices: Vec::new(),
            })
            .collect();
        batch(|| {
            self.source_message.set(message.into());
            self.items.set(items);
        });
    }
}
