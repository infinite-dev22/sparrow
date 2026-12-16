use crate::widgets::popup_menu::show_context_menu;
use crate::widgets::popup_menu::{Menu, MenuItem};
use floem::{
    action::{TimerToken, exec_after},
    ext_event::create_ext_action,
    keyboard::Modifiers,
    kurbo::{Point, Rect, Vec2},
    pointer::{MouseButton, PointerInputEvent, PointerMoveEvent},
    prelude::SignalTrack,
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, batch,
        use_context,
    },
    views::editor::{
        Editor,
        command::CommandExecuted,
        id::EditorId,
        movement,
        text::Document,
        view::{
            DiffSection, DiffSectionKind, LineInfo, ScreenLines, ScreenLinesBase,
        },
        visual_line::{ConfigId, Lines, TextLayoutProvider, VLine, VLineInfo},
    },
};
use itertools::Itertools;
use lapce_xi_rope::{Rope, RopeDelta, Transformer};
use lsp_types::{
    CompletionItem, CompletionTextEdit, GotoDefinitionResponse, HoverContents,
    InlayHint, InlayHintLabel, InlineCompletionTriggerKind, Location, MarkedString,
    MarkupKind, TextEdit,
};
use nucleo::Utf32Str;
use serde::{Deserialize, Serialize};
use sparrow_core::{
    buffer::{
        InvalLines,
        diff::DiffLines,
        rope_text::{RopeText, RopeTextVal},
    },
    command::{
        EditCommand, FocusCommand, MotionModeCommand, MultiSelectionCommand,
        ScrollCommand,
    },
    cursor::{Cursor, CursorMode},
    editor::EditType,
    mode::{Mode, MotionMode},
    rope_text_pos::RopeTextPosition,
    selection::{InsertDrift, SelRegion, Selection},
};
use sparrow_rpc::{
    buffer::BufferId, file_line::FileLine, plugin::PluginId, proxy::ProxyResponse,
};
use std::path::PathBuf;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    str::FromStr,
    sync::Arc,
    time::Duration,
};
use view::StickyHeaderInfo;

use self::{
    diff::DiffInfo,
    location::{EditorLocation, EditorPosition},
};
use crate::{
    command::{
        CommandKind, InternalCommand, SparrowCommand, SparrowWorkbenchCommand,
    },
    completion::CompletionStatus,
    config::SparrowConfig,
    db::SparrowDb,
    doc::{Doc, DocContent, DocumentHighlight},
    editor_tab::EditorTabChild,
    id::{DiffEditorId, EditorTabId},
    inline_completion::{InlineCompletionItem, InlineCompletionStatus},
    keypress::{KeyPressFocus, condition::Condition},
    lsp::path_from_url,
    main_split::{Editors, MainSplitData, SplitDirection, SplitMoveDirection},
    markdown::{
        MarkdownContent, from_marked_string, from_plaintext, parse_markdown,
    },
    panel::{
        implementation_view::{init_implementation_root, map_to_location},
        kind::PanelKind,
    },
    snippet::Snippet,
    tracing::*,
    window_tab::{CommonData, Focus, WindowTabData},
};

mod block_comment;
mod complete_statement;
mod cyclic_word;
pub mod diff;
mod duplicate;
mod format_selection;
pub mod gutter;
mod join_lines;
mod line_order;
pub mod location;
mod new_line;
mod occurrences;
mod postfix;
pub(crate) mod signature_help;
pub(crate) mod syntax_move;
mod syntax_selection;
pub(crate) mod tab_view;
mod toggle_case;
pub mod view;

#[derive(Clone, Copy, Debug)]
pub enum InlineFindDirection {
    Left,
    Right,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct EditorInfo {
    pub content: DocContent,
    pub unsaved: Option<String>,
    pub offset: usize,
    pub scroll_offset: (f64, f64),
    pub confirmed: Option<bool>,
}

impl EditorInfo {
    pub fn to_data(
        &self,
        data: MainSplitData,
        editor_tab_id: EditorTabId,
    ) -> EditorId {
        let editors = &data.editors;
        let common = data.common.clone();
        match &self.content {
            DocContent::File { path, .. } => {
                let (doc, new_doc) =
                    data.get_doc(path.clone(), self.unsaved.clone());
                let editor = editors.make_from_doc(
                    data.scope,
                    doc,
                    Some(editor_tab_id),
                    None,
                    self.confirmed
                        .map(|confirmed| data.scope.create_rw_signal(confirmed)),
                    common,
                );
                editor.go_to_location(
                    EditorLocation {
                        path: path.clone(),
                        position: Some(EditorPosition::Offset(self.offset)),
                        scroll_offset: Some(Vec2::new(
                            self.scroll_offset.0,
                            self.scroll_offset.1,
                        )),
                        ignore_unconfirmed: false,
                        same_editor_tab: false,
                    },
                    new_doc,
                    None,
                );

                editor.id()
            }
            DocContent::Local => editors.new_local(data.scope, common),
            DocContent::History(_) => editors.new_local(data.scope, common),
            DocContent::Scratch { name, .. } => {
                let doc = data
                    .scratch_docs
                    .try_update(|scratch_docs| {
                        if let Some(doc) = scratch_docs.get(name) {
                            return doc.clone();
                        }
                        let content = DocContent::Scratch {
                            id: BufferId::next(),
                            name: name.to_string(),
                        };
                        let doc = Doc::new_content(
                            data.scope,
                            content,
                            data.editors,
                            data.common.clone(),
                        );
                        let doc = Rc::new(doc);
                        if let Some(unsaved) = &self.unsaved {
                            doc.reload(Rope::from(unsaved), false);
                        }
                        scratch_docs.insert(name.to_string(), doc.clone());
                        doc
                    })
                    .unwrap();

                editors.new_from_doc(
                    data.scope,
                    doc,
                    Some(editor_tab_id),
                    None,
                    None,
                    common,
                )
            }
        }
    }
}

#[derive(Clone)]
pub enum EditorViewKind {
    Normal,
    Diff(DiffInfo),
}

impl EditorViewKind {
    pub fn is_normal(&self) -> bool {
        matches!(self, EditorViewKind::Normal)
    }
}

#[derive(Clone)]
pub struct OnScreenFind {
    pub active: bool,
    pub pattern: String,
    pub regions: Vec<SelRegion>,
}

fn identifier_at(text: &Rope, offset: usize) -> SelRegion {
    use crate::dart::is_identifier_continue;

    let mut start = offset;
    let mut end = start;
    let mut pos = lapce_xi_rope::Cursor::new(text, start);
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

pub type SnippetIndex = Vec<(usize, (usize, usize))>;

/// Shares data between cloned instances as long as the signals aren't swapped out.
#[derive(Clone, Debug)]
pub struct EditorData {
    pub scope: Scope,
    pub editor_tab_id: RwSignal<Option<EditorTabId>>,
    pub diff_editor_id: RwSignal<Option<(EditorTabId, DiffEditorId)>>,
    pub confirmed: RwSignal<bool>,
    pub snippet: RwSignal<Option<SnippetIndex>>,
    word_cycle: RwSignal<Option<cyclic_word::Session>>,
    syntax_selection: RwSignal<syntax_selection::SelectionHistory>,
    pub inline_find: RwSignal<Option<InlineFindDirection>>,
    pub on_screen_find: RwSignal<OnScreenFind>,
    pub last_inline_find: RwSignal<Option<(InlineFindDirection, String)>>,
    pub find_focus: RwSignal<bool>,
    pub editor: Rc<Editor>,
    pub kind: RwSignal<EditorViewKind>,
    pub sticky_header_height: RwSignal<f64>,
    pub common: Rc<CommonData>,
    pub sticky_header_info: RwSignal<StickyHeaderInfo>,
}

impl PartialEq for EditorData {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl EditorData {
    fn new(
        cx: Scope,
        editor: Editor,
        editor_tab_id: Option<EditorTabId>,
        diff_editor_id: Option<(EditorTabId, DiffEditorId)>,
        confirmed: Option<RwSignal<bool>>,
        common: Rc<CommonData>,
    ) -> Self {
        let cx = cx.create_child();

        let confirmed = confirmed.unwrap_or_else(|| cx.create_rw_signal(false));
        EditorData {
            scope: cx,
            editor_tab_id: cx.create_rw_signal(editor_tab_id),
            diff_editor_id: cx.create_rw_signal(diff_editor_id),
            confirmed,
            snippet: cx.create_rw_signal(None),
            word_cycle: cx.create_rw_signal(None),
            syntax_selection: cx.create_rw_signal(Default::default()),
            inline_find: cx.create_rw_signal(None),
            on_screen_find: cx.create_rw_signal(OnScreenFind {
                active: false,
                pattern: "".to_string(),
                regions: Vec::new(),
            }),
            last_inline_find: cx.create_rw_signal(None),
            find_focus: cx.create_rw_signal(false),
            editor: Rc::new(editor),
            kind: cx.create_rw_signal(EditorViewKind::Normal),
            sticky_header_height: cx.create_rw_signal(0.0),
            common,
            sticky_header_info: cx.create_rw_signal(StickyHeaderInfo::default()),
        }
    }

    /// Create a new local editor.
    ///
    /// You should prefer calling [`Editors::make_local`] / [`Editors::new_local`] instead to
    /// register the editor.
    pub fn new_local(cx: Scope, editors: Editors, common: Rc<CommonData>) -> Self {
        Self::new_local_id(cx, EditorId::next(), editors, common)
    }

    /// Create a new local editor with the given id.
    ///
    /// You should prefer calling [`Editors::make_local`] / [`Editors::new_local`] instead to
    /// register the editor.
    pub fn new_local_id(
        cx: Scope,
        editor_id: EditorId,
        editors: Editors,
        common: Rc<CommonData>,
    ) -> Self {
        let cx = cx.create_child();
        let doc = Rc::new(Doc::new_local(cx, editors, common.clone()));
        let editor = doc.create_editor(cx, editor_id, true);
        Self::new(cx, editor, None, None, None, common)
    }

    /// Create a new editor with a specific doc.
    ///
    /// You should prefer calling [`Editors::new_editor_doc`] / [`Editors::make_from_doc`] instead.
    pub fn new_doc(
        cx: Scope,
        doc: Rc<Doc>,
        editor_tab_id: Option<EditorTabId>,
        diff_editor_id: Option<(EditorTabId, DiffEditorId)>,
        confirmed: Option<RwSignal<bool>>,
        common: Rc<CommonData>,
    ) -> Self {
        let editor = doc.create_editor(cx, EditorId::next(), false);
        Self::new(cx, editor, editor_tab_id, diff_editor_id, confirmed, common)
    }

    /// Swap out the document this editor is for
    pub fn update_doc(&self, doc: Rc<Doc>) {
        let style = doc.styling();
        self.editor.update_doc(doc, Some(style));
    }

    /// Create a new editor using the same underlying [`Doc`]
    pub fn copy(
        &self,
        cx: Scope,
        editor_tab_id: Option<EditorTabId>,
        diff_editor_id: Option<(EditorTabId, DiffEditorId)>,
        confirmed: Option<RwSignal<bool>>,
    ) -> Self {
        let cx = cx.create_child();

        let confirmed = confirmed.unwrap_or_else(|| cx.create_rw_signal(true));

        let editor = Self::new_doc(
            cx,
            self.doc(),
            editor_tab_id,
            diff_editor_id,
            Some(confirmed),
            self.common.clone(),
        );
        editor.editor.cursor.set(self.editor.cursor.get_untracked());
        editor
            .editor
            .viewport
            .set(self.editor.viewport.get_untracked());
        editor.editor.scroll_to.set(Some(
            self.editor.viewport.get_untracked().origin().to_vec2(),
        ));
        editor
            .editor
            .last_movement
            .set(self.editor.last_movement.get_untracked());

        editor
    }

    pub fn id(&self) -> EditorId {
        self.editor.id()
    }

    pub fn editor_info(&self) -> EditorInfo {
        let offset = self.cursor().get_untracked().offset();
        let scroll_offset = self.viewport().get_untracked().origin();
        let doc = self.doc();
        let is_pristine = doc.is_pristine();
        let unsaved = if is_pristine {
            None
        } else {
            Some(doc.buffer.with_untracked(|b| b.to_string()))
        };
        EditorInfo {
            content: self.doc().content.get_untracked(),
            unsaved,
            offset,
            scroll_offset: (scroll_offset.x, scroll_offset.y),
            confirmed: Some(self.confirmed.get_untracked()),
        }
    }

    pub fn cursor(&self) -> RwSignal<Cursor> {
        self.editor.cursor
    }

    pub fn viewport(&self) -> RwSignal<Rect> {
        self.editor.viewport
    }

    pub fn window_origin(&self) -> RwSignal<Point> {
        self.editor.window_origin
    }

    pub fn scroll_delta(&self) -> RwSignal<Vec2> {
        self.editor.scroll_delta
    }

    pub fn scroll_to(&self) -> RwSignal<Option<Vec2>> {
        self.editor.scroll_to
    }

    pub fn active(&self) -> RwSignal<bool> {
        self.editor.active
    }

    /// Get the line information for lines on the screen.
    pub fn screen_lines(&self) -> RwSignal<ScreenLines> {
        self.editor.screen_lines
    }

    pub fn doc(&self) -> Rc<Doc> {
        let doc = self.editor.doc();
        let Ok(doc) = (doc as Rc<dyn ::std::any::Any>).downcast() else {
            panic!("doc is not Rc<Doc>");
        };

        doc
    }

    /// The signal for the editor's document.
    pub fn doc_signal(&self) -> DocSignal {
        DocSignal {
            inner: self.editor.doc_signal(),
        }
    }

    pub fn text(&self) -> Rope {
        self.editor.text()
    }

    pub fn rope_text(&self) -> RopeTextVal {
        self.editor.rope_text()
    }

    fn apply_selection_edits(
        &self,
        mut cursor: Cursor,
        edits: &[(impl AsRef<Selection>, &str)],
        cursor_after: impl FnOnce(&CursorMode, &RopeDelta) -> CursorMode,
    ) {
        let doc = self.doc();
        batch(|| {
            let Some(delta) = doc.do_raw_edit(edits, EditType::Other) else {
                return;
            };
            let before = cursor.mode.clone();
            cursor.mode = cursor_after(&before, &delta.1);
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
        })
    }

    fn run_dart_line_command(&self, cmd: &EditCommand) -> bool {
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
        if *cmd == EditCommand::JoinLines {
            self.join_dart_lines(&doc);
            return true;
        }
        self.start_dart_line(&doc, *cmd == EditCommand::NewLineAbove)
    }

    fn run_edit_command(&self, cmd: &EditCommand) -> CommandExecuted {
        if matches!(
            cmd,
            EditCommand::JoinLines
                | EditCommand::NewLineBelow
                | EditCommand::NewLineAbove
        ) && self.run_dart_line_command(cmd)
        {
            return CommandExecuted::Yes;
        }
        if *cmd == EditCommand::InsertTab && self.expand_dart_postfix() {
            return CommandExecuted::Yes;
        }
        if matches!(cmd, EditCommand::Undo | EditCommand::Redo)
            && crate::workspace_undo::replay(self, *cmd == EditCommand::Redo)
        {
            return CommandExecuted::Yes;
        }
        self.edit_with_paste(cmd, None)
    }

    pub(crate) fn paste_from_history(&self, text: &str) {
        let doc = self.doc();
        if !doc.loaded()
            || self.editor.read_only.get_untracked()
            || doc
                .content
                .with_untracked(|content| content.read_only() || content.is_local())
        {
            return;
        }
        self.edit_with_paste(&EditCommand::ClipboardPaste, Some(text));
    }

    fn edit_with_paste(
        &self,
        cmd: &EditCommand,
        paste: Option<&str>,
    ) -> CommandExecuted {
        let doc = self.doc();
        let text = self.editor.rope_text();
        let is_local = doc.content.with_untracked(|content| content.is_local());
        let modal = self.editor.es.with_untracked(|s| s.modal()) && !is_local;
        let smart_tab = self
            .common
            .config
            .with_untracked(|config| config.editor.smart_tab);
        let doc_before_edit = text.text().clone();
        let mut cursor = self.editor.cursor.get_untracked();
        let mut register = self.common.register.get_untracked();

        let yank_data =
            if let sparrow_core::cursor::CursorMode::Visual { .. } = &cursor.mode {
                Some(cursor.yank(&text))
            } else {
                None
            };

        let deltas = batch(|| {
            doc.edit_with_paste(
                &mut cursor,
                cmd,
                modal,
                &mut register,
                smart_tab,
                paste,
            )
        });

        if !deltas.is_empty()
            && let Some(data) = yank_data
        {
            register.add_delete(data);
        }

        self.editor.cursor.set(cursor);
        self.editor.register.set(register);

        if show_completion(cmd, &doc_before_edit, &deltas) {
            self.update_completion(false);
        } else {
            self.cancel_completion();
        }

        if *cmd == EditCommand::InsertNewLine {
            // Cancel so that there's no flickering
            self.cancel_inline_completion();
            self.update_inline_completion(InlineCompletionTriggerKind::Automatic);
            self.quit_on_screen_find();
        } else if show_inline_completion(cmd) {
            self.update_inline_completion(InlineCompletionTriggerKind::Automatic);
        } else {
            self.cancel_inline_completion();
        }

        self.apply_deltas(&deltas);
        if let EditCommand::NormalMode = cmd {
            self.snippet.set(None);
            self.quit_on_screen_find();
        }

        CommandExecuted::Yes
    }

    fn run_motion_mode_command(
        &self,
        cmd: &MotionModeCommand,
        count: Option<usize>,
    ) -> CommandExecuted {
        let count = count.unwrap_or(1);
        let motion_mode = match cmd {
            MotionModeCommand::MotionModeDelete => MotionMode::Delete { count },
            MotionModeCommand::MotionModeIndent => MotionMode::Indent,
            MotionModeCommand::MotionModeOutdent => MotionMode::Outdent,
            MotionModeCommand::MotionModeYank => MotionMode::Yank { count },
        };
        let mut cursor = self.editor.cursor.get_untracked();
        let mut register = self.common.register.get_untracked();

        movement::do_motion_mode(
            &self.editor,
            &*self.doc(),
            &mut cursor,
            motion_mode,
            &mut register,
        );

        self.editor.cursor.set(cursor);
        self.common.register.set(register);

        CommandExecuted::Yes
    }

    fn run_multi_selection_command(
        &self,
        cmd: &MultiSelectionCommand,
    ) -> CommandExecuted {
        let mut cursor = self.editor.cursor.get_untracked();
        match cmd {
            MultiSelectionCommand::SelectAllCurrent
            | MultiSelectionCommand::SelectNextCurrent
            | MultiSelectionCommand::SelectSkipCurrent => {
                let config = self.common.config.get_untracked();
                occurrences::select(
                    &self.text(),
                    &mut cursor,
                    cmd,
                    config.editor.multicursor_case_sensitive,
                    config.editor.multicursor_whole_words,
                );
            }
            _ => movement::do_multi_selection(&self.editor, &mut cursor, cmd),
        };

        self.editor.cursor.set(cursor);
        // self.cancel_signature();
        self.cancel_completion();
        self.cancel_inline_completion();
        CommandExecuted::Yes
    }

    fn run_move_command(
        &self,
        movement: &sparrow_core::movement::Movement,
        count: Option<usize>,
        mods: Modifiers,
    ) -> CommandExecuted {
        self.common.hover.active.set(false);
        if movement.is_jump()
            && movement != &self.editor.last_movement.get_untracked()
        {
            let path = self
                .doc()
                .content
                .with_untracked(|content| content.path().cloned());
            if let Some(path) = path {
                let offset = self.cursor().with_untracked(|c| c.offset());
                let scroll_offset =
                    self.viewport().get_untracked().origin().to_vec2();
                self.common.internal_command.send(
                    InternalCommand::SaveJumpLocation {
                        path,
                        offset,
                        scroll_offset,
                    },
                );
            }
        }
        self.editor.last_movement.set(movement.clone());

        let mut cursor = self.cursor().get_untracked();
        self.common.register.update(|register| {
            movement::move_cursor(
                &self.editor,
                &*self.doc(),
                &mut cursor,
                movement,
                count.unwrap_or(1),
                mods.shift(),
                register,
            )
        });

        self.editor.cursor.set(cursor);
        self.cancel_signature_help();

        if self.snippet.with_untracked(|s| s.is_some()) {
            self.snippet.update(|snippet| {
                let offset = self.editor.cursor.get_untracked().offset();
                let mut within_region = false;
                for (_, (start, end)) in snippet.as_mut().unwrap() {
                    if offset >= *start && offset <= *end {
                        within_region = true;
                        break;
                    }
                }
                if !within_region {
                    *snippet = None;
                }
            })
        }
        self.cancel_completion();
        CommandExecuted::Yes
    }

    pub fn run_scroll_command(
        &self,
        cmd: &ScrollCommand,
        count: Option<usize>,
        mods: Modifiers,
    ) -> CommandExecuted {
        let prev_completion_index = self
            .common
            .completion
            .with_untracked(|c| c.active.get_untracked());

        match cmd {
            ScrollCommand::PageUp => {
                self.editor.page_move(false, mods);
            }
            ScrollCommand::PageDown => {
                self.editor.page_move(true, mods);
            }
            ScrollCommand::ScrollUp => {
                self.scroll(false, count.unwrap_or(1), mods);
            }
            ScrollCommand::ScrollDown => {
                self.scroll(true, count.unwrap_or(1), mods);
            }
            ScrollCommand::CenterOfWindow => self.editor.center_window(),
            ScrollCommand::TopOfWindow => {
                let line_height = f64::from(self.editor.line_height(0)).max(1.0);
                let sticky_lines = (self.sticky_header_height.get_untracked()
                    / line_height)
                    .ceil() as usize;
                self.editor.top_of_window(sticky_lines);
            }
            ScrollCommand::BottomOfWindow => self.editor.bottom_of_window(0),
        }

        let current_completion_index = self
            .common
            .completion
            .with_untracked(|c| c.active.get_untracked());

        if prev_completion_index != current_completion_index {
            self.common.completion.with_untracked(|c| {
                let cursor_offset = self.cursor().with_untracked(|c| c.offset());
                c.update_document_completion(self, cursor_offset);
            });
        }

        CommandExecuted::Yes
    }

    pub fn run_focus_command(
        &self,
        cmd: &FocusCommand,
        _count: Option<usize>,
        mods: Modifiers,
    ) -> CommandExecuted {
        // TODO(minor): Evaluate whether we should split this into subenums,
        // such as actions specific to the actual editor pane, movement, and list movement.
        let prev_completion_index = self
            .common
            .completion
            .with_untracked(|c| c.active.get_untracked());

        match cmd {
            FocusCommand::ModalClose => {
                self.cancel_completion();
                self.cancel_signature_help();
            }
            FocusCommand::SplitVertical => {
                if let Some(editor_tab_id) =
                    self.editor_tab_id.read_only().get_untracked()
                {
                    self.common.internal_command.send(InternalCommand::Split {
                        direction: SplitDirection::Vertical,
                        editor_tab_id,
                    });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common.internal_command.send(InternalCommand::Split {
                        direction: SplitDirection::Vertical,
                        editor_tab_id,
                    });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitHorizontal => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common.internal_command.send(InternalCommand::Split {
                        direction: SplitDirection::Horizontal,
                        editor_tab_id,
                    });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common.internal_command.send(InternalCommand::Split {
                        direction: SplitDirection::Horizontal,
                        editor_tab_id,
                    });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitRight => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Right,
                            editor_tab_id,
                        });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Right,
                            editor_tab_id,
                        });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitLeft => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Left,
                            editor_tab_id,
                        });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Left,
                            editor_tab_id,
                        });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitUp => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Up,
                            editor_tab_id,
                        });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Up,
                            editor_tab_id,
                        });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitDown => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Down,
                            editor_tab_id,
                        });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitMove {
                            direction: SplitMoveDirection::Down,
                            editor_tab_id,
                        });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitExchange => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitExchange { editor_tab_id });
                } else if let Some((editor_tab_id, _)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common
                        .internal_command
                        .send(InternalCommand::SplitExchange { editor_tab_id });
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::SplitClose => {
                if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
                    self.common.internal_command.send(
                        InternalCommand::EditorTabChildClose {
                            editor_tab_id,
                            child: EditorTabChild::Editor(self.id()),
                        },
                    );
                } else if let Some((editor_tab_id, diff_editor_id)) =
                    self.diff_editor_id.get_untracked()
                {
                    self.common.internal_command.send(
                        InternalCommand::EditorTabChildClose {
                            editor_tab_id,
                            child: EditorTabChild::DiffEditor(diff_editor_id),
                        },
                    );
                } else {
                    return CommandExecuted::No;
                }
            }
            FocusCommand::ListNext => {
                self.common.completion.update(|c| {
                    c.next();
                });
            }
            FocusCommand::ListPrevious => {
                self.common.completion.update(|c| {
                    c.previous();
                });
            }
            FocusCommand::ListNextPage => {
                self.common.completion.update(|c| {
                    c.next_page();
                });
            }
            FocusCommand::ListPreviousPage => {
                self.common.completion.update(|c| {
                    c.previous_page();
                });
            }
            FocusCommand::ListSelect => {
                self.select_completion();
                self.cancel_inline_completion();
            }
            FocusCommand::JumpToNextSnippetPlaceholder => self.jump_snippet(true),
            FocusCommand::JumpToPrevSnippetPlaceholder => self.jump_snippet(false),
            FocusCommand::GotoDefinition => {
                self.go_to_definition();
            }
            FocusCommand::GotoTypeDefinition => {
                self.common.internal_command.send(
                    InternalCommand::GoToTypeDefinition {
                        editor_id: self.id(),
                    },
                );
            }
            FocusCommand::ShowCodeActions => {
                self.show_code_actions(false);
            }
            FocusCommand::SearchWholeWordForward => {
                self.search_whole_word_forward(mods);
            }
            FocusCommand::SearchForward => {
                self.search_forward(mods);
            }
            FocusCommand::SearchBackward => {
                self.search_backward(mods);
            }
            FocusCommand::Save => {
                self.save(true, || {});
            }
            FocusCommand::SaveWithoutFormatting => {
                self.save(false, || {});
            }
            FocusCommand::FormatDocument => {
                self.format();
            }
            FocusCommand::InlineFindLeft => {
                self.inline_find.set(Some(InlineFindDirection::Left));
            }
            FocusCommand::InlineFindRight => {
                self.inline_find.set(Some(InlineFindDirection::Right));
            }
            FocusCommand::OnScreenFind => {
                self.on_screen_find.update(|find| {
                    find.active = true;
                    find.pattern.clear();
                    find.regions.clear();
                });
            }
            FocusCommand::RepeatLastInlineFind => {
                if let Some((direction, c)) = self.last_inline_find.get_untracked() {
                    self.inline_find(direction, &c);
                }
            }
            FocusCommand::SelectNextSyntaxItem => self.select_syntax(true),
            FocusCommand::SelectPreviousSyntaxItem => self.select_syntax(false),
            FocusCommand::Rename => {
                self.rename();
            }
            FocusCommand::ClearSearch => {
                self.clear_search();
            }
            FocusCommand::Search => {
                self.search();
            }
            FocusCommand::FocusFindEditor => {
                self.common.find.replace_focus.set(false);
            }
            FocusCommand::FocusReplaceEditor => {
                if self.common.find.replace_active.get_untracked() {
                    self.common.find.replace_focus.set(true);
                }
            }
            FocusCommand::InlineCompletionSelect => {
                self.select_inline_completion();
            }
            FocusCommand::InlineCompletionNext => {
                self.next_inline_completion();
            }
            FocusCommand::InlineCompletionPrevious => {
                self.previous_inline_completion();
            }
            FocusCommand::InlineCompletionCancel => {
                self.cancel_inline_completion();
            }
            FocusCommand::InlineCompletionInvoke => {
                self.update_inline_completion(InlineCompletionTriggerKind::Invoked);
            }
            FocusCommand::ShowHover => {
                let start_offset = self.doc().buffer.with_untracked(|b| {
                    b.prev_code_boundary(self.cursor().get_untracked().offset())
                });
                self.update_hover(start_offset);
            }
            _ => {}
        }

        let current_completion_index = self
            .common
            .completion
            .with_untracked(|c| c.active.get_untracked());

        if prev_completion_index != current_completion_index {
            self.common.completion.with_untracked(|c| {
                let cursor_offset = self.cursor().with_untracked(|c| c.offset());
                c.update_document_completion(self, cursor_offset);
            });
        }

        CommandExecuted::Yes
    }

    /// Jump to the next/previous column on the line which matches the given text
    fn inline_find(&self, direction: InlineFindDirection, c: &str) {
        let offset = self.cursor().with_untracked(|c| c.offset());
        let doc = self.doc();
        let (line_content, line_start_offset) =
            doc.buffer.with_untracked(|buffer| {
                let line = buffer.line_of_offset(offset);
                let line_content = buffer.line_content(line);
                let line_start_offset = buffer.offset_of_line(line);
                (line_content.to_string(), line_start_offset)
            });
        let index = offset - line_start_offset;
        if let Some(new_index) = match direction {
            InlineFindDirection::Left => line_content[..index].rfind(c),
            InlineFindDirection::Right => {
                if index + 1 >= line_content.len() {
                    None
                } else {
                    let index = index
                        + doc.buffer.with_untracked(|buffer| {
                            buffer.next_grapheme_offset(
                                offset,
                                1,
                                buffer.offset_line_end(offset, false),
                            )
                        })
                        - offset;
                    line_content[index..].find(c).map(|i| i + index)
                }
            }
        } {
            self.run_move_command(
                &sparrow_core::movement::Movement::Offset(
                    new_index + line_start_offset,
                ),
                None,
                Modifiers::empty(),
            );
        }
    }

    fn quit_on_screen_find(&self) {
        if self.on_screen_find.with_untracked(|s| s.active) {
            self.on_screen_find.update(|f| {
                f.active = false;
                f.pattern.clear();
                f.regions.clear();
            })
        }
    }

    fn on_screen_find(&self, pattern: &str) -> Vec<SelRegion> {
        let screen_lines = self.screen_lines().get_untracked();
        let lines: HashSet<usize> =
            screen_lines.lines.iter().map(|l| l.line).collect();

        let mut matcher = nucleo::Matcher::new(nucleo::Config::DEFAULT);
        let pattern = nucleo::pattern::Pattern::parse(
            pattern,
            nucleo::pattern::CaseMatching::Ignore,
            nucleo::pattern::Normalization::Smart,
        );
        let mut indices = Vec::new();
        let mut filter_text_buf = Vec::new();
        let mut items = Vec::new();

        let buffer = self.doc().buffer;

        for line in lines {
            filter_text_buf.clear();
            indices.clear();

            buffer.with_untracked(|buffer| {
                let start = buffer.offset_of_line(line);
                let end = buffer.offset_of_line(line + 1);
                let text = buffer.text().slice_to_cow(start..end);
                let filter_text = Utf32Str::new(&text, &mut filter_text_buf);

                if let Some(score) =
                    pattern.indices(filter_text, &mut matcher, &mut indices)
                {
                    indices.sort();
                    let left =
                        start + indices.first().copied().unwrap_or(0) as usize;
                    let right =
                        start + indices.last().copied().unwrap_or(0) as usize + 1;
                    let right = if right == left { left + 1 } else { right };
                    items.push((score, left, right));
                }
            });
        }

        items.sort_by_key(|(score, _, _)| -(*score as i64));
        if let Some((_, offset, _)) = items.first().copied() {
            self.run_move_command(
                &sparrow_core::movement::Movement::Offset(offset),
                None,
                Modifiers::empty(),
            );
        }

        items
            .into_iter()
            .map(|(_, start, end)| SelRegion::new(start, end, None))
            .collect()
    }

    fn go_to_definition(&self) {
        let doc = self.doc();
        let path = match if doc.loaded() {
            doc.content.with_untracked(|c| c.path().cloned())
        } else {
            None
        } {
            Some(path) => path,
            None => return,
        };

        let offset = self.cursor().with_untracked(|c| c.offset());
        let (start_position, position) = doc.buffer.with_untracked(|buffer| {
            let start_offset = buffer.prev_code_boundary(offset);
            let start_position = buffer.offset_to_position(start_offset);
            let position = buffer.offset_to_position(offset);
            (start_position, position)
        });

        // ── Dart fast path ─────────────────────────────────────────
        if crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available() {
            use floem::ext_event::create_ext_action;

            let internal_command = self.common.internal_command;
            let cursor = self.cursor().read_only();
            let trigger = create_ext_action(
                self.scope,
                move |locations: Vec<lsp_types::Location>| {
                    // Race guard: user may have moved the cursor while the
                    // request was in flight.
                    let current_offset = cursor.with_untracked(|c| c.offset());
                    if current_offset != offset {
                        return;
                    }
                    if locations.is_empty() {
                        return;
                    }
                    if locations.len() == 1 {
                        let loc = &locations[0];
                        internal_command.send(InternalCommand::JumpToLocation {
                            location: EditorLocation {
                                path: path_from_url(&loc.uri),
                                position: Some(EditorPosition::Position(
                                    loc.range.start,
                                )),
                                scroll_offset: None,
                                ignore_unconfirmed: false,
                                same_editor_tab: false,
                            },
                        });
                    } else {
                        internal_command.send(InternalCommand::PaletteReferences {
                            references: locations
                                .into_iter()
                                .map(|l| EditorLocation {
                                    path: path_from_url(&l.uri),
                                    position: Some(EditorPosition::Position(
                                        l.range.start,
                                    )),
                                    scroll_offset: None,
                                    ignore_unconfirmed: false,
                                    same_editor_tab: false,
                                })
                                .collect(),
                        });
                    }
                },
            );
            self.common.dart_lsp.definition(
                &path,
                position.line,
                position.character,
                trigger,
            );
            return;
        }

        enum DefinitionOrReference {
            Location(EditorLocation),
            References(Vec<Location>),
        }

        let internal_command = self.common.internal_command;
        let cursor = self.cursor().read_only();
        let send = create_ext_action(self.scope, move |d| {
            let current_offset = cursor.with_untracked(|c| c.offset());
            if current_offset != offset {
                return;
            }

            match d {
                DefinitionOrReference::Location(location) => {
                    internal_command
                        .send(InternalCommand::JumpToLocation { location });
                }
                DefinitionOrReference::References(locations) => {
                    internal_command.send(InternalCommand::PaletteReferences {
                        references: locations
                            .into_iter()
                            .map(|l| EditorLocation {
                                path: path_from_url(&l.uri),
                                position: Some(EditorPosition::Position(
                                    l.range.start,
                                )),
                                scroll_offset: None,
                                ignore_unconfirmed: false,
                                same_editor_tab: false,
                            })
                            .collect(),
                    });
                }
            }
        });
        let proxy = self.common.proxy.clone();
        self.common.proxy.get_definition(
            offset,
            path.clone(),
            position,
            move |result| {
                if let Ok(ProxyResponse::GetDefinitionResponse {
                    definition, ..
                }) = result
                    && let Some(location) = match definition {
                        GotoDefinitionResponse::Scalar(location) => Some(location),
                        GotoDefinitionResponse::Array(locations) => {
                            if !locations.is_empty() {
                                Some(locations[0].clone())
                            } else {
                                None
                            }
                        }
                        GotoDefinitionResponse::Link(location_links) => {
                            let location_link = location_links[0].clone();
                            Some(Location {
                                uri: location_link.target_uri,
                                range: location_link.target_selection_range,
                            })
                        }
                    }
                {
                    if location.range.start == start_position {
                        proxy.get_references(
                            path.clone(),
                            position,
                            move |result| {
                                if let Ok(ProxyResponse::GetReferencesResponse {
                                    references,
                                }) = result
                                {
                                    if references.is_empty() {
                                        return;
                                    }
                                    if references.len() == 1 {
                                        let location = &references[0];
                                        send(DefinitionOrReference::Location(
                                            EditorLocation {
                                                path: path_from_url(&location.uri),
                                                position: Some(
                                                    EditorPosition::Position(
                                                        location.range.start,
                                                    ),
                                                ),
                                                scroll_offset: None,
                                                ignore_unconfirmed: false,
                                                same_editor_tab: false,
                                            },
                                        ));
                                    } else {
                                        send(DefinitionOrReference::References(
                                            references,
                                        ));
                                    }
                                }
                            },
                        );
                    } else {
                        let path = path_from_url(&location.uri);
                        send(DefinitionOrReference::Location(EditorLocation {
                            path,
                            position: Some(EditorPosition::Position(
                                location.range.start,
                            )),
                            scroll_offset: None,
                            ignore_unconfirmed: false,
                            same_editor_tab: false,
                        }));
                    }
                }
            },
        );
    }

    /// Read `FileLine { path, position, content }` for each location by
    /// reading the source file from disk. Skips files that can't be read
    /// (deleted, permission, etc.).
    fn fetch_file_lines(locations: &[lsp_types::Location]) -> Vec<FileLine> {
        locations
            .iter()
            .filter_map(|loc| {
                let path = path_from_url(&loc.uri);
                let line_idx = loc.range.start.line as usize;
                let content = std::fs::read_to_string(&path)
                    .ok()?
                    .lines()
                    .nth(line_idx)?
                    .to_string();
                Some(FileLine {
                    path,
                    position: loc.range.start,
                    content,
                })
            })
            .collect()
    }

    pub fn find_reference(&self, window_tab_data: WindowTabData) {
        let doc = self.doc();
        let path = match if doc.loaded() {
            doc.content.with_untracked(|c| c.path().cloned())
        } else {
            None
        } {
            Some(path) => path,
            None => return,
        };

        let offset = self.cursor().with_untracked(|c| c.offset());
        let (_start_position, position) = doc.buffer.with_untracked(|buffer| {
            let start_offset = buffer.prev_code_boundary(offset);
            let start_position = buffer.offset_to_position(start_offset);
            let position = buffer.offset_to_position(offset);
            (start_position, position)
        });

        // ── Dart fast path ─────────────────────────────────────────────
        if crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available() {
            let scope = window_tab_data.scope;
            let cursor = self.cursor().read_only();
            let trigger = create_ext_action(self.scope, {
                let window_tab_data = window_tab_data.clone();
                move |locations: Vec<lsp_types::Location>| {
                    let current_offset = cursor.with_untracked(|c| c.offset());
                    if current_offset != offset {
                        return;
                    }
                    if locations.is_empty() {
                        window_tab_data.show_panel(PanelKind::References);
                        return;
                    }
                    let items = Self::fetch_file_lines(&locations);
                    window_tab_data
                        .main_split
                        .references
                        .update(|x| *x = init_implementation_root(items, scope));
                    window_tab_data.show_panel(PanelKind::References);
                }
            });
            self.common.dart_lsp.references(
                &path,
                position.line,
                position.character,
                true,
                trigger,
            );
            return;
        }

        let scope = window_tab_data.scope;
        let update_implementation = create_ext_action(self.scope, {
            let window_tab_data = window_tab_data.clone();
            move |result| {
                if let Ok(ProxyResponse::ReferencesResolveResponse { items }) =
                    result
                {
                    window_tab_data
                        .main_split
                        .references
                        .update(|x| *x = init_implementation_root(items, scope));
                    window_tab_data.show_panel(PanelKind::References);
                }
            }
        });
        let proxy = self.common.proxy.clone();
        self.common.proxy.get_references(
            path,
            position,
            create_ext_action(self.scope, move |result| {
                if let Ok(ProxyResponse::GetReferencesResponse { references }) =
                    result
                {
                    {
                        if !references.is_empty() {
                            proxy.references_resolve(
                                references,
                                update_implementation,
                            );
                        } else {
                            window_tab_data.show_panel(PanelKind::References);
                        }
                    }
                }
            }),
        );
    }

    pub fn go_to_implementation(&self, window_tab_data: WindowTabData) {
        let doc = self.doc();
        let path = match if doc.loaded() {
            doc.content.with_untracked(|c| c.path().cloned())
        } else {
            None
        } {
            Some(path) => path,
            None => return,
        };

        let offset = self.cursor().with_untracked(|c| c.offset());
        let (_start_position, position) = doc.buffer.with_untracked(|buffer| {
            let start_offset = buffer.prev_code_boundary(offset);
            let start_position = buffer.offset_to_position(start_offset);
            let position = buffer.offset_to_position(offset);
            (start_position, position)
        });
        let scope = window_tab_data.scope;
        let update_implementation = create_ext_action(self.scope, {
            let window_tab_data = window_tab_data.clone();
            move |result| {
                if let Ok(ProxyResponse::ReferencesResolveResponse { items }) =
                    result
                {
                    window_tab_data
                        .main_split
                        .implementations
                        .update(|x| *x = init_implementation_root(items, scope));
                    window_tab_data.show_panel(PanelKind::Implementation);
                }
            }
        });
        let proxy = self.common.proxy.clone();
        self.common.proxy.go_to_implementation(
            path,
            position,
            create_ext_action(self.scope, {
                move |result| {
                    if let Ok(ProxyResponse::GotoImplementationResponse {
                        resp,
                        ..
                    }) = result
                    {
                        let locations = map_to_location(resp);
                        if !locations.is_empty() {
                            proxy.references_resolve(
                                locations,
                                update_implementation,
                            );
                        } else {
                            window_tab_data.show_panel(PanelKind::Implementation);
                        }
                    }
                }
            }),
        );
    }

    fn scroll(&self, down: bool, count: usize, mods: Modifiers) {
        self.editor.scroll(
            self.sticky_header_height.get_untracked(),
            down,
            count,
            mods,
        )
    }

    fn select_inline_completion(&self) {
        if self
            .common
            .inline_completion
            .with_untracked(|c| c.status == InlineCompletionStatus::Inactive)
        {
            return;
        }

        let data = self
            .common
            .inline_completion
            .with_untracked(|c| (c.current_item().cloned(), c.start_offset));
        self.cancel_inline_completion();

        let (Some(item), start_offset) = data else {
            return;
        };

        if let Err(err) = item.apply(self, start_offset) {
            tracing::error!("{:?}", err);
        }
    }

    fn next_inline_completion(&self) {
        if self
            .common
            .inline_completion
            .with_untracked(|c| c.status == InlineCompletionStatus::Inactive)
        {
            return;
        }

        self.common.inline_completion.update(|c| {
            c.next();
        });
    }

    fn previous_inline_completion(&self) {
        if self
            .common
            .inline_completion
            .with_untracked(|c| c.status == InlineCompletionStatus::Inactive)
        {
            return;
        }

        self.common.inline_completion.update(|c| {
            c.previous();
        });
    }

    pub fn cancel_inline_completion(&self) {
        if self
            .common
            .inline_completion
            .with_untracked(|c| c.status == InlineCompletionStatus::Inactive)
        {
            return;
        }

        self.common.inline_completion.update(|c| {
            c.cancel();
        });

        self.doc().clear_inline_completion();
    }

    /// Update the current inline completion
    fn update_inline_completion(&self, trigger_kind: InlineCompletionTriggerKind) {
        if self.get_mode() != Mode::Insert {
            self.cancel_inline_completion();
            return;
        }

        let doc = self.doc();
        let path = match if doc.loaded() {
            doc.content.with_untracked(|c| c.path().cloned())
        } else {
            None
        } {
            Some(path) => path,
            None => return,
        };

        let offset = self.cursor().with_untracked(|c| c.offset());
        let line = doc
            .buffer
            .with_untracked(|buffer| buffer.line_of_offset(offset));
        let position = doc
            .buffer
            .with_untracked(|buffer| buffer.offset_to_position(offset));

        let inline_completion = self.common.inline_completion;
        let doc = self.doc();

        // Update the inline completion's text if it's already active to avoid flickering
        let has_relevant = inline_completion.with_untracked(|completion| {
            let c_line = doc.buffer.with_untracked(|buffer| {
                buffer.line_of_offset(completion.start_offset)
            });
            completion.status != InlineCompletionStatus::Inactive
                && line == c_line
                && completion.path == path
        });
        if has_relevant {
            let config = self.common.config.get_untracked();
            inline_completion.update(|completion| {
                completion.update_inline_completion(&config, &doc, offset);
            });
        }

        let path2 = path.clone();
        let send = create_ext_action(
            self.scope,
            move |items: Vec<lsp_types::InlineCompletionItem>| {
                let items = doc.buffer.with_untracked(|buffer| {
                    items
                        .into_iter()
                        .map(|item| InlineCompletionItem::from_lsp(buffer, item))
                        .collect()
                });
                inline_completion.update(|c| {
                    c.set_items(items, offset, path2);
                    c.update_doc(&doc, offset);
                });
            },
        );

        inline_completion.update(|c| c.status = InlineCompletionStatus::Started);

        self.common.proxy.get_inline_completions(
            path,
            position,
            trigger_kind,
            move |res| {
                if let Ok(ProxyResponse::GetInlineCompletions {
                    completions: items,
                }) = res
                {
                    let items = match items {
                        lsp_types::InlineCompletionResponse::Array(items) => items,
                        // Currently does not have any relevant extra fields
                        lsp_types::InlineCompletionResponse::List(items) => {
                            items.items
                        }
                    };
                    send(items);
                }
            },
        );
    }

    /// Check if there are inline completions that are being rendered
    fn has_inline_completions(&self) -> bool {
        self.common.inline_completion.with_untracked(|completion| {
            completion.status != InlineCompletionStatus::Inactive
                && !completion.items.is_empty()
        })
    }

    pub fn select_completion(&self) {
        let doc = self.doc();
        let item = self.common.completion.with_untracked(|completion| {
            if completion.latest_editor_id != Some(self.id())
                || !completion.matches_revision(doc.rev())
                || !doc.content.with_untracked(|content| {
                    content.path() == Some(&completion.path)
                })
            {
                return None;
            }
            completion.current_item().cloned()
        });
        self.cancel_completion();
        if let Some(item) = item {
            // Dart fast path — resolve first so we get the full edit
            // (textEdit, additionalTextEdits for auto-imports, detail,
            // documentation).
            if item.item.data.as_ref().is_some_and(|v| {
                v["sparrowAsset"] == true || v["sparrowYaml"] == true
            }) {
                if let Err(err) = self.apply_completion_item(&item.item) {
                    tracing::error!("asset completion: {err}");
                }
                return;
            }
            if item.plugin_id == PluginId(0) {
                use crate::dart::override_completion::{
                    has_override_text, is_override,
                };
                use floem::ext_event::create_ext_action;
                let editor = self.clone();
                let fallback = item.item.clone();
                let override_item = is_override(&fallback);
                let revision = doc.rev();
                let original_path = doc
                    .content
                    .with_untracked(|content| content.path().cloned());
                let offset = self.cursor().with_untracked(|cursor| cursor.offset());
                let trigger = create_ext_action(
                    self.scope,
                    move |resolved: Option<lsp_types::CompletionItem>| {
                        if !Rc::ptr_eq(&editor.doc(), &doc)
                            || doc.rev() != revision
                            || !doc.content.with_untracked(|content| {
                                content.path() == original_path.as_ref()
                                    && !content.read_only()
                            })
                            || editor
                                .cursor()
                                .with_untracked(|cursor| cursor.offset())
                                != offset
                        {
                            return;
                        }
                        let item = match resolved {
                            Some(item) => item,
                            None if !override_item || fallback.data.is_none() => {
                                fallback
                            }
                            None => return,
                        };
                        if override_item && !has_override_text(&item) {
                            return;
                        }
                        if let Err(err) = editor.apply_completion_item(&item) {
                            tracing::error!(
                                "completionItem/resolve then apply: {err:?}"
                            );
                        }
                    },
                );
                if override_item && item.item.data.is_none() {
                    trigger(Some(item.item));
                } else {
                    self.common.dart_lsp.resolve_completion(item.item, trigger);
                }

                // After completion, if the inserted text opened a call,
                // signature help should show. Do it on a small delay so the
                // cursor has landed in the new text.
                let editor = self.clone();
                floem::action::exec_after(
                    std::time::Duration::from_millis(20),
                    move |_| editor.update_signature_help(Some('(')),
                );
                return;
            }

            if item.item.data.is_some() {
                let editor = self.clone();
                let rev = doc.buffer.with_untracked(|buffer| buffer.rev());
                let path = doc.content.with_untracked(|c| c.path().cloned());
                let offset = self.cursor().with_untracked(|c| c.offset());
                let buffer = doc.buffer;
                let content = doc.content;
                let send = create_ext_action(self.scope, move |item| {
                    if editor.cursor().with_untracked(|c| c.offset() != offset) {
                        return;
                    }
                    if buffer.with_untracked(|b| b.rev()) != rev
                        || content.with_untracked(|content| {
                            content.path() != path.as_ref()
                        })
                    {
                        return;
                    }
                    if let Err(err) = editor.apply_completion_item(&item) {
                        tracing::error!("{:?}", err);
                    }
                });
                self.common.proxy.completion_resolve(
                    item.plugin_id,
                    item.item.clone(),
                    move |result| {
                        let item =
                            if let Ok(ProxyResponse::CompletionResolveResponse {
                                item,
                            }) = result
                            {
                                *item
                            } else {
                                item.item.clone()
                            };
                        send(item);
                    },
                );
            } else if let Err(err) = self.apply_completion_item(&item.item) {
                tracing::error!("{:?}", err);
            }
        }
    }

    pub fn cancel_completion(&self) {
        if self.common.completion.with_untracked(|c| c.status)
            == CompletionStatus::Inactive
        {
            return;
        }
        self.common.completion.update(|c| {
            c.cancel();
        });

        self.doc().clear_completion_lens()
    }

    fn update_signature_help(&self, trigger_char: Option<char>) {
        use lsp_types::SignatureHelpTriggerKind;
        let kind = if trigger_char.is_some() {
            SignatureHelpTriggerKind::TRIGGER_CHARACTER
        } else {
            SignatureHelpTriggerKind::CONTENT_CHANGE
        };
        self.request_signature_help(kind, trigger_char);
    }

    pub(crate) fn show_parameter_info(&self) {
        self.request_signature_help(
            lsp_types::SignatureHelpTriggerKind::INVOKED,
            None,
        );
    }

    fn request_signature_help(
        &self,
        trigger_kind: lsp_types::SignatureHelpTriggerKind,
        trigger_char: Option<char>,
    ) {
        use lsp_types::{SignatureHelpContext, SignatureHelpTriggerKind};

        let doc = self.doc();
        let Some(path) = doc
            .content
            .with_untracked(|content| content.path().cloned())
            .filter(|path| doc.loaded() && crate::dart::is_dart_path(path))
        else {
            return;
        };
        let lsp = &self.common.dart_lsp;
        if !lsp.is_available() {
            return;
        }

        let offset = self.cursor().with_untracked(|cursor| cursor.offset());
        let (position, revision) = doc.buffer.with_untracked(|buffer| {
            (buffer.offset_to_position(offset), buffer.rev())
        });
        let invoked = trigger_kind == SignatureHelpTriggerKind::INVOKED;
        if invoked {
            self.cancel_completion();
            self.cancel_inline_completion();
        }

        let (request_id, is_retrigger) = self
            .common
            .signature_help
            .try_update(|state| {
                if state.editor_id != Some(self.id())
                    || state.buffer_id != Some(doc.buffer_id)
                {
                    state.cancel();
                }
                state.request_id = state.request_id.wrapping_add(1);
                state.editor_id = Some(self.id());
                state.buffer_id = Some(doc.buffer_id);
                (state.request_id, !invoked && state.is_active())
            })
            .unwrap();

        lsp.sync_document_if_needed(&path, revision as i64, || {
            doc.buffer.with_untracked(|buffer| buffer.to_string())
        });
        let editor = self.clone();
        let trigger = create_ext_action(
            self.scope,
            move |help: Option<lsp_types::SignatureHelp>| {
                if editor.cursor().with_untracked(|cursor| cursor.offset()) != offset
                    || !Rc::ptr_eq(&editor.doc(), &doc)
                    || doc.rev() != revision
                    || editor.common.focus.get_untracked() != Focus::Workbench
                {
                    return;
                }
                editor
                    .common
                    .signature_help
                    .update(|state| state.receive(request_id, help));
            },
        );

        lsp.signature_help(
            &path,
            position,
            SignatureHelpContext {
                trigger_kind,
                trigger_character: trigger_char.map(|ch| ch.to_string()),
                is_retrigger,
                active_signature_help: None,
            },
            trigger,
        );
    }

    fn cancel_signature_help(&self) {
        self.common.signature_help.update(|s| s.cancel());
    }

    fn signature_help_active(&self) -> bool {
        self.common.signature_help.with_untracked(|s| s.is_active())
    }

    /// Update the displayed autocompletion box
    /// Sends a request to the LSP for completion information
    fn update_completion(&self, display_if_empty_input: bool) {
        if self.get_mode() != Mode::Insert {
            self.cancel_completion();
            return;
        }

        let doc = self.doc();
        let path = match if doc.loaded() {
            doc.content.with_untracked(|c| c.path().cloned())
        } else {
            None
        } {
            Some(path) => path,
            None => return,
        };

        let offset = self.cursor().with_untracked(|c| c.offset());
        if crate::doc::yaml_schema::supports(&path) {
            let source = doc.buffer.with_untracked(|b| b.to_string());
            if let Some(request) =
                crate::doc::pubdev::completion_request(&path, &source, offset)
            {
                let revision = doc.rev();
                let request_id =
                    self.common.completion.with_untracked(|c| c.request_id) + 1;
                self.common.completion.update(|c| {
                    c.request_id = request_id;
                    c.status = CompletionStatus::Started;
                    c.offset = request.start;
                    c.path = path.clone();
                    c.input = request.input.clone();
                    c.filtered_items.clear();
                    c.input_items.clear();
                    c.active.set(0);
                    c.latest_editor_id = Some(self.id());
                });
                let editor = self.clone();
                floem::action::exec_after(
                    std::time::Duration::from_millis(200),
                    move |_| {
                        if editor.doc().rev() != revision
                            || editor.cursor().with_untracked(|c| c.offset())
                                != offset
                            || editor.common.completion.with_untracked(|c| {
                                c.request_id != request_id
                                    || c.status == CompletionStatus::Inactive
                            })
                        {
                            return;
                        }
                        let deliver = create_ext_action(
                            editor.scope,
                            move |items: Vec<CompletionItem>| {
                                if editor.doc().rev() != revision
                                    || editor.cursor().with_untracked(|c| c.offset())
                                        != offset
                                    || editor
                                        .doc()
                                        .content
                                        .with_untracked(|c| c.path().cloned())
                                        != Some(path)
                                    || editor.common.completion.with_untracked(|c| {
                                        c.request_id != request_id
                                            || c.status == CompletionStatus::Inactive
                                    })
                                {
                                    return;
                                }
                                if items.is_empty() {
                                    editor.cancel_completion();
                                    return;
                                }
                                editor.common.completion.update(|c| {
                                    c.receive_direct(request_id, items, PluginId(0))
                                });
                                editor
                                    .common
                                    .completion
                                    .get_untracked()
                                    .update_document_completion(&editor, offset);
                            },
                        );
                        rayon::spawn(move || deliver(request.complete()));
                    },
                );
                return;
            }
            if let Some((start, items)) =
                crate::doc::yaml_schema::completions(&path, &source, offset)
            {
                self.common.completion.update(|c| {
                    c.request_id += 1;
                    c.status = CompletionStatus::Started;
                    c.offset = start;
                    c.path = path.clone();
                    c.input = source[start..offset].into();
                    c.filtered_items.clear();
                    c.input_items.clear();
                    c.active.set(0);
                    c.latest_editor_id = Some(self.id());
                    c.receive_direct(c.request_id, items, PluginId(0));
                });
                self.common
                    .completion
                    .get_untracked()
                    .update_document_completion(self, offset);
            } else {
                self.cancel_completion();
            }
            return;
        }
        if crate::dart::is_dart_path(&path)
            && self.common.workspace.kind
                == crate::workspace::SparrowWorkspaceType::Local
        {
            let source = doc.buffer.with_untracked(|b| b.to_string());
            let root = crate::dart::test_runner::project_root(&path);
            if let Some(root) = &root {
                crate::dart::assets::start(root.clone());
            }
            if let Some((start, paths)) = root.and_then(|root| {
                crate::dart::assets::complete(&root, &source, offset)
            }) {
                let items = doc.buffer.with_untracked(|b| {
                    paths
                        .into_iter()
                        .map(|asset| lsp_types::CompletionItem {
                            label: asset.clone(),
                            data: Some(serde_json::json!({"sparrowAsset":true})),
                            kind: Some(lsp_types::CompletionItemKind::FILE),
                            text_edit: Some(lsp_types::CompletionTextEdit::Edit(
                                lsp_types::TextEdit {
                                    range: lsp_types::Range::new(
                                        b.offset_to_position(start),
                                        b.offset_to_position(
                                            offset
                                                + source[offset..]
                                                    .find(
                                                        source.as_bytes()[start - 1]
                                                            as char,
                                                    )
                                                    .unwrap_or(0),
                                        ),
                                    ),
                                    new_text: asset
                                        .replace('\\', "\\\\")
                                        .replace('$', "\\$")
                                        .replace(
                                            source.as_bytes()[start - 1] as char,
                                            &format!(
                                                "\\{}",
                                                source.as_bytes()[start - 1] as char
                                            ),
                                        ),
                                },
                            )),
                            ..Default::default()
                        })
                        .collect::<Vec<_>>()
                });
                self.common.completion.update(|c| {
                    c.request_id += 1;
                    c.status = CompletionStatus::Started;
                    c.offset = start;
                    c.path = path.clone();
                    c.input = source[start..offset].into();
                    c.filtered_items.clear();
                    c.input_items.clear();
                    c.active.set(0);
                    c.latest_editor_id = Some(self.id());
                    c.receive_direct(
                        c.request_id,
                        items,
                        sparrow_rpc::plugin::PluginId(0),
                    );
                });
                self.common
                    .completion
                    .get_untracked()
                    .update_document_completion(self, offset);
                return;
            }
        }
        let (start_offset, input, char) = doc.buffer.with_untracked(|buffer| {
            let start_offset = buffer.prev_code_boundary(offset);
            let end_offset = buffer.next_code_boundary(offset);
            let input = buffer.slice_to_cow(start_offset..end_offset).to_string();
            let char = if start_offset == 0 {
                "".to_string()
            } else {
                buffer
                    .slice_to_cow(start_offset - 1..start_offset)
                    .to_string()
            };
            (start_offset, input, char)
        });
        if !display_if_empty_input && input.is_empty() && char != "." && char != ":"
        {
            self.cancel_completion();
            return;
        }

        // ── Dart fast path ─────────────────────────────────────────
        if crate::dart::is_dart_path(&path)
            && (self.common.dart_lsp.is_available() || input.starts_with("st"))
        {
            // `display_if_empty_input` is true only for explicit Ctrl+Space.
            self.update_completion_dart(
                path,
                start_offset,
                input,
                char,
                offset,
                display_if_empty_input,
            );
            return;
        }

        if self.common.completion.with_untracked(|completion| {
            completion.status != CompletionStatus::Inactive
                && completion.offset == start_offset
                && completion.path == path
        }) {
            self.common.completion.update(|completion| {
                completion.update_input(input.clone());

                if !completion.input_items.contains_key("") {
                    let start_pos = doc.buffer.with_untracked(|buffer| {
                        buffer.offset_to_position(start_offset)
                    });
                    completion.request(
                        self.id(),
                        &self.common.proxy,
                        path.clone(),
                        "".to_string(),
                        start_pos,
                    );
                }

                if !completion.input_items.contains_key(&input) {
                    let position = doc
                        .buffer
                        .with_untracked(|buffer| buffer.offset_to_position(offset));
                    completion.request(
                        self.id(),
                        &self.common.proxy,
                        path,
                        input,
                        position,
                    );
                }
            });
            let cursor_offset = self.cursor().with_untracked(|c| c.offset());
            self.common
                .completion
                .get_untracked()
                .update_document_completion(self, cursor_offset);

            return;
        }

        let doc = self.doc();
        self.common.completion.update(|completion| {
            completion.path.clone_from(&path);
            completion.offset = start_offset;
            completion.input.clone_from(&input);
            completion.status = CompletionStatus::Started;
            completion.input_items.clear();
            completion.request_id += 1;
            let start_pos = doc
                .buffer
                .with_untracked(|buffer| buffer.offset_to_position(start_offset));
            completion.request(
                self.id(),
                &self.common.proxy,
                path.clone(),
                "".to_string(),
                start_pos,
            );

            if !input.is_empty() {
                let position = doc
                    .buffer
                    .with_untracked(|buffer| buffer.offset_to_position(offset));
                completion.request(
                    self.id(),
                    &self.common.proxy,
                    path,
                    input,
                    position,
                );
            }
        });
    }

    /// Completion via the direct Dart LSP. One request per call — the server
    /// handles prefix matching server-side, so we don't build an
    /// input→items cache. Subsequent keystrokes bump `request_id`, which
    /// makes any in-flight response a no-op.
    fn update_completion_dart(
        &self,
        path: PathBuf,
        start_offset: usize,
        input: String,
        char_before: String,
        cursor_offset: usize,
        invoked: bool,
    ) {
        use floem::ext_event::create_ext_action;
        use sparrow_rpc::plugin::PluginId;

        let position = self
            .doc()
            .buffer
            .with_untracked(|b| b.offset_to_position(cursor_offset));

        // Only pass `triggerCharacter` if the server advertised it in
        // `completionProvider.triggerCharacters` — otherwise the server
        // treats the whole request as malformed on some versions.
        let trigger_chars = self.common.dart_lsp.trigger_characters();
        let trigger_character = if !invoked
            && char_before.chars().count() == 1
            && trigger_chars.iter().any(|c| c == &char_before)
        {
            Some(char_before.clone())
        } else {
            None
        };

        let (request_id, previous_response_incomplete) = self
            .common
            .completion
            .try_update(|completion| {
                completion.begin_direct(
                    self.id(),
                    path.clone(),
                    start_offset,
                    input,
                    self.doc().rev(),
                )
            })
            .unwrap();
        // LSP kind 3 (TriggerForIncompleteCompletions) asks the server to
        // recompute the incomplete list after the user edits the prefix.
        let trigger_kind = crate::completion::direct_completion_trigger_kind(
            invoked,
            trigger_character.is_some(),
            previous_response_incomplete,
        );
        let request_trigger_character = if trigger_kind == 2 {
            trigger_character.as_deref()
        } else {
            None
        };

        let snippets = if char_before == "." {
            Vec::new()
        } else {
            self.doc().buffer.with_untracked(|buffer| {
                let line_start =
                    buffer.offset_of_line(buffer.line_of_offset(start_offset));
                let prefix = buffer.slice_to_cow(line_start..start_offset);
                if prefix.chars().all(|c| c == ' ' || c == '\t') {
                    crate::dart::widget_snippets::items(
                        &self.common.completion.with_untracked(|c| c.input.clone()),
                        &prefix,
                    )
                } else {
                    Vec::new()
                }
            })
        };
        if !self.common.dart_lsp.is_available() {
            self.common.completion.update(|completion| {
                completion.receive_direct(request_id, snippets, PluginId(0));
            });
            return;
        }

        let editor = self.clone();
        let common = self.common.clone();

        let trigger = create_ext_action(
            self.scope,
            move |result: (Option<Vec<lsp_types::CompletionItem>>, bool)| {
                let (items, is_incomplete) = result;
                if let Some(ref items) = items {
                    let labels: Vec<&str> =
                        items.iter().take(8).map(|i| i.label.as_str()).collect();
                    tracing::debug!(
                        "dart completion: {} items, first 8: {:?}",
                        items.len(),
                        labels
                    );
                } else {
                    tracing::debug!(
                        "dart completion: null result (server returned nothing)"
                    );
                }

                let mut items = items.unwrap_or_default();
                items.retain(|item| {
                    !snippets.iter().any(|snippet| snippet.label == item.label)
                });
                items.extend(snippets);
                let mut completion_data = common.completion.get_untracked();
                // IMPORTANT: `item.data` is preserved here. It's the only
                // thing that lets `completionItem/resolve` work later, which
                // is required for auto-imports and snippet-shaped `textEdit`s.
                completion_data.receive_direct_with_incomplete(
                    request_id,
                    items,
                    PluginId(0),
                    is_incomplete,
                );
                let has_items = completion_data.status == CompletionStatus::Done;
                common.completion.set(completion_data);
                if has_items {
                    common
                        .completion
                        .get_untracked()
                        .update_document_completion(&editor, cursor_offset);
                }
            },
        );

        self.common.dart_lsp.completion_with_trigger(
            &path,
            position.line,
            position.character,
            trigger_kind,
            request_trigger_character,
            move |items, is_incomplete| trigger((items, is_incomplete)),
        );
    }

    /// Check if there are completions that are being rendered
    fn has_completions(&self) -> bool {
        self.common.completion.with_untracked(|completion| {
            completion.status != CompletionStatus::Inactive
                && !completion.filtered_items.is_empty()
        })
    }

    fn apply_completion_item(&self, item: &CompletionItem) -> anyhow::Result<()> {
        use lsp_types::{CompletionItemKind, InsertTextFormat};

        let doc = self.doc();
        let buffer = doc.buffer.get_untracked();
        let cursor = self.cursor().get_untracked();

        // Additional edits (auto-imports, additional locations).
        let additional_edit_owned: Vec<(
            sparrow_core::selection::Selection,
            String,
        )> = item
            .additional_text_edits
            .as_ref()
            .into_iter()
            .flatten()
            .map(|edit| {
                let selection = sparrow_core::selection::Selection::region(
                    buffer.offset_of_position(&edit.range.start),
                    buffer.offset_of_position(&edit.range.end),
                );
                (selection, edit.new_text.clone())
            })
            .collect();
        let additional_edit: Vec<(sparrow_core::selection::Selection, &str)> =
            additional_edit_owned
                .iter()
                .map(|(s, t)| (s.clone(), t.as_str()))
                .collect();

        let text_format = item
            .insert_text_format
            .unwrap_or(InsertTextFormat::PLAIN_TEXT);

        // Extract raw text and replacement range from `textEdit` if present,
        // otherwise from `insertText`, otherwise the label.
        let (raw_insert, replace_start, replace_end) = match &item.text_edit {
            Some(CompletionTextEdit::Edit(e)) => (
                e.new_text.clone(),
                buffer.offset_of_position(&e.range.start),
                buffer.offset_of_position(&e.range.end),
            ),
            Some(CompletionTextEdit::InsertAndReplace(ir)) => (
                ir.new_text.clone(),
                buffer.offset_of_position(&ir.replace.start),
                buffer.offset_of_position(&ir.replace.end),
            ),
            None => {
                let offset = cursor.offset();
                let s = buffer.prev_code_boundary(offset);
                let e = buffer.next_code_boundary(offset);
                let text = item
                    .insert_text
                    .clone()
                    .unwrap_or_else(|| item.label.clone());
                (text, s, e)
            }
        };

        let snippet_by_flag = text_format == InsertTextFormat::SNIPPET;
        let snippet_by_content = Self::looks_like_snippet(&raw_insert);

        // Defensive parens: for callable kinds whose insert text lacks a
        // call expression, add `($0)` ourselves. This makes `Ro` → `Row()`
        // work even when the server sends bare `Row` (older Dart SDKs, or
        // when the server couldn't attach a snippet for some reason).
        let is_callable = matches!(
            item.kind,
            Some(CompletionItemKind::CONSTRUCTOR)
                | Some(CompletionItemKind::FUNCTION)
                | Some(CompletionItemKind::METHOD)
        );
        let needs_parens = is_callable
            && !crate::dart::override_completion::is_override(item)
            && !raw_insert.contains('(')
            && !raw_insert.contains(';')
            && !raw_insert.contains('=')
            && !raw_insert.contains('.');

        let (final_text, is_snippet) = if needs_parens {
            // `Row` → `Row($0)` (cursor inside).
            (format!("{}($0)", raw_insert), true)
        } else {
            (raw_insert, snippet_by_flag || snippet_by_content)
        };

        let selection =
            sparrow_core::selection::Selection::region(replace_start, replace_end);

        if is_snippet {
            self.completion_apply_snippet(
                &final_text,
                &selection,
                additional_edit,
                replace_start,
            )?;
        } else {
            self.do_edit(
                &selection,
                &[
                    &[(selection.clone(), final_text.as_str())][..],
                    &additional_edit[..],
                ]
                .concat(),
            );
        }

        Ok(())
    }

    /// Heuristic: does `text` contain an LSP-style snippet placeholder
    /// (`$0`, `$1`, `${1:…}`, etc.)?
    fn looks_like_snippet(text: &str) -> bool {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if bytes[i] == b'$' {
                let next = bytes[i + 1];
                if next == b'{' || next.is_ascii_digit() {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    pub fn completion_apply_snippet(
        &self,
        snippet: &str,
        selection: &Selection,
        additional_edit: Vec<(Selection, &str)>,
        start_offset: usize,
    ) -> anyhow::Result<()> {
        let snippet = Snippet::from_str(snippet)?;
        let text = snippet.text();
        let mut cursor = self.cursor().get_untracked();
        let old_cursor = cursor.mode.clone();
        let (b_text, delta, inval_lines) = self
            .doc()
            .do_raw_edit(
                &[
                    &[(selection.clone(), text.as_str())][..],
                    &additional_edit[..],
                ]
                .concat(),
                EditType::Completion,
            )
            .ok_or_else(|| anyhow::anyhow!("not edited"))?;

        let selection = selection.apply_delta(&delta, true, InsertDrift::Default);

        let mut transformer = Transformer::new(&delta);
        let offset = transformer.transform(start_offset, false);
        let snippet_tabs = snippet.tabs(offset);

        let doc = self.doc();
        if snippet_tabs.is_empty() {
            doc.buffer.update(|buffer| {
                cursor.update_selection(buffer, selection);
                buffer.set_cursor_before(old_cursor);
                buffer.set_cursor_after(cursor.mode.clone());
            });
            self.cursor().set(cursor);
            self.apply_deltas(&[(b_text, delta, inval_lines)]);
            return Ok(());
        }

        cursor.set_insert(Self::snippet_selection(&snippet_tabs, snippet_tabs[0].0));

        doc.buffer.update(|buffer| {
            buffer.set_cursor_before(old_cursor);
            buffer.set_cursor_after(cursor.mode.clone());
        });
        self.cursor().set(cursor);
        self.apply_deltas(&[(b_text, delta, inval_lines)]);
        self.add_snippet_placeholders(snippet_tabs);
        Ok(())
    }

    fn snippet_selection(tabs: &SnippetIndex, group: usize) -> Selection {
        let mut selection = Selection::new();
        for (_, (start, end)) in tabs.iter().filter(|(index, _)| *index == group) {
            selection.add_region(sparrow_core::selection::SelRegion::new(
                *start, *end, None,
            ));
        }
        selection
    }

    fn jump_snippet(&self, forward: bool) {
        self.snippet.update(|snippet| {
            let Some(tabs) = snippet.as_ref() else { return };
            let offset = self.cursor().with_untracked(|cursor| cursor.offset());
            let Some((group, _)) = tabs
                .iter()
                .find(|(_, (start, end))| *start <= offset && offset <= *end)
            else {
                return;
            };
            let mut seen = std::collections::HashSet::new();
            let groups = tabs
                .iter()
                .map(|(index, _)| *index)
                .filter(|index| seen.insert(*index))
                .collect::<Vec<_>>();
            let Some(index) = groups.iter().position(|index| index == group) else {
                return;
            };
            let next = if forward {
                Some(index + 1)
            } else {
                index.checked_sub(1)
            };
            if let Some((next, group)) =
                next.and_then(|i| groups.get(i).map(|group| (i, *group)))
            {
                let selection = Self::snippet_selection(tabs, group);
                self.cursor().update(|cursor| cursor.set_insert(selection));
                if forward && next + 1 == groups.len() {
                    *snippet = None;
                }
                self.cancel_completion();
                self.cancel_inline_completion();
            }
        });
    }

    fn add_snippet_placeholders(
        &self,
        new_placeholders: Vec<(usize, (usize, usize))>,
    ) {
        self.snippet.update(|snippet| {
            if snippet.is_none() {
                if new_placeholders.len() > 1 {
                    *snippet = Some(new_placeholders);
                }
                return;
            }

            let placeholders = snippet.as_mut().unwrap();

            let mut current = 0;
            let offset = self.cursor().get_untracked().offset();
            for (i, (_, (start, end))) in placeholders.iter().enumerate() {
                if *start <= offset && offset <= *end {
                    current = i;
                    break;
                }
            }

            let mut next_group = placeholders
                .iter()
                .map(|(index, _)| *index)
                .max()
                .unwrap_or(0)
                + 1;
            let mut remap = std::collections::HashMap::new();
            let remaining = placeholders.split_off(current);
            placeholders.extend(new_placeholders.into_iter().map(
                |(index, span)| {
                    let mapped = *remap.entry(index).or_insert_with(|| {
                        let group = next_group;
                        next_group += 1;
                        group
                    });
                    (mapped, span)
                },
            ));
            placeholders.extend_from_slice(&remaining[1..]);
        });
    }

    pub fn do_edit(
        &self,
        selection: &Selection,
        edits: &[(impl AsRef<Selection>, &str)],
    ) {
        let mut cursor = self.cursor().get_untracked();
        let doc = self.doc();
        let (text, delta, inval_lines) =
            match doc.do_raw_edit(edits, EditType::Completion) {
                Some(e) => e,
                None => return,
            };
        let selection = selection.apply_delta(&delta, true, InsertDrift::Default);
        let old_cursor = cursor.mode.clone();
        doc.buffer.update(|buffer| {
            cursor.update_selection(buffer, selection);
            buffer.set_cursor_before(old_cursor);
            buffer.set_cursor_after(cursor.mode.clone());
        });
        self.cursor().set(cursor);

        self.apply_deltas(&[(text, delta, inval_lines)]);
    }

    pub fn do_text_edit(&self, edits: &[TextEdit]) {
        let (selection, edits) = self.doc().buffer.with_untracked(|buffer| {
            let selection = self.cursor().get_untracked().edit_selection(buffer);
            let edits = edits
                .iter()
                .map(|edit| {
                    let selection = sparrow_core::selection::Selection::region(
                        buffer.offset_of_position(&edit.range.start),
                        buffer.offset_of_position(&edit.range.end),
                    );
                    (selection, edit.new_text.as_str())
                })
                .collect::<Vec<_>>();
            (selection, edits)
        });

        self.do_edit(&selection, &edits);
    }

    fn apply_deltas(&self, deltas: &[(Rope, RopeDelta, InvalLines)]) {
        if !deltas.is_empty() && !self.confirmed.get_untracked() {
            self.confirmed.set(true);
        }
        for (_, delta, _) in deltas {
            // self.inactive_apply_delta(delta);
            self.update_snippet_offset(delta);
            // self.update_breakpoints(delta);
        }
        // self.update_signature();
    }

    fn update_snippet_offset(&self, delta: &RopeDelta) {
        if self.snippet.with_untracked(|s| s.is_some()) {
            self.snippet.update(|snippet| {
                let mut transformer = Transformer::new(delta);
                *snippet = Some(
                    snippet
                        .as_ref()
                        .unwrap()
                        .iter()
                        .map(|(tab, (start, end))| {
                            (
                                *tab,
                                (
                                    transformer.transform(*start, false),
                                    transformer.transform(*end, true),
                                ),
                            )
                        })
                        .collect(),
                );
            });
        }
    }

    fn do_go_to_location(
        &self,
        location: EditorLocation,
        edits: Option<Vec<TextEdit>>,
    ) {
        if let Some(position) = location.position {
            self.go_to_position(position, location.scroll_offset, edits);
        } else if let Some(edits) = edits.as_ref() {
            self.do_text_edit(edits);
        } else {
            let db: Arc<SparrowDb> = use_context().unwrap();
            if let Ok(info) = db.get_doc_info(&self.common.workspace, &location.path)
            {
                self.go_to_position(
                    EditorPosition::Offset(info.cursor_offset),
                    Some(Vec2::new(info.scroll_offset.0, info.scroll_offset.1)),
                    edits,
                );
            }
        }
    }

    pub fn go_to_location(
        &self,
        location: EditorLocation,
        new_doc: bool,
        edits: Option<Vec<TextEdit>>,
    ) {
        if !new_doc {
            self.do_go_to_location(location, edits);
        } else {
            let loaded = self.doc().loaded;
            let editor = self.clone();
            self.scope.create_effect(move |prev_loaded| {
                if prev_loaded == Some(true) {
                    return true;
                }

                let loaded = loaded.get();
                if loaded {
                    editor.do_go_to_location(location.clone(), edits.clone());
                }
                loaded
            });
        }
    }

    pub fn go_to_position(
        &self,
        position: EditorPosition,
        scroll_offset: Option<Vec2>,
        edits: Option<Vec<TextEdit>>,
    ) {
        let offset = self
            .doc()
            .buffer
            .with_untracked(|buffer| position.to_offset(buffer));
        let config = self.common.config.get_untracked();
        self.cursor().set(if config.core.modal {
            Cursor::new(CursorMode::Normal(offset), None, None)
        } else {
            Cursor::new(CursorMode::Insert(Selection::caret(offset)), None, None)
        });
        if let Some(scroll_offset) = scroll_offset {
            self.editor.scroll_to.set(Some(scroll_offset));
        }
        if let Some(edits) = edits.as_ref() {
            self.do_text_edit(edits);
        }
    }

    /// Fetch once for a particular buffer location; results are delivered on the UI thread.
    pub fn request_code_actions(
        &self,
        callback: impl FnOnce(
            Result<(PluginId, Vec<lsp_types::CodeActionOrCommand>), String>,
        ) + 'static,
    ) {
        self.request_code_actions_with_kind(None, callback);
    }
    pub fn request_code_actions_with_kind(
        &self,
        kind: Option<String>,
        callback: impl FnOnce(
            Result<(PluginId, Vec<lsp_types::CodeActionOrCommand>), String>,
        ) + 'static,
    ) {
        let offset = self.cursor().with_untracked(|c| c.offset());
        self.request_code_actions_at(offset, kind, callback);
    }

    fn request_code_actions_at(
        &self,
        offset: usize,
        kind: Option<String>,
        callback: impl FnOnce(
            Result<(PluginId, Vec<lsp_types::CodeActionOrCommand>), String>,
        ) + 'static,
    ) {
        let doc = self.doc();
        let Some(path) = doc
            .content
            .with_untracked(|c| c.path().cloned())
            .filter(|_| doc.loaded())
        else {
            callback(Err("The source document is not ready.".into()));
            return;
        };
        let position = doc.buffer.with_untracked(|b| b.offset_to_position(offset));
        let diagnostics: Vec<_> = doc
            .diagnostics()
            .diagnostics_span
            .get_untracked()
            .iter_chunks(offset..offset)
            .filter(|(range, _)| range.start <= offset && range.end >= offset)
            .map(|(_, d)| d.clone())
            .collect();
        if crate::doc::yaml_schema::supports(&path) {
            let source = doc.buffer.with_untracked(|b| b.to_string());
            let actions =
                if kind.as_deref().is_none_or(|k| "quickfix".starts_with(k)) {
                    let mut actions = crate::doc::yaml_schema::code_actions(
                        &path,
                        &source,
                        position.line,
                    );
                    actions.extend(crate::doc::pubdev::code_actions(
                        &path,
                        &source,
                        position.line,
                    ));
                    actions
                } else {
                    Vec::new()
                };
            callback(Ok((PluginId(0), actions)));
            return;
        }
        if crate::dart::is_dart_path(&path) {
            if kind.as_deref() == Some(crate::code_action::DART_UNWRAP_KIND) {
                let actions = doc.syntax.with_untracked(|syntax| {
                    doc.buffer.with_untracked(|buffer| {
                        crate::code_action::dart_unwrap_actions(
                            &path, buffer, syntax, offset,
                        )
                    })
                });
                callback(Ok((PluginId(0), actions)));
                return;
            }
            if !self.common.dart_lsp.is_available() {
                callback(Err(self.common.dart_lsp.unavailable_reason()));
                return;
            }
            let surround =
                kind.as_deref() == Some(crate::code_action::DART_SURROUND_KIND);
            let request_kind = kind.clone();
            let selection = self.cursor().with_untracked(|cursor| {
                doc.buffer.with_untracked(|b| cursor.edit_selection(b))
            });
            if surround && selection.regions().len() != 1 {
                callback(Err(
                    "Select one contiguous range of Dart statements.".into()
                ));
                return;
            }
            let range = if self.cursor().with_untracked(|cursor| cursor.offset())
                == offset
            {
                doc.buffer.with_untracked(|b| {
                    lsp_types::Range::new(
                        b.offset_to_position(selection.min_offset()),
                        b.offset_to_position(selection.max_offset()),
                    )
                })
            } else {
                lsp_types::Range::new(position, position)
            };
            let local = if surround {
                Vec::new()
            } else {
                let content = doc.buffer.with_untracked(|b| b.to_string());
                crate::dart::generate_flutter_code_actions(
                    &path,
                    &content,
                    position.line as usize,
                    position.character as usize,
                )
            };
            let send = create_ext_action(
                self.scope,
                move |result: Result<
                    Vec<lsp_types::CodeActionOrCommand>,
                    String,
                >| {
                    callback(result.map(|mut actions| {
                        if surround {
                            actions.retain(crate::code_action::is_dart_surround);
                            return (PluginId(0), actions);
                        }
                        let mut combined = local;
                        for action in actions {
                            let title = |a: &lsp_types::CodeActionOrCommand| match a
                            {
                                lsp_types::CodeActionOrCommand::CodeAction(a) => {
                                    a.title.clone()
                                }
                                lsp_types::CodeActionOrCommand::Command(a) => {
                                    a.title.clone()
                                }
                            };
                            if !combined
                                .iter()
                                .any(|existing| title(existing) == title(&action))
                            {
                                combined.push(action);
                            }
                        }
                        if let Some(kind) = &kind {
                            combined.retain(|action| match action {
                                lsp_types::CodeActionOrCommand::CodeAction(a) => {
                                    a.kind.as_ref().is_some_and(|k| {
                                        k.as_str().starts_with(kind)
                                    }) || a.title.to_lowercase().contains(
                                        kind.rsplit('.').next().unwrap_or(kind),
                                    )
                                }
                                lsp_types::CodeActionOrCommand::Command(a) => {
                                    a.title.to_lowercase().contains(
                                        kind.rsplit('.').next().unwrap_or(kind),
                                    )
                                }
                            });
                        }
                        (PluginId(0), combined)
                    }));
                },
            );
            self.common.dart_lsp.code_actions_range_result(
                &path,
                range,
                &diagnostics,
                request_kind.as_deref(),
                send,
            );
        } else {
            let send = create_ext_action(self.scope, callback);
            self.common.proxy.get_code_actions(
                path,
                position,
                diagnostics,
                move |result| {
                    send(match result {
                        Ok(ProxyResponse::GetCodeActionsResponse {
                            plugin_id,
                            resp,
                        }) => Ok((plugin_id, resp)),
                        _ => {
                            Err("Could not fetch quick fixes. Please retry.".into())
                        }
                    })
                },
            );
        }
    }

    pub fn get_code_actions(&self) {
        let doc = self.doc();
        let offset = self.cursor().with_untracked(|c| c.offset());
        if !doc.loaded()
            || doc
                .code_actions()
                .with_untracked(|cache| cache.contains_key(&offset))
        {
            return;
        }
        let revision = doc.rev();
        doc.code_actions().update(|cache| {
            cache.insert(offset, (PluginId(0), im::Vector::new()));
        });
        self.request_code_actions(move |result| {
            if doc.rev() != revision {
                return;
            }
            doc.code_actions().update(|cache| match result {
                Ok((plugin_id, actions)) => {
                    cache.insert(offset, (plugin_id, actions.into_iter().collect()));
                }
                Err(_) => {
                    cache.remove(&offset);
                }
            });
        });
    }

    pub fn show_code_actions(&self, mouse_click: bool) {
        self.show_code_actions_with_kind(mouse_click, None);
    }

    pub fn show_code_actions_with_kind(
        &self,
        mouse_click: bool,
        kind: Option<String>,
    ) {
        if self.doc().loaded() {
            self.common
                .internal_command
                .send(InternalCommand::RequestCodeActions {
                    offset: self.cursor().with_untracked(|c| c.offset()),
                    mouse_click,
                    kind,
                });
        }
    }

    fn do_save(&self, after_action: impl FnOnce() + 'static) {
        self.doc().save(after_action);
    }

    pub fn save(
        &self,
        allow_formatting: bool,
        after_action: impl FnOnce() + 'static,
    ) {
        let doc = self.doc();
        let is_pristine = doc.is_pristine();
        let content = doc.content.get_untracked();
        if content.read_only() {
            return;
        }

        if let DocContent::Scratch { .. } = &content {
            self.common
                .internal_command
                .send(InternalCommand::SaveScratchDoc2 { doc });
            return;
        }

        if content.path().is_some() && is_pristine {
            return;
        }

        let config = self.common.config.get_untracked();
        let DocContent::File { path, .. } = content else {
            return;
        };

        // If we are disallowing formatting (such as due to a manual save without formatting),
        // then we skip normalizing line endings as a common reason for that is large files.
        // (but if the save is typical, even if config format_on_save is false, we normalize)
        if allow_formatting && config.editor.normalize_line_endings {
            self.run_edit_command(&EditCommand::NormalizeLineEndings);
        }

        let rev = doc.rev();
        let format_on_save = allow_formatting && config.editor.format_on_save;
        if format_on_save {
            if crate::dart::is_dart_path(&path)
                && self.common.dart_lsp.is_available()
            {
                let editor = self.clone();
                let send = create_ext_action(
                    self.scope,
                    move |edits: Option<Vec<lsp_types::TextEdit>>| {
                        if let Some(edits) = edits
                            && editor.doc().rev() == rev
                        {
                            editor.do_text_edit(&edits);
                        }
                        editor.do_save(after_action);
                    },
                );
                let tab_size =
                    u32::try_from(config.editor.tab_width).unwrap_or(4).max(1);
                let page_width = u32::try_from(config.editor.wrap_column)
                    .unwrap_or(80)
                    .max(1);
                let (tx, rx) = crossbeam_channel::bounded(1);
                self.common.dart_lsp.formatting(
                    &path,
                    tab_size,
                    page_width,
                    true,
                    move |edits| {
                        let _ = tx.send(edits);
                    },
                );
                std::thread::spawn(move || {
                    send(rx.recv_timeout(std::time::Duration::from_secs(1)).ok());
                });
                return;
            }
            let editor = self.clone();
            let send = create_ext_action(self.scope, move |result| {
                if let Ok(Ok(ProxyResponse::GetDocumentFormatting { edits })) =
                    result
                {
                    let current_rev = editor.doc().rev();
                    if current_rev == rev {
                        editor.do_text_edit(&edits);
                    }
                }
                editor.do_save(after_action);
            });

            let (tx, rx) = crossbeam_channel::bounded(1);
            let proxy = self.common.proxy.clone();
            std::thread::spawn(move || {
                proxy.get_document_formatting(path, move |result| {
                    if let Err(err) = tx.send(result) {
                        tracing::error!("{:?}", err);
                    }
                });
                let result = rx.recv_timeout(std::time::Duration::from_secs(1));
                send(result);
            });
        } else {
            self.do_save(after_action);
        }
    }

    pub fn format(&self) {
        let doc = self.doc();
        let rev = doc.rev();
        let content = doc.content.get_untracked();

        if let DocContent::File { path, .. } = content {
            if crate::dart::is_dart_path(&path) {
                if !self.common.dart_lsp.is_available() {
                    return;
                }
                if self.format_selected_range(&path) {
                    return;
                }
                let tab_size = u32::try_from(
                    self.common.config.get_untracked().editor.tab_width,
                )
                .unwrap_or(4)
                .max(1);
                let page_width = u32::try_from(
                    self.common.config.get_untracked().editor.wrap_column,
                )
                .unwrap_or(80)
                .max(1);
                let editor = self.clone();
                let send =
                    create_ext_action(self.scope, move |edits: Vec<TextEdit>| {
                        if editor.doc().rev() == rev {
                            editor.do_text_edit(&edits);
                        }
                    });
                self.common
                    .dart_lsp
                    .formatting(&path, tab_size, page_width, true, send);
                return;
            }

            let editor = self.clone();
            let send = create_ext_action(self.scope, move |result| {
                if let Ok(Ok(ProxyResponse::GetDocumentFormatting { edits })) =
                    result
                {
                    let current_rev = editor.doc().rev();
                    if current_rev == rev {
                        editor.do_text_edit(&edits);
                    }
                }
            });

            let (tx, rx) = crossbeam_channel::bounded(1);
            let proxy = self.common.proxy.clone();
            std::thread::spawn(move || {
                proxy.get_document_formatting(path, move |result| {
                    if let Err(err) = tx.send(result) {
                        tracing::error!("{:?}", err);
                    }
                });
                let result = rx.recv_timeout(std::time::Duration::from_secs(1));
                send(result);
            });
        }
    }

    fn search_whole_word_forward(&self, mods: Modifiers) {
        let offset = self.cursor().with_untracked(|c| c.offset());
        let (word, buffer) = self.doc().buffer.with_untracked(|buffer| {
            let (start, end) = buffer.select_word(offset);
            (buffer.slice_to_cow(start..end).to_string(), buffer.clone())
        });
        self.common.internal_command.send(InternalCommand::Search {
            pattern: Some(word),
        });
        let next = self.common.find.next(buffer.text(), offset, false, true);

        if let Some((start, _end)) = next {
            self.run_move_command(
                &sparrow_core::movement::Movement::Offset(start),
                None,
                mods,
            );
        }
    }

    fn search_forward(&self, mods: Modifiers) {
        let offset = self.cursor().with_untracked(|c| c.offset());
        let text = self
            .doc()
            .buffer
            .with_untracked(|buffer| buffer.text().clone());
        let next = self.common.find.next(&text, offset, false, true);

        if let Some((start, _end)) = next {
            self.run_move_command(
                &sparrow_core::movement::Movement::Offset(start),
                None,
                mods,
            );
        }
    }

    fn search_backward(&self, mods: Modifiers) {
        let offset = self.cursor().with_untracked(|c| c.offset());
        let text = self
            .doc()
            .buffer
            .with_untracked(|buffer| buffer.text().clone());
        let next = self.common.find.next(&text, offset, true, true);

        if let Some((start, _end)) = next {
            self.run_move_command(
                &sparrow_core::movement::Movement::Offset(start),
                None,
                mods,
            );
        }
    }

    fn replace_next(&self, text: &str) {
        let offset = self.cursor().with_untracked(|c| c.offset());
        let buffer = self.doc().buffer.with_untracked(|buffer| buffer.clone());
        let next = self.common.find.next(buffer.text(), offset, false, true);

        if let Some((start, end)) = next {
            let selection = Selection::region(start, end);
            self.do_edit(&selection, &[(selection.clone(), text)]);
        }
    }

    fn replace_all(&self, text: &str) {
        let offset = self.cursor().with_untracked(|c| c.offset());

        self.doc().update_find();

        let edits: Vec<(Selection, &str)> = self
            .doc()
            .find_result
            .occurrences
            .get_untracked()
            .regions()
            .iter()
            .map(|region| (Selection::region(region.start, region.end), text))
            .collect();
        if !edits.is_empty() {
            self.do_edit(&Selection::caret(offset), &edits);
        }
    }

    pub fn save_doc_position(&self) {
        let doc = self.doc();
        let path = match if doc.loaded() {
            doc.content.with_untracked(|c| c.path().cloned())
        } else {
            None
        } {
            Some(path) => path,
            None => return,
        };

        let cursor_offset = self.cursor().with_untracked(|c| c.offset());
        let scroll_offset = self.viewport().with_untracked(|v| v.origin().to_vec2());

        let db: Arc<SparrowDb> = use_context().unwrap();
        db.save_doc_position(
            &self.common.workspace,
            path,
            cursor_offset,
            scroll_offset,
        );
    }

    fn rename(&self) {
        let doc = self.doc();
        let Some(path) = doc
            .content
            .with_untracked(|c| c.path().cloned())
            .filter(|_| doc.loaded())
        else {
            return;
        };
        if doc.content.with_untracked(|c| c.read_only()) {
            self.common
                .internal_command
                .send(InternalCommand::ShowAlert {
                    title: "Rename".into(),
                    msg: "SDK and dependency source is read-only.".into(),
                    buttons: Vec::new(),
                });
            return;
        }
        let offset = self.cursor().with_untracked(|c| c.offset());
        let position = doc.buffer.with_untracked(|b| b.offset_to_position(offset));
        let revision = doc.rev();
        let commands = self.common.internal_command;
        let target = path.clone();
        let send = create_ext_action(self.scope, move |response| {
            commands.send(InternalCommand::PreparedRename {
                path: target,
                offset,
                revision,
                response,
            })
        });
        if crate::dart::is_dart_path(&path) {
            if self.common.dart_lsp.is_available() {
                self.common.dart_lsp.prepare_rename_result(
                    &path,
                    position.line,
                    position.character,
                    send,
                );
            } else {
                send(Err(self.common.dart_lsp.unavailable_reason()));
            }
        } else {
            self.common
                .proxy
                .prepare_rename(path, position, move |result| {
                    send(match result {
                        Ok(ProxyResponse::PrepareRename { resp }) => Ok(Some(resp)),
                        _ => Err("This symbol cannot be renamed.".into()),
                    })
                });
        }
    }

    #[instrument]
    pub fn word_at_cursor(&self) -> String {
        let doc = self.doc();
        let region = self.cursor().with_untracked(|c| match &c.mode {
            sparrow_core::cursor::CursorMode::Normal(offset) => {
                sparrow_core::selection::SelRegion::caret(*offset)
            }
            sparrow_core::cursor::CursorMode::Visual {
                start,
                end,
                mode: _,
            } => sparrow_core::selection::SelRegion::new(
                *start.min(end),
                doc.buffer.with_untracked(|buffer| {
                    buffer.next_grapheme_offset(*start.max(end), 1, buffer.len())
                }),
                None,
            ),
            sparrow_core::cursor::CursorMode::Insert(selection) => {
                *selection.last_inserted().unwrap()
            }
        });

        if region.is_caret() {
            doc.buffer.with_untracked(|buffer| {
                let (start, end) = buffer.select_word(region.start);
                buffer.slice_to_cow(start..end).to_string()
            })
        } else {
            doc.buffer.with_untracked(|buffer| {
                buffer.slice_to_cow(region.min()..region.max()).to_string()
            })
        }
    }

    #[instrument]
    pub fn clear_search(&self) {
        self.common.find.visual.set(false);
        self.find_focus.set(false);
    }

    #[instrument]
    fn search(&self) {
        let pattern = self.word_at_cursor();

        let pattern = if pattern.contains('\n') || pattern.is_empty() {
            None
        } else {
            Some(pattern)
        };

        self.common
            .internal_command
            .send(InternalCommand::Search { pattern });
        self.common.find.visual.set(true);
        self.find_focus.set(true);
        self.common.find.replace_focus.set(false);
    }

    pub fn pointer_down(&self, pointer_event: &PointerInputEvent) {
        self.cancel_completion();
        self.cancel_inline_completion();
        if let Some(editor_tab_id) = self.editor_tab_id.get_untracked() {
            self.common
                .internal_command
                .send(InternalCommand::FocusEditorTab { editor_tab_id });
        }
        if self
            .doc()
            .content
            .with_untracked(|content| !content.is_local())
        {
            self.common.focus.set(Focus::Workbench);
            self.find_focus.set(false);
        }
        match pointer_event.button.mouse_button() {
            MouseButton::Primary => {
                self.active().set(true);
                self.left_click(pointer_event);

                let y =
                    pointer_event.pos.y - self.editor.viewport.get_untracked().y0;
                if self.sticky_header_height.get_untracked() > y {
                    let index = y as usize
                        / self.common.config.get_untracked().editor.line_height();
                    if let (Some(path), Some(line)) = (
                        self.doc().content.get_untracked().path(),
                        self.sticky_header_info
                            .get_untracked()
                            .sticky_lines
                            .get(index),
                    ) {
                        self.common.internal_command.send(
                            InternalCommand::JumpToLocation {
                                location: EditorLocation {
                                    path: path.clone(),
                                    position: Some(EditorPosition::Line(*line)),
                                    scroll_offset: None,
                                    ignore_unconfirmed: true,
                                    same_editor_tab: false,
                                },
                            },
                        );
                        return;
                    }
                }

                if (cfg!(target_os = "macos") && pointer_event.modifiers.meta())
                    || (cfg!(not(target_os = "macos"))
                        && pointer_event.modifiers.control())
                {
                    let rs = self.find_hint(pointer_event.pos);
                    match rs {
                        FindHintRs::NoMatchBreak
                        | FindHintRs::NoMatchContinue { .. } => {
                            self.common.sparrow_command.send(SparrowCommand {
                                kind: CommandKind::Focus(
                                    FocusCommand::GotoDefinition,
                                ),
                                data: None,
                            })
                        }
                        FindHintRs::MatchWithoutLocation => {}
                        FindHintRs::Match(location) => {
                            let Ok(path) = location.uri.to_file_path() else {
                                return;
                            };
                            self.common.internal_command.send(
                                InternalCommand::JumpToLocation {
                                    location: EditorLocation {
                                        path,
                                        position: Some(EditorPosition::Position(
                                            location.range.start,
                                        )),
                                        scroll_offset: None,
                                        ignore_unconfirmed: true,
                                        same_editor_tab: false,
                                    },
                                },
                            );
                        }
                    }
                }
            }
            MouseButton::Secondary => {
                self.right_click(pointer_event);
            }
            _ => {}
        }
    }

    fn find_hint(&self, pos: Point) -> FindHintRs {
        let rs = self.editor.line_col_of_point_with_phantom(pos);
        let line = rs.0 as u32;
        let index = rs.1 as u32;
        self.doc().inlay_hints.with_untracked(|x| {
            if let Some(hints) = x {
                let mut pre_len = 0;
                for hint in hints
                    .iter()
                    .filter_map(|(_, hint)| {
                        if hint.position.line == line {
                            Some(hint)
                        } else {
                            None
                        }
                    })
                    .sorted_by(|pre, next| {
                        pre.position.character.cmp(&next.position.character)
                    })
                {
                    match find_hint(pre_len, index, hint) {
                        FindHintRs::NoMatchContinue { pre_hint_len } => {
                            pre_len = pre_hint_len;
                        }
                        rs => return rs,
                    }
                }
                FindHintRs::NoMatchBreak
            } else {
                FindHintRs::NoMatchBreak
            }
        })
    }

    #[instrument]
    fn left_click(&self, pointer_event: &PointerInputEvent) {
        match pointer_event.count {
            1 => {
                self.single_click(pointer_event);
            }
            2 => {
                self.double_click(pointer_event);
            }
            3 => {
                self.triple_click(pointer_event);
            }
            _ => {}
        }
    }

    #[instrument]
    fn single_click(&self, pointer_event: &PointerInputEvent) {
        self.editor.single_click(pointer_event);
    }

    #[instrument]
    fn double_click(&self, pointer_event: &PointerInputEvent) {
        self.editor.double_click(pointer_event);
    }

    #[instrument]
    fn triple_click(&self, pointer_event: &PointerInputEvent) {
        self.editor.triple_click(pointer_event);
    }

    #[instrument]
    pub fn pointer_move(&self, pointer_event: &PointerMoveEvent) {
        let mode = self.cursor().with_untracked(|c| c.get_mode());
        let (offset, is_inside) =
            self.editor.offset_of_point(mode, pointer_event.pos);
        if self.active().get_untracked()
            && self.cursor().with_untracked(|c| c.offset()) != offset
        {
            self.cursor().update(|cursor| {
                cursor.set_offset(offset, true, pointer_event.modifiers.alt())
            });
        }
        let hover = &self.common.hover;
        let start_offset = self
            .doc()
            .buffer
            .with_untracked(|b| b.prev_code_boundary(offset));
        if hover.editor_id.get_untracked() != self.id()
            || hover.offset.get_untracked() != start_offset
        {
            hover.active.set(false);
            hover
                .request
                .update(|request| *request = request.wrapping_add(1));
        }
        let hover_delay = self.common.config.get_untracked().editor.hover_delay;
        if hover_delay > 0 {
            if is_inside {
                let editor = self.clone();
                let mouse_hover_timer = self.common.mouse_hover_timer;
                let timer_token =
                    exec_after(Duration::from_millis(hover_delay), move |token| {
                        if mouse_hover_timer.try_get_untracked() == Some(token)
                            && editor.editor_tab_id.try_get_untracked().is_some()
                        {
                            editor.update_hover(start_offset);
                        }
                    });
                mouse_hover_timer.set(timer_token);
            } else {
                self.common.mouse_hover_timer.set(TimerToken::INVALID);
            }
        }
    }

    #[instrument]
    pub fn pointer_up(&self, pointer_event: &PointerInputEvent) {
        self.editor.pointer_up(pointer_event);
    }

    #[instrument]
    pub fn pointer_leave(&self) {
        self.common.mouse_hover_timer.set(TimerToken::INVALID);
    }

    #[instrument]
    fn right_click(&self, pointer_event: &PointerInputEvent) {
        let mode = self.cursor().with_untracked(|c| c.get_mode());
        let (offset, _) = self.editor.offset_of_point(mode, pointer_event.pos);
        let doc = self.doc();
        let pointer_inside_selection = doc.buffer.with_untracked(|buffer| {
            self.cursor()
                .with_untracked(|c| c.edit_selection(buffer).contains(offset))
        });
        if !pointer_inside_selection {
            // move cursor to pointer position if outside current selection
            self.single_click(pointer_event);
        }

        let (path, is_file) = doc.content.with_untracked(|content| match content {
            DocContent::File { path, .. } => {
                (Some(path.to_path_buf()), path.is_file())
            }
            DocContent::Local
            | DocContent::History(_)
            | DocContent::Scratch { .. } => (None, false),
        });
        let mut menu = Menu::new("");
        let mut cmds = if is_file {
            if path
                .as_ref()
                .and_then(|x| x.file_name().and_then(|x| x.to_str()))
                .map(|x| x == "run.toml")
                .unwrap_or_default()
            {
                vec![
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::RevealInPanel,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::RevealInFileExplorer,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::SourceControlOpenActiveFileRemoteUrl,
                    )),
                    None,
                    Some(CommandKind::Edit(EditCommand::ClipboardCut)),
                    Some(CommandKind::Edit(EditCommand::ClipboardCopy)),
                    Some(CommandKind::Edit(EditCommand::ClipboardPaste)),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::AddRunDebugConfig,
                    )),
                    None,
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::PaletteCommand,
                    )),
                ]
            } else {
                vec![
                    Some(CommandKind::Focus(FocusCommand::ShowCodeActions)),
                    Some(CommandKind::Focus(FocusCommand::FormatDocument)),
                    None,
                    Some(CommandKind::Focus(FocusCommand::GotoDefinition)),
                    Some(CommandKind::Focus(FocusCommand::GotoTypeDefinition)),
                    Some(CommandKind::Workbench(SparrowWorkbenchCommand::GoToSuper)),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::ShowCallHierarchy,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::ShowTypeHierarchy,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::FindReferences,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::GoToImplementation,
                    )),
                    Some(CommandKind::Focus(FocusCommand::Rename)),
                    Some(CommandKind::Workbench(SparrowWorkbenchCommand::FlutterRunTestFile)),
                    Some(CommandKind::Workbench(SparrowWorkbenchCommand::RunCurrentFile)),
                    Some(CommandKind::Workbench(SparrowWorkbenchCommand::DebugCurrentFile)),
                    Some(CommandKind::Workbench(SparrowWorkbenchCommand::ProfileCurrentFile)),
                    None,
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::RevealInPanel,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::RevealInFileExplorer,
                    )),
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::SourceControlOpenActiveFileRemoteUrl,
                    )),
                    None,
                    Some(CommandKind::Edit(EditCommand::ClipboardCut)),
                    Some(CommandKind::Edit(EditCommand::ClipboardCopy)),
                    Some(CommandKind::Workbench(SparrowWorkbenchCommand::CopyReference)),
                    Some(CommandKind::Edit(EditCommand::ClipboardPaste)),
                    None,
                    Some(CommandKind::Workbench(
                        SparrowWorkbenchCommand::PaletteCommand,
                    )),
                ]
            }
        } else {
            vec![
                Some(CommandKind::Edit(EditCommand::ClipboardCut)),
                Some(CommandKind::Edit(EditCommand::ClipboardCopy)),
                Some(CommandKind::Edit(EditCommand::ClipboardPaste)),
                None,
                Some(CommandKind::Workbench(
                    SparrowWorkbenchCommand::PaletteCommand,
                )),
            ]
        };
        if let Some(index) = cmds.iter().position(|cmd| {
            matches!(cmd, Some(CommandKind::Edit(EditCommand::ClipboardPaste)))
        }) {
            cmds.splice(
                index + 1..index + 1,
                [
                    SparrowWorkbenchCommand::PasteFromHistory,
                    SparrowWorkbenchCommand::CompareWithClipboard,
                ]
                .map(|command| Some(CommandKind::Workbench(command))),
            );
        }
        if self.diff_editor_id.get_untracked().is_some() && is_file {
            cmds.push(Some(CommandKind::Workbench(
                SparrowWorkbenchCommand::GoToLocation,
            )));
        }
        let sparrow_command = self.common.sparrow_command;
        let is_dart = path.as_deref().is_some_and(crate::dart::is_dart_path);
        let executable = is_dart
            && doc.buffer.with_untracked(|b| {
                crate::dart::regex::has_entry_point(&b.to_string())
            });
        for cmd in cmds {
            if let Some(cmd) = cmd {
                if !is_dart
                    && matches!(
                        &cmd,
                        CommandKind::Workbench(
                            SparrowWorkbenchCommand::GoToSuper
                                | SparrowWorkbenchCommand::CopyReference
                                | SparrowWorkbenchCommand::FlutterRunTestFile
                        )
                    )
                {
                    continue;
                }
                if matches!(
                    &cmd,
                    CommandKind::Workbench(
                        SparrowWorkbenchCommand::RunCurrentFile
                            | SparrowWorkbenchCommand::DebugCurrentFile
                            | SparrowWorkbenchCommand::ProfileCurrentFile
                    )
                ) && !executable
                {
                    continue;
                }
                if matches!(
                    &cmd,
                    CommandKind::Workbench(
                        SparrowWorkbenchCommand::ProfileCurrentFile
                    )
                ) && path.as_deref().is_none_or(|p| {
                    crate::dart::test_runner::is_test_file(p)
                        || !crate::dart::test_runner::project_root(p)
                            .as_deref()
                            .is_some_and(crate::dart::is_flutter_project)
                }) {
                    continue;
                }
                let file_command = matches!(
                    &cmd,
                    CommandKind::Workbench(
                        SparrowWorkbenchCommand::FlutterRunTestFile
                            | SparrowWorkbenchCommand::RunCurrentFile
                            | SparrowWorkbenchCommand::DebugCurrentFile
                            | SparrowWorkbenchCommand::ProfileCurrentFile
                    )
                );
                let target = if file_command {
                    path.clone().map(|path| {
                        serde_json::to_value(path).expect("path serializes")
                    })
                } else {
                    None
                };
                let label = match &cmd {
                    CommandKind::Workbench(
                        SparrowWorkbenchCommand::RunCurrentFile,
                    ) => format!(
                        "Run '{}'",
                        path.as_ref()
                            .unwrap()
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    ),
                    CommandKind::Workbench(
                        SparrowWorkbenchCommand::DebugCurrentFile,
                    ) => format!(
                        "Debug '{}'",
                        path.as_ref()
                            .unwrap()
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    ),
                    _ => cmd.desc().unwrap_or_else(|| cmd.str()).to_owned(),
                };
                menu = menu.entry(MenuItem::new(label).action(move || {
                    sparrow_command.send(SparrowCommand {
                        kind: cmd.clone(),
                        data: target.clone(),
                    })
                }));
            } else {
                menu = menu.separator();
            }
        }
        show_context_menu(menu, None);
    }

    #[instrument]
    fn update_hover(&self, offset: usize) {
        let doc = self.doc();
        let path = doc
            .content
            .with_untracked(|content| content.path().cloned());
        let position = doc
            .buffer
            .with_untracked(|buffer| buffer.offset_to_position(offset));
        let path = match path {
            Some(path) => path,
            None => return,
        };
        let config = self.common.config;
        let hover_data = self.common.hover.clone();
        let editor_id = self.id();
        let revision = doc.rev();
        let hover_focus = self.common.focus;
        let request = hover_data.request.get_untracked().wrapping_add(1);
        hover_data.request.set(request);
        hover_data.offset.set(offset);
        hover_data.editor_id.set(editor_id);

        let diagnostics = doc.diagnostics.diagnostics_span.with_untracked(|spans| {
            spans
                .iter_chunks(offset..offset)
                .filter(|(range, item)| {
                    range.start <= offset
                        && offset <= range.end
                        && matches!(
                            item.severity,
                            Some(
                                lsp_types::DiagnosticSeverity::ERROR
                                    | lsp_types::DiagnosticSeverity::WARNING
                            )
                        )
                })
                .map(|(_, item)| item.message.clone())
                .collect::<Vec<_>>()
        });
        let has_diagnostics = !diagnostics.is_empty();
        hover_data.diagnostics.set(diagnostics);
        hover_data.suggestion.set(None);
        if has_diagnostics {
            hover_data.content.set(Vec::new());
            hover_data.offset.set(offset);
            hover_data.editor_id.set(editor_id);
            hover_data.active.set(true);
            let hover = hover_data.clone();
            let source = doc.clone();
            self.request_code_actions_at(
                offset,
                Some("quickfix".into()),
                move |result| {
                    if source.rev() != revision
                        || hover.request.get_untracked() != request
                        || !hover.active.get_untracked()
                        || hover.offset.get_untracked() != offset
                        || hover.editor_id.get_untracked() != editor_id
                    {
                        return;
                    }
                    if let Ok((_, items)) = result {
                        hover.suggestion.set(items.into_iter().find_map(|item| {
                            match item {
                                lsp_types::CodeActionOrCommand::CodeAction(
                                    action,
                                ) if action.disabled.is_none() => Some(action.title),
                                lsp_types::CodeActionOrCommand::Command(command) => {
                                    Some(command.title)
                                }
                                _ => None,
                            }
                        }));
                    }
                },
            );
        }

        // ── Dart fast path ─────────────────────────────────────────
        // Skip the proxy round-trip; talk directly to the warm LSP.
        if crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available() {
            use floem::ext_event::create_ext_action;

            let hover_data_cb = hover_data.clone();
            // `create_ext_action` returns a `Send` trigger; the closure it
            // wraps runs on the UI thread, so it may freely touch RwSignals.
            let trigger = create_ext_action(
                self.scope,
                move |hover: Option<lsp_types::Hover>| {
                    if doc.rev() != revision
                        || hover_data_cb.request.get_untracked() != request
                        || hover_focus.get_untracked() == Focus::CodeAction
                    {
                        return;
                    }
                    let Some(hover) = hover else { return };
                    let content = parse_hover_resp(hover, &config.get_untracked());
                    hover_data_cb.content.set(content);
                    hover_data_cb.offset.set(offset);
                    hover_data_cb.editor_id.set(editor_id);
                    hover_data_cb.active.set(true);
                },
            );
            self.common.dart_lsp.hover(
                &path,
                position.line,
                position.character,
                trigger,
            );
            return;
        }

        let send = create_ext_action(self.scope, move |resp| {
            if doc.rev() != revision
                || hover_data.request.get_untracked() != request
                || hover_focus.get_untracked() == Focus::CodeAction
            {
                return;
            }
            if let Ok(ProxyResponse::HoverResponse { hover, .. }) = resp {
                let content = parse_hover_resp(hover, &config.get_untracked());
                hover_data.content.set(content);
                hover_data.offset.set(offset);
                hover_data.editor_id.set(editor_id);
                hover_data.active.set(true);
            }
        });
        self.common.proxy.get_hover(0, path, position, |resp| {
            send(resp);
        });
    }

    // reset the doc inside and move cursor back
    pub fn reset(&self) {
        let doc = self.doc();
        doc.reload(Rope::from(""), true);
        self.cursor()
            .update(|cursor| cursor.set_offset(0, false, false));
    }

    pub fn visual_line(&self, line: usize) -> usize {
        self.kind.with_untracked(|kind| match kind {
            EditorViewKind::Normal => {
                let doc = self.doc();
                let folded = doc
                    .folding_ranges
                    .with_untracked(|ranges| ranges.get_folded_range());
                let folded_vlines = folded_visual_ranges(&folded, |line| {
                    self.editor.vline_of_line(line).get()
                });
                visible_vline_for_raw(line, &folded_vlines)
            }
            EditorViewKind::Diff(diff) => {
                let is_right = diff.is_right;
                let mut last_change: Option<&DiffLines> = None;
                let mut visual_line = 0;
                let mut changes = diff.changes.iter().peekable();
                while let Some(change) = changes.next() {
                    match (is_right, change) {
                        (true, DiffLines::Left(range)) => {
                            if let Some(DiffLines::Right(_)) = changes.peek() {
                            } else {
                                visual_line += range.len();
                            }
                        }
                        (false, DiffLines::Right(range)) => {
                            let len = if let Some(DiffLines::Left(r)) = last_change {
                                range.len() - r.len().min(range.len())
                            } else {
                                range.len()
                            };
                            if len > 0 {
                                visual_line += len;
                            }
                        }
                        (true, DiffLines::Right(range))
                        | (false, DiffLines::Left(range)) => {
                            if line < range.end {
                                return visual_line + line - range.start;
                            }
                            visual_line += range.len();
                            if is_right && let Some(DiffLines::Left(r)) = last_change
                            {
                                let len = r.len() - r.len().min(range.len());
                                if len > 0 {
                                    visual_line += len;
                                }
                            }
                        }
                        (_, DiffLines::Both(info)) => {
                            let end = if is_right {
                                info.right.end
                            } else {
                                info.left.end
                            };
                            if line >= end {
                                visual_line += info.right.len()
                                    - info
                                        .skip
                                        .as_ref()
                                        .map(|skip| skip.len().saturating_sub(1))
                                        .unwrap_or(0);
                                last_change = Some(change);
                                continue;
                            }

                            let start = if is_right {
                                info.right.start
                            } else {
                                info.left.start
                            };
                            if let Some(skip) = info.skip.as_ref() {
                                if start + skip.start > line {
                                    return visual_line + line - start;
                                } else if start + skip.end > line {
                                    return visual_line + skip.start;
                                } else {
                                    return visual_line
                                        + (line - start - skip.len() + 1);
                                }
                            } else {
                                return visual_line + line - start;
                            }
                        }
                    }
                    last_change = Some(change);
                }
                visual_line
            }
        })
    }

    pub fn actual_line(&self, visual_line: usize, bottom_affinity: bool) -> usize {
        self.kind.with_untracked(|kind| match kind {
            EditorViewKind::Normal => visual_line,
            EditorViewKind::Diff(diff) => {
                let is_right = diff.is_right;
                let mut actual_line: usize = 0;
                let mut current_visual_line = 0;
                let mut last_change: Option<&DiffLines> = None;
                let mut changes = diff.changes.iter().peekable();
                while let Some(change) = changes.next() {
                    match (is_right, change) {
                        (true, DiffLines::Left(range)) => {
                            if let Some(DiffLines::Right(_)) = changes.peek() {
                            } else {
                                current_visual_line += range.len();
                                if current_visual_line >= visual_line {
                                    return if bottom_affinity {
                                        actual_line
                                    } else {
                                        actual_line.saturating_sub(1)
                                    };
                                }
                            }
                        }
                        (false, DiffLines::Right(range)) => {
                            let len = if let Some(DiffLines::Left(r)) = last_change {
                                range.len() - r.len().min(range.len())
                            } else {
                                range.len()
                            };
                            if len > 0 {
                                current_visual_line += len;
                                if current_visual_line >= visual_line {
                                    return actual_line;
                                }
                            }
                        }
                        (true, DiffLines::Right(range))
                        | (false, DiffLines::Left(range)) => {
                            let len = range.len();
                            if current_visual_line + len > visual_line {
                                return range.start
                                    + (visual_line - current_visual_line);
                            }
                            current_visual_line += len;
                            actual_line += len;
                            if is_right && let Some(DiffLines::Left(r)) = last_change
                            {
                                let len = r.len() - r.len().min(range.len());
                                if len > 0 {
                                    current_visual_line += len;
                                    if current_visual_line > visual_line {
                                        return if bottom_affinity {
                                            actual_line
                                        } else {
                                            actual_line - range.len()
                                        };
                                    }
                                }
                            }
                        }
                        (_, DiffLines::Both(info)) => {
                            let len = info.right.len();
                            let start = if is_right {
                                info.right.start
                            } else {
                                info.left.start
                            };

                            if let Some(skip) = info.skip.as_ref() {
                                if current_visual_line + skip.start == visual_line {
                                    return if bottom_affinity {
                                        actual_line + skip.end
                                    } else {
                                        (actual_line + skip.start).saturating_sub(1)
                                    };
                                } else if current_visual_line + skip.start + 1
                                    > visual_line
                                {
                                    return actual_line + visual_line
                                        - current_visual_line;
                                } else if current_visual_line + len - skip.len() + 1
                                    >= visual_line
                                {
                                    return actual_line
                                        + skip.end
                                        + (visual_line
                                            - current_visual_line
                                            - skip.start
                                            - 1);
                                }
                                actual_line += len;
                                current_visual_line += len - skip.len() + 1;
                            } else {
                                if current_visual_line + len > visual_line {
                                    return start
                                        + (visual_line - current_visual_line);
                                }
                                current_visual_line += len;
                                actual_line += len;
                            }
                        }
                    }
                    last_change = Some(change);
                }
                actual_line
            }
        })
    }

    pub fn jump_highlight(&self, direction: InlineFindDirection) -> bool {
        let doc = self.doc();
        let cursor_offset = self.cursor().with_untracked(|c| c.offset());

        let new_offset = doc
            .with_current_highlights(|highlights| {
                DocumentHighlight::adjacent_start(
                    highlights,
                    cursor_offset,
                    matches!(direction, InlineFindDirection::Left),
                )
            })
            .flatten();

        if let Some(new_offset) = new_offset {
            self.run_move_command(
                &sparrow_core::movement::Movement::Offset(new_offset),
                None,
                Modifiers::empty(),
            );
        }
        new_offset.is_some()
    }
}

impl KeyPressFocus for EditorData {
    fn get_mode(&self) -> Mode {
        if self.common.find.visual.get_untracked() && self.find_focus.get_untracked()
        {
            Mode::Insert
        } else {
            self.cursor().with_untracked(|c| c.get_mode())
        }
    }

    #[instrument]
    fn check_condition(&self, condition: Condition) -> bool {
        match condition {
            Condition::InputFocus => {
                self.common.find.visual.get_untracked()
                    && self.find_focus.get_untracked()
            }
            Condition::ListFocus => self.has_completions(),
            Condition::CompletionFocus => self.has_completions(),
            Condition::InlineCompletionVisible => self.has_inline_completions(),
            Condition::OnScreenFindActive => {
                self.on_screen_find.with_untracked(|f| f.active)
            }
            Condition::InSnippet => self.snippet.with_untracked(|s| s.is_some()),
            Condition::EditorFocus => self
                .doc()
                .content
                .with_untracked(|content| !content.is_local()),
            Condition::SearchFocus => {
                self.common.find.visual.get_untracked()
                    && self.find_focus.get_untracked()
                    && !self.common.find.replace_focus.get_untracked()
            }
            Condition::ReplaceFocus => {
                self.common.find.visual.get_untracked()
                    && self.find_focus.get_untracked()
                    && self.common.find.replace_focus.get_untracked()
            }
            Condition::SearchActive => {
                if self.common.config.get_untracked().core.modal
                    && self.cursor().with_untracked(|c| !c.is_normal())
                {
                    false
                } else {
                    self.common.find.visual.get_untracked()
                }
            }
            _ => false,
        }
    }

    #[instrument]
    fn run_command(
        &self,
        command: &crate::command::SparrowCommand,
        count: Option<usize>,
        mods: Modifiers,
    ) -> CommandExecuted {
        if self.common.find.visual.get_untracked() && self.find_focus.get_untracked()
        {
            match &command.kind {
                CommandKind::Edit(_)
                | CommandKind::Move(_)
                | CommandKind::MultiSelection(_) => {
                    if self.common.find.replace_focus.get_untracked() {
                        self.common.internal_command.send(
                            InternalCommand::ReplaceEditorCommand {
                                command: command.clone(),
                                count,
                                mods,
                            },
                        );
                    } else {
                        self.common.internal_command.send(
                            InternalCommand::FindEditorCommand {
                                command: command.clone(),
                                count,
                                mods,
                            },
                        );
                    }
                    return CommandExecuted::Yes;
                }
                _ => {}
            }
        }

        match &command.kind {
            crate::command::CommandKind::Workbench(_) => CommandExecuted::No,
            crate::command::CommandKind::Edit(cmd) => self.run_edit_command(cmd),
            crate::command::CommandKind::Move(cmd) => {
                let movement = cmd.to_movement(count);
                self.run_move_command(&movement, count, mods)
            }
            crate::command::CommandKind::Scroll(cmd) => {
                if self
                    .doc()
                    .content
                    .with_untracked(|content| content.is_local())
                {
                    return CommandExecuted::No;
                }
                self.run_scroll_command(cmd, count, mods)
            }
            crate::command::CommandKind::Focus(cmd) => {
                if self
                    .doc()
                    .content
                    .with_untracked(|content| content.is_local())
                {
                    return CommandExecuted::No;
                }
                self.run_focus_command(cmd, count, mods)
            }
            crate::command::CommandKind::MotionMode(cmd) => {
                self.run_motion_mode_command(cmd, count)
            }
            crate::command::CommandKind::MultiSelection(cmd) => {
                self.run_multi_selection_command(cmd)
            }
        }
    }

    fn expect_char(&self) -> bool {
        if self.common.find.visual.get_untracked() && self.find_focus.get_untracked()
        {
            false
        } else {
            self.inline_find.with_untracked(|f| f.is_some())
                || self.on_screen_find.with_untracked(|f| f.active)
        }
    }

    fn receive_char(&self, c: &str) {
        if self.common.find.visual.get_untracked() && self.find_focus.get_untracked()
        {
            // find/relace editor receive char
            if self.common.find.replace_focus.get_untracked() {
                self.common.internal_command.send(
                    InternalCommand::ReplaceEditorReceiveChar { s: c.to_string() },
                );
            } else {
                self.common.internal_command.send(
                    InternalCommand::FindEditorReceiveChar { s: c.to_string() },
                );
            }
        } else {
            // normal editor receive char
            if self.get_mode() == Mode::Insert {
                let mut cursor = self.cursor().get_untracked();
                let deltas = self.doc().do_insert(
                    &mut cursor,
                    c,
                    &self.common.config.get_untracked(),
                );
                self.cursor().set(cursor);

                if !c
                    .chars()
                    .all(|c| c.is_whitespace() || c.is_ascii_whitespace())
                {
                    self.update_completion(false);
                } else {
                    self.cancel_completion();
                }

                self.update_inline_completion(
                    InlineCompletionTriggerKind::Automatic,
                );

                self.apply_deltas(&deltas);
                // Signature help trigger
                if let Some(ch) = c.chars().next() {
                    match ch {
                        '(' | ',' => {
                            self.update_signature_help(Some(ch));
                        }
                        ')' | ';' | '}' => {
                            self.cancel_signature_help();
                        }
                        _ if self.signature_help_active() => {
                            // Update active-param highlight as user types
                            self.update_signature_help(None);
                        }
                        _ => {}
                    }
                }
            } else if let Some(direction) = self.inline_find.get_untracked() {
                self.inline_find(direction.clone(), c);
                self.last_inline_find.set(Some((direction, c.to_string())));
                self.inline_find.set(None);
            } else if self.on_screen_find.with_untracked(|f| f.active) {
                self.on_screen_find.update(|find| {
                    let pattern = format!("{}{c}", find.pattern);
                    find.regions = self.on_screen_find(&pattern);
                    find.pattern = pattern;
                });
            }
        }
    }
}

/// Custom signal wrapper for [`Doc`], because [`Editor`] only knows it as a
/// `Rc<dyn Document>`, and there is currently no way to have an `RwSignal<Rc<Doc>>` and
/// an `RwSignal<Rc<dyn Document>>`.
///
// FIXME: This could possibly be swapped with a generic impl?
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DocSignal {
    // TODO: replace with ReadSignal once that impls `track`
    inner: RwSignal<Rc<dyn Document>>,
}
impl DocSignal {
    pub fn get(&self) -> Rc<Doc> {
        let doc = self.inner.get();
        (doc as Rc<dyn ::std::any::Any>)
            .downcast()
            .expect("doc is not Rc<Doc>")
    }

    pub fn try_get_untracked(&self) -> Option<Rc<Doc>> {
        let doc = self.inner.try_get_untracked()?;
        (doc as Rc<dyn ::std::any::Any>).downcast().ok()
    }

    pub fn get_untracked(&self) -> Rc<Doc> {
        let doc = self.inner.get_untracked();
        (doc as Rc<dyn ::std::any::Any>)
            .downcast()
            .expect("doc is not Rc<Doc>")
    }

    pub fn with<O>(&self, f: impl FnOnce(&Rc<Doc>) -> O) -> O {
        self.inner.with(|doc| {
            let doc = doc.clone();
            let doc: Rc<Doc> = (doc as Rc<dyn ::std::any::Any>)
                .downcast()
                .expect("doc is not Rc<Doc>");
            f(&doc)
        })
    }

    pub fn with_untracked<O>(&self, f: impl FnOnce(&Rc<Doc>) -> O) -> O {
        self.inner.with_untracked(|doc| {
            let doc = doc.clone();
            let doc: Rc<Doc> = (doc as Rc<dyn ::std::any::Any>)
                .downcast()
                .expect("doc is not Rc<Doc>");
            f(&doc)
        })
    }

    pub fn track(&self) {
        self.inner.track();
    }
}

/// Checks if completion should be triggered if the received command
/// is one that inserts whitespace or deletes whitespace
fn show_completion(
    cmd: &EditCommand,
    doc: &Rope,
    deltas: &[(Rope, RopeDelta, InvalLines)],
) -> bool {
    match cmd {
        EditCommand::DeleteBackward
        | EditCommand::DeleteForward
        | EditCommand::DeleteWordBackward
        | EditCommand::DeleteWordForward
        | EditCommand::DeleteForwardAndInsert => {
            let start = match deltas.first().and_then(|delta| delta.1.els.first()) {
                Some(lapce_xi_rope::DeltaElement::Copy(_, start)) => *start,
                _ => 0,
            };

            let end = match deltas.first().and_then(|delta| delta.1.els.get(1)) {
                Some(lapce_xi_rope::DeltaElement::Copy(end, _)) => *end,
                _ => 0,
            };

            if start > 0 && end > start {
                !doc.slice_to_cow(start..end)
                    .chars()
                    .all(|c| c.is_whitespace() || c.is_ascii_whitespace())
            } else {
                true
            }
        }
        _ => false,
    }
}

fn show_inline_completion(cmd: &EditCommand) -> bool {
    matches!(
        cmd,
        EditCommand::DeleteBackward
            | EditCommand::DeleteForward
            | EditCommand::DeleteWordBackward
            | EditCommand::DeleteWordForward
            | EditCommand::DeleteForwardAndInsert
            | EditCommand::IndentLine
            | EditCommand::InsertMode
    )
}

// TODO(minor): Should we just put this on view, since it only requires those values?
fn folded_visual_ranges(
    folded: &gutter::FoldedRanges,
    mut vline_of_line: impl FnMut(usize) -> usize,
) -> Vec<Range<usize>> {
    let mut ranges: Vec<_> = folded
        .0
        .iter()
        .filter_map(|range| {
            let start_line = range.start.line as usize + 1;
            let end_line = range.end.line as usize;
            if start_line >= end_line {
                return None;
            }
            let start = vline_of_line(start_line);
            let end = vline_of_line(end_line);
            (start < end).then_some(start..end)
        })
        .collect();
    ranges.sort_by_key(|range| (range.start, range.end));

    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(previous) = merged.last_mut()
            && range.start <= previous.end
        {
            previous.end = previous.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}

fn visible_vline_for_raw(raw_vline: usize, folded: &[Range<usize>]) -> usize {
    let mut hidden_before = 0;
    for range in folded {
        if raw_vline < range.start {
            break;
        }
        if raw_vline < range.end {
            return range.start.saturating_sub(hidden_before);
        }
        hidden_before += range.end - range.start;
    }
    raw_vline.saturating_sub(hidden_before)
}

fn raw_vline_for_visible(visible_vline: usize, folded: &[Range<usize>]) -> usize {
    let mut hidden_before = 0;
    for range in folded {
        let visible_start = range.start.saturating_sub(hidden_before);
        if visible_vline < visible_start {
            break;
        }
        hidden_before += range.end - range.start;
    }
    visible_vline + hidden_before
}

#[cfg(test)]
mod folding_visual_line_tests {
    use super::*;

    #[test]
    fn maps_compact_viewport_lines_to_and_from_source_lines() {
        let folded = vec![2..6, 8..10];
        let visible_to_raw: Vec<_> = (0..7)
            .map(|visible| raw_vline_for_visible(visible, &folded))
            .collect();
        assert_eq!(visible_to_raw, vec![0, 1, 6, 7, 10, 11, 12]);

        let raw_to_visible: Vec<_> = [0, 1, 2, 5, 6, 7, 8, 9, 10, 11]
            .into_iter()
            .map(|raw| visible_vline_for_raw(raw, &folded))
            .collect();
        assert_eq!(raw_to_visible, vec![0, 1, 2, 2, 2, 3, 4, 4, 4, 5]);
    }

    #[test]
    fn merges_overlapping_folded_visual_ranges() {
        let folded = gutter::FoldedRanges(vec![
            gutter::FoldedRange {
                start: gutter::FoldingPosition {
                    line: 1,
                    character: None,
                },
                end: gutter::FoldingPosition {
                    line: 6,
                    character: None,
                },
            },
            gutter::FoldedRange {
                start: gutter::FoldingPosition {
                    line: 3,
                    character: None,
                },
                end: gutter::FoldingPosition {
                    line: 8,
                    character: None,
                },
            },
        ]);
        assert_eq!(folded_visual_ranges(&folded, |line| line), vec![2..8]);
    }
}

pub(crate) fn compute_screen_lines(
    config: ReadSignal<Arc<SparrowConfig>>,
    base: RwSignal<ScreenLinesBase>,
    view_kind: ReadSignal<EditorViewKind>,
    doc: &Doc,
    lines: &Lines,
    text_prov: impl TextLayoutProvider + Clone,
    config_id: ConfigId,
) -> ScreenLines {
    // TODO: this should probably be a get since we need to depend on line-height
    let config = config.get();
    let line_height = config.editor.line_height();

    let (y0, y1) = base
        .with_untracked(|base| (base.active_viewport.y0, base.active_viewport.y1));
    // Get the start and end (visual) lines that are visible in the viewport
    let min_vline = VLine((y0 / line_height as f64).floor() as usize);
    let max_vline = VLine((y1 / line_height as f64).ceil() as usize);

    let cache_rev = doc.cache_rev.get();
    lines.check_cache_rev(cache_rev);
    // TODO(minor): we don't really need to depend on various subdetails that aren't affecting how
    // the screen lines are set up, like the title of a scratch document.
    doc.content.track();
    doc.loaded.track();

    let view_kind = view_kind.get();
    let folded_ranges = match &view_kind {
        EditorViewKind::Normal => doc.folding_ranges.get().get_folded_range(),
        EditorViewKind::Diff(_) => gutter::FoldedRanges::default(),
    };
    let folded_vlines = folded_visual_ranges(&folded_ranges, |line| {
        lines.vline_of_line(&text_prov, line).get()
    });
    let raw_min_vline = raw_vline_for_visible(min_vline.get(), &folded_vlines);

    let min_info = once_cell::sync::Lazy::new(|| {
        lines
            .iter_vlines(text_prov.clone(), false, VLine(raw_min_vline))
            .next()
    });

    match view_kind {
        EditorViewKind::Normal => {
            let mut rvlines = Vec::new();
            let mut info = HashMap::new();

            let Some(min_info) = *min_info else {
                return ScreenLines {
                    lines: Rc::new(rvlines),
                    info: Rc::new(info),
                    diff_sections: None,
                    base,
                };
            };

            let count = max_vline.get() - min_vline.get();
            let iter = lines.iter_rvlines_init(
                text_prov.clone(),
                cache_rev,
                config_id,
                min_info.rvline,
                false,
            );

            let mut visible_count = 0;
            for vline_info in iter {
                if folded_ranges.contains_line(vline_info.rvline.line as u32) {
                    continue;
                }

                let raw_vline =
                    lines.vline_of_rvline(&text_prov, vline_info.rvline).get();
                let visible_vline = visible_vline_for_raw(raw_vline, &folded_vlines);
                if visible_vline < min_vline.get() {
                    continue;
                }
                if visible_vline >= max_vline.get() || visible_count >= count {
                    break;
                }

                rvlines.push(vline_info.rvline);
                visible_count += 1;

                let vline_y = visible_vline * line_height;
                let line_y = vline_y - vline_info.rvline.line_index * line_height;

                // Add the information to make it cheap to get in the future.
                // This y positions are shifted by the baseline y0
                info.insert(
                    vline_info.rvline,
                    LineInfo {
                        y: line_y as f64 - y0,
                        vline_y: vline_y as f64 - y0,
                        vline_info,
                    },
                );
            }

            ScreenLines {
                lines: Rc::new(rvlines),
                info: Rc::new(info),
                diff_sections: None,
                base,
            }
        }
        EditorViewKind::Diff(diff_info) => {
            // TODO: let lines in diff view be wrapped, possibly screen_lines should be impl'd
            // on DiffEditorData

            let mut y_idx = 0;
            let mut rvlines = Vec::new();
            let mut info = HashMap::new();
            let mut diff_sections = Vec::new();
            let mut last_change: Option<&DiffLines> = None;
            let mut changes = diff_info.changes.iter().peekable();
            let is_right = diff_info.is_right;

            let line_y = |info: VLineInfo<()>, vline_y: usize| -> usize {
                vline_y.saturating_sub(info.rvline.line_index * line_height)
            };

            while let Some(change) = changes.next() {
                match (is_right, change) {
                    (true, DiffLines::Left(range)) => {
                        if let Some(DiffLines::Right(_)) = changes.peek() {
                        } else {
                            let len = range.len();
                            diff_sections.push(DiffSection {
                                y_idx,
                                height: len,
                                kind: DiffSectionKind::NoCode,
                            });
                            y_idx += len;
                        }
                    }
                    (false, DiffLines::Right(range)) => {
                        let len = if let Some(DiffLines::Left(r)) = last_change {
                            range.len() - r.len().min(range.len())
                        } else {
                            range.len()
                        };
                        if len > 0 {
                            diff_sections.push(DiffSection {
                                y_idx,
                                height: len,
                                kind: DiffSectionKind::NoCode,
                            });
                            y_idx += len;
                        }
                    }
                    (true, DiffLines::Right(range))
                    | (false, DiffLines::Left(range)) => {
                        // TODO: count vline count in the range instead
                        let height = range.len();

                        diff_sections.push(DiffSection {
                            y_idx,
                            height,
                            kind: if is_right {
                                DiffSectionKind::Added
                            } else {
                                DiffSectionKind::Removed
                            },
                        });

                        let initial_y_idx = y_idx;
                        // Mopve forward by the count given.
                        y_idx += height;

                        if y_idx < min_vline.get() {
                            if is_right && let Some(DiffLines::Left(r)) = last_change
                            {
                                // TODO: count vline count in the other editor since this is skipping an amount dependent on those vlines
                                let len = r.len() - r.len().min(range.len());
                                if len > 0 {
                                    diff_sections.push(DiffSection {
                                        y_idx,
                                        height: len,
                                        kind: DiffSectionKind::NoCode,
                                    });
                                    y_idx += len;
                                }
                            };
                            last_change = Some(change);
                            continue;
                        }

                        let start_rvline =
                            lines.rvline_of_line(&text_prov, range.start);

                        // TODO: this wouldn't need to produce vlines if screen lines didn't
                        // require them.
                        let iter = lines
                            .iter_rvlines_init(
                                &text_prov,
                                cache_rev,
                                config_id,
                                start_rvline,
                                false,
                            )
                            .take_while(|vline_info| {
                                vline_info.rvline.line < range.end
                            })
                            .enumerate();
                        for (i, rvline_info) in iter {
                            let rvline = rvline_info.rvline;
                            if initial_y_idx + i < min_vline.0 {
                                continue;
                            }

                            rvlines.push(rvline);
                            let vline_y = (initial_y_idx + i) * line_height;
                            info.insert(
                                rvline,
                                LineInfo {
                                    y: line_y(rvline_info, vline_y) as f64 - y0,
                                    vline_y: vline_y as f64 - y0,
                                    vline_info: rvline_info,
                                },
                            );

                            if initial_y_idx + i > max_vline.0 {
                                break;
                            }
                        }

                        if is_right && let Some(DiffLines::Left(r)) = last_change {
                            // TODO: count vline count in the other editor since this is skipping an amount dependent on those vlines
                            let len = r.len() - r.len().min(range.len());
                            if len > 0 {
                                diff_sections.push(DiffSection {
                                    y_idx,
                                    height: len,
                                    kind: DiffSectionKind::NoCode,
                                });
                                y_idx += len;
                            }
                        };
                    }
                    (_, DiffLines::Both(bothinfo)) => {
                        let start = if is_right {
                            bothinfo.right.start
                        } else {
                            bothinfo.left.start
                        };
                        let len = bothinfo.right.len();
                        let diff_height = len
                            - bothinfo
                                .skip
                                .as_ref()
                                .map(|skip| skip.len().saturating_sub(1))
                                .unwrap_or(0);
                        if y_idx + diff_height < min_vline.get() {
                            y_idx += diff_height;
                            last_change = Some(change);
                            continue;
                        }

                        let start_rvline = lines.rvline_of_line(&text_prov, start);

                        let mut iter = lines
                            .iter_rvlines_init(
                                &text_prov,
                                cache_rev,
                                config_id,
                                start_rvline,
                                false,
                            )
                            .peekable();
                        while let Some(rvline_info) = iter.next() {
                            let line = rvline_info.rvline.line;

                            if line >= start + len {
                                break;
                            }

                            // Skip over the lines
                            if let Some(skip) = bothinfo.skip.as_ref()
                                && Some(skip.start) == line.checked_sub(start)
                            {
                                y_idx += 1;

                                // restart iterator after the skip
                                let start_rvline = lines
                                    .rvline_of_line(&text_prov, start + skip.end);

                                iter = lines
                                    .iter_rvlines_init(
                                        &text_prov,
                                        cache_rev,
                                        config_id,
                                        start_rvline,
                                        false,
                                    )
                                    .peekable();

                                continue;
                            }

                            // Add the vline if it is within view
                            if y_idx >= min_vline.get() {
                                rvlines.push(rvline_info.rvline);
                                let vline_y = y_idx * line_height;
                                info.insert(
                                    rvline_info.rvline,
                                    LineInfo {
                                        y: line_y(rvline_info, vline_y) as f64 - y0,
                                        vline_y: vline_y as f64 - y0,
                                        vline_info: rvline_info,
                                    },
                                );
                            }

                            y_idx += 1;

                            if y_idx - 1 > max_vline.get() {
                                break;
                            }
                        }
                    }
                }
                last_change = Some(change);
            }
            ScreenLines {
                lines: Rc::new(rvlines),
                info: Rc::new(info),
                diff_sections: Some(Rc::new(diff_sections)),
                base,
            }
        }
    }
}

fn parse_hover_resp(
    hover: lsp_types::Hover,
    config: &SparrowConfig,
) -> Vec<MarkdownContent> {
    match hover.contents {
        HoverContents::Scalar(text) => match text {
            MarkedString::String(text) => parse_markdown(&text, 1.8, config),
            MarkedString::LanguageString(code) => parse_markdown(
                &format!("```{}\n{}\n```", code.language, code.value),
                1.8,
                config,
            ),
        },
        HoverContents::Array(array) => array
            .into_iter()
            .map(|t| from_marked_string(t, config))
            .rev()
            .reduce(|mut contents, more| {
                contents.push(MarkdownContent::Separator);
                contents.extend(more);
                contents
            })
            .unwrap_or_default(),
        HoverContents::Markup(content) => match content.kind {
            MarkupKind::PlainText => from_plaintext(&content.value, 1.8, config),
            MarkupKind::Markdown => parse_markdown(&content.value, 1.8, config),
        },
    }
}

#[derive(Debug)]
enum FindHintRs {
    NoMatchBreak,
    NoMatchContinue { pre_hint_len: u32 },
    MatchWithoutLocation,
    Match(Location),
}

fn find_hint(mut pre_hint_len: u32, index: u32, hint: &InlayHint) -> FindHintRs {
    use FindHintRs::*;
    match &hint.label {
        InlayHintLabel::String(text) => {
            let actual_col = pre_hint_len + hint.position.character;
            let actual_col_end = actual_col + (text.len() as u32);
            if actual_col > index {
                NoMatchBreak
            } else if actual_col <= index && index < actual_col_end {
                MatchWithoutLocation
            } else {
                pre_hint_len += text.len() as u32;
                NoMatchContinue { pre_hint_len }
            }
        }
        InlayHintLabel::LabelParts(parts) => {
            for part in parts {
                let actual_col = pre_hint_len + hint.position.character;
                let actual_col_end = actual_col + part.value.len() as u32;
                if index < actual_col {
                    return NoMatchBreak;
                } else if actual_col <= index && index < actual_col_end {
                    if let Some(location) = &part.location {
                        return Match(location.clone());
                    } else {
                        return MatchWithoutLocation;
                    }
                } else {
                    pre_hint_len += part.value.len() as u32;
                }
            }
            NoMatchContinue { pre_hint_len }
        }
    }
}
