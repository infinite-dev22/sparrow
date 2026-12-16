pub(crate) mod pubdev;
mod yaml;
pub(crate) mod yaml_schema;
use std::{
    borrow::Cow,
    cell::RefCell,
    cmp::Ordering,
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{self, AtomicUsize},
    },
    time::Duration,
};

use floem::{
    ViewId,
    action::{TimerToken, exec_after},
    ext_event::create_ext_action,
    keyboard::Modifiers,
    peniko::Color,
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, batch,
    },
    text::{Attrs, AttrsList, FamilyOwned, TextLayout},
    views::editor::{
        CursorInfo, Editor, EditorStyle,
        actions::CommonAction,
        command::{Command, CommandExecuted},
        id::EditorId,
        layout::{LineExtraStyle, TextLayoutLine},
        phantom_text::{PhantomText, PhantomTextKind, PhantomTextLine},
        text::{Document, DocumentPhantom, PreeditData, Styling},
        view::{ScreenLines, ScreenLinesBase},
    },
};
use itertools::Itertools;
use lapce_xi_rope::{
    Interval, Rope, RopeDelta, Transformer,
    spans::{Spans, SpansBuilder},
};
use lsp_types::{
    CodeActionOrCommand, CodeLens, Diagnostic, DiagnosticSeverity, InlayHint,
    InlayHintLabel, TextEdit,
};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use sparrow_core::{
    buffer::{
        Buffer, InvalLines,
        diff::{DiffLines, rope_diff},
        rope_text::RopeText,
    },
    char_buffer::CharBuffer,
    command::EditCommand,
    cursor::{Cursor, CursorAffinity},
    editor::{Action, EditConf, EditType},
    indent::IndentStyle,
    language::SparrowLanguage,
    line_ending::LineEnding,
    mode::MotionMode,
    register::Register,
    rope_text_pos::RopeTextPosition,
    selection::{InsertDrift, Selection},
    style::line_styles,
    syntax::{BracketParser, Syntax, edit::SyntaxEdit},
    word::{CharClassification, WordCursor, get_char_property},
};
use sparrow_rpc::{
    buffer::BufferId,
    plugin::PluginId,
    proxy::ProxyResponse,
    style::{LineStyle, LineStyles, Style},
};

use crate::{
    command::{CommandKind, InternalCommand, SparrowCommand},
    config::{SparrowConfig, color::SparrowColor},
    editor::{EditorData, compute_screen_lines, gutter::FoldingRanges},
    find::{Find, FindProgress, FindResult},
    history::DocumentHistory,
    keypress::KeyPressFocus,
    main_split::Editors,
    panel::kind::PanelKind,
    window_tab::{CommonData, Focus},
    workspace::SparrowWorkspace,
};

type SaveCompletion = Rc<RefCell<Option<Box<dyn FnOnce(Result<(), String>)>>>>;

#[derive(Clone, Debug)]
pub struct DiagnosticData {
    pub expanded: RwSignal<bool>,
    pub diagnostics: RwSignal<im::Vector<Diagnostic>>,
    pub diagnostics_span: RwSignal<Spans<Diagnostic>>,
}

impl DiagnosticData {
    /// A language server update must not erase local YAML parser diagnostics.
    pub(crate) fn set_external(
        &self,
        external: impl IntoIterator<Item = Diagnostic>,
    ) {
        let builtin = self
            .diagnostics
            .get_untracked()
            .into_iter()
            .filter(yaml::is_builtin);
        self.diagnostics.set(
            external
                .into_iter()
                .chain(builtin)
                .sorted_by_key(|diagnostic| diagnostic.range.start)
                .collect(),
        );
    }
    fn set_yaml(&self, diagnostics: Vec<Diagnostic>) {
        let external = self
            .diagnostics
            .get_untracked()
            .into_iter()
            .filter(|d| !yaml::is_builtin(d));
        self.diagnostics.set(
            external
                .chain(diagnostics)
                .sorted_by_key(|diagnostic| diagnostic.range.start)
                .collect(),
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorDiagnostic {
    pub range: Option<(usize, usize)>,
    pub diagnostic: Diagnostic,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct DocHistory {
    pub path: PathBuf,
    pub version: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum DocContent {
    /// A file at some location. This can be a remote path.
    File { path: PathBuf, read_only: bool },
    /// A local document, which doesn't need to be sync to the disk.
    Local,
    /// A document of an old version in the source control
    History(DocHistory),
    /// A new file which doesn't exist in the file system
    Scratch { id: BufferId, name: String },
}

impl DocContent {
    pub fn is_local(&self) -> bool {
        matches!(self, DocContent::Local)
    }

    pub fn is_file(&self) -> bool {
        matches!(self, DocContent::File { .. })
    }

    pub fn read_only(&self) -> bool {
        match self {
            DocContent::File { read_only, .. } => *read_only,
            DocContent::Local => false,
            DocContent::History(_) => true,
            DocContent::Scratch { .. } => false,
        }
    }

    pub fn path(&self) -> Option<&PathBuf> {
        match self {
            DocContent::File { path, .. } => Some(path),
            DocContent::Local => None,
            DocContent::History(_) => None,
            DocContent::Scratch { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DocInfo {
    pub workspace: SparrowWorkspace,
    pub path: PathBuf,
    pub scroll_offset: (f64, f64),
    pub cursor_offset: usize,
}

/// (Offset -> (Plugin the code actions are from, Code Actions))
pub type CodeActions =
    im::HashMap<usize, (PluginId, im::Vector<CodeActionOrCommand>)>;

pub type AllCodeLens = im::HashMap<usize, (PluginId, usize, im::Vector<CodeLens>)>;

#[derive(Clone, Debug)]
enum DocumentHighlightsStatus {
    Ready,
    Busy(usize),
}

pub struct DocumentHighlight {
    pub start: usize,
    pub end: usize,
    // lsp_type::DocumentHighlight has kind, but it's not used now
}

impl From<&DocumentHighlight> for sparrow_core::selection::SelRegion {
    fn from(value: &DocumentHighlight) -> Self {
        Self {
            start: value.start,
            end: value.end,
            horiz: None,
        }
    }
}

impl DocumentHighlight {
    pub fn find_for_offset(
        list: &[DocumentHighlight],
        offset: usize,
    ) -> Option<usize> {
        list.binary_search_by(|highlight| {
            if highlight.start > offset {
                Ordering::Greater
            } else if highlight.end < offset {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .ok()
    }

    pub(crate) fn adjacent_start(
        ranges: &[Self],
        offset: usize,
        backwards: bool,
    ) -> Option<usize> {
        let index = Self::find_for_offset(ranges, offset)?;
        let index = if backwards {
            index.checked_sub(1).unwrap_or(ranges.len() - 1)
        } else {
            (index + 1) % ranges.len()
        };
        Some(ranges[index].start)
    }

    fn from_lsp(
        buffer: &Buffer,
        highlights: Vec<lsp_types::DocumentHighlight>,
    ) -> Vec<Self> {
        let mut ranges = highlights
            .into_iter()
            .filter_map(|highlight| {
                let start = buffer.offset_of_position(&highlight.range.start);
                let end = buffer.offset_of_position(&highlight.range.end);
                (start < end
                    && buffer.offset_to_position(start) == highlight.range.start
                    && buffer.offset_to_position(end) == highlight.range.end)
                    .then_some(Self { start, end })
            })
            .collect::<Vec<_>>();
        ranges.sort_unstable_by_key(|range| (range.start, range.end));
        ranges.dedup_by_key(|range| range.start);
        ranges
    }
}

#[derive(Clone)]
pub struct Doc {
    pub scope: Scope,
    pub buffer_id: BufferId,
    pub content: RwSignal<DocContent>,
    pub cache_rev: RwSignal<u64>,
    /// Whether the buffer's content has been loaded/initialized into the buffer.
    pub loaded: RwSignal<bool>,
    pub buffer: RwSignal<Buffer>,
    pub syntax: RwSignal<Syntax>,
    semantic_styles: RwSignal<Option<Spans<Style>>>,
    /// Inlay hints for the document
    pub inlay_hints: RwSignal<Option<Spans<InlayHint>>>,
    /// Closing labels for Flutter/Dart widget trees
    pub closing_labels: RwSignal<Option<Vec<crate::dart::ClosingLabel>>>,
    pub(crate) method_separators: RwSignal<Option<(u64, Vec<usize>)>>,
    /// Current completion lens text, if any.
    /// This will be displayed even on views that are not focused.
    pub completion_lens: RwSignal<Option<String>>,
    /// (line, col)
    pub completion_pos: RwSignal<(usize, usize)>,

    /// Current inline completion text, if any.
    /// This will be displayed even on views that are not focused.
    pub inline_completion: RwSignal<Option<String>>,
    /// (line, col)
    pub inline_completion_pos: RwSignal<(usize, usize)>,

    /// (Offset -> (Plugin the code actions are from, Code Actions))
    pub code_actions: RwSignal<CodeActions>,

    pub code_lens: RwSignal<AllCodeLens>,

    pub folding_ranges: RwSignal<FoldingRanges>,

    /// Stores information about different versions of the document from source control.
    histories: RwSignal<im::HashMap<String, DocumentHistory>>,
    pub head_changes: RwSignal<im::Vector<DiffLines>>,
    head_changes_rev: RwSignal<Option<u64>>,

    line_styles: Rc<RefCell<LineStyles>>,
    pub parser: Rc<RefCell<BracketParser>>,

    /// A cache for the sticky headers which maps a line to the lines it should show in the header.
    pub sticky_headers: Rc<RefCell<HashMap<usize, Option<Vec<usize>>>>>,

    pub preedit: PreeditData,

    pub find_result: FindResult,

    /// The diagnostics for the document
    pub diagnostics: DiagnosticData,

    pub(crate) editors: Editors,
    pub common: Rc<CommonData>,

    autosave_timer: RwSignal<Option<TimerToken>>,
    disk_revision_stale: RwSignal<bool>,
    external_change_pending: RwSignal<Option<ExternalFileChangeNotification>>,

    get_highlights_status: RwSignal<DocumentHighlightsStatus>,
    pub highlights: RwSignal<Option<(u64, Vec<DocumentHighlight>)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExternalFileChangeAction {
    Unchanged,
    Reload,
    PreserveLocalAndNotify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExternalFileChangeNotification {
    Changed,
    Deleted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExternalFileDeleteAction {
    RemoveDocument,
    PreserveLocalAndNotify,
}

fn external_file_change_action(
    is_pristine: bool,
    content_matches: bool,
) -> ExternalFileChangeAction {
    if content_matches {
        ExternalFileChangeAction::Unchanged
    } else if is_pristine {
        ExternalFileChangeAction::Reload
    } else {
        ExternalFileChangeAction::PreserveLocalAndNotify
    }
}

fn should_notify_external_file_change(
    pending: Option<ExternalFileChangeNotification>,
    next: ExternalFileChangeNotification,
) -> bool {
    pending != Some(next)
}

pub(crate) fn external_file_delete_action(
    is_pristine: bool,
) -> ExternalFileDeleteAction {
    if is_pristine {
        ExternalFileDeleteAction::RemoveDocument
    } else {
        ExternalFileDeleteAction::PreserveLocalAndNotify
    }
}

impl Doc {
    pub fn new(
        cx: Scope,
        path: PathBuf,
        diagnostics: DiagnosticData,
        editors: Editors,
        common: Rc<CommonData>,
    ) -> Self {
        let syntax = Syntax::init(&path);
        let config = common.config.get_untracked();
        let read_only = matches!(
            common.workspace.kind,
            crate::workspace::SparrowWorkspaceType::Local
        ) && crate::dart::library_access::read_only(
            &path,
            common.workspace.path.as_deref(),
        );
        Doc {
            scope: cx,
            buffer_id: BufferId::next(),
            buffer: cx.create_rw_signal(Buffer::new("")),
            syntax: cx.create_rw_signal(syntax),
            line_styles: Rc::new(RefCell::new(HashMap::new())),
            parser: Rc::new(RefCell::new(BracketParser::new(
                String::new(),
                config.editor.bracket_pair_colorization,
                config.editor.bracket_colorization_limit,
            ))),
            semantic_styles: cx.create_rw_signal(None),
            inlay_hints: cx.create_rw_signal(None),
            closing_labels: cx.create_rw_signal(None),
            method_separators: cx.create_rw_signal(None),
            diagnostics,
            completion_lens: cx.create_rw_signal(None),
            completion_pos: cx.create_rw_signal((0, 0)),
            inline_completion: cx.create_rw_signal(None),
            inline_completion_pos: cx.create_rw_signal((0, 0)),
            cache_rev: cx.create_rw_signal(0),
            content: cx.create_rw_signal(DocContent::File { path, read_only }),
            loaded: cx.create_rw_signal(false),
            histories: cx.create_rw_signal(im::HashMap::new()),
            head_changes: cx.create_rw_signal(im::Vector::new()),
            head_changes_rev: cx.create_rw_signal(None),
            sticky_headers: Rc::new(RefCell::new(HashMap::new())),
            code_actions: cx.create_rw_signal(im::HashMap::new()),
            find_result: FindResult::new(cx),
            preedit: PreeditData::new(cx),
            editors,
            common,
            code_lens: cx.create_rw_signal(im::HashMap::new()),
            folding_ranges: cx.create_rw_signal(FoldingRanges::default()),
            autosave_timer: cx.create_rw_signal(None),
            disk_revision_stale: cx.create_rw_signal(false),
            external_change_pending: cx.create_rw_signal(None),
            get_highlights_status: cx
                .create_rw_signal(DocumentHighlightsStatus::Ready),
            highlights: cx.create_rw_signal(None),
        }
    }

    pub fn new_local(cx: Scope, editors: Editors, common: Rc<CommonData>) -> Doc {
        Self::new_content(cx, DocContent::Local, editors, common)
    }

    pub fn new_content(
        cx: Scope,
        content: DocContent,
        editors: Editors,
        common: Rc<CommonData>,
    ) -> Doc {
        let cx = cx.create_child();
        let config = common.config.get_untracked();
        Self {
            scope: cx,
            buffer_id: BufferId::next(),
            buffer: cx.create_rw_signal(Buffer::new("")),
            syntax: cx.create_rw_signal(Syntax::plaintext()),
            line_styles: Rc::new(RefCell::new(HashMap::new())),
            parser: Rc::new(RefCell::new(BracketParser::new(
                String::new(),
                config.editor.bracket_pair_colorization,
                config.editor.bracket_colorization_limit,
            ))),
            semantic_styles: cx.create_rw_signal(None),
            inlay_hints: cx.create_rw_signal(None),
            closing_labels: cx.create_rw_signal(None),
            method_separators: cx.create_rw_signal(None),
            diagnostics: DiagnosticData {
                expanded: cx.create_rw_signal(true),
                diagnostics: cx.create_rw_signal(im::Vector::new()),
                diagnostics_span: cx.create_rw_signal(SpansBuilder::new(0).build()),
            },
            completion_lens: cx.create_rw_signal(None),
            completion_pos: cx.create_rw_signal((0, 0)),
            inline_completion: cx.create_rw_signal(None),
            inline_completion_pos: cx.create_rw_signal((0, 0)),
            cache_rev: cx.create_rw_signal(0),
            content: cx.create_rw_signal(content),
            histories: cx.create_rw_signal(im::HashMap::new()),
            head_changes: cx.create_rw_signal(im::Vector::new()),
            head_changes_rev: cx.create_rw_signal(None),
            sticky_headers: Rc::new(RefCell::new(HashMap::new())),
            loaded: cx.create_rw_signal(true),
            find_result: FindResult::new(cx),
            code_actions: cx.create_rw_signal(im::HashMap::new()),
            preedit: PreeditData::new(cx),
            editors,
            common,
            code_lens: cx.create_rw_signal(im::HashMap::new()),
            folding_ranges: cx.create_rw_signal(FoldingRanges::default()),
            autosave_timer: cx.create_rw_signal(None),
            disk_revision_stale: cx.create_rw_signal(false),
            external_change_pending: cx.create_rw_signal(None),
            get_highlights_status: cx
                .create_rw_signal(DocumentHighlightsStatus::Ready),
            highlights: cx.create_rw_signal(None),
        }
    }

    pub fn new_history(
        cx: Scope,
        content: DocContent,
        editors: Editors,
        common: Rc<CommonData>,
    ) -> Doc {
        let config = common.config.get_untracked();
        let syntax = if let DocContent::History(history) = &content {
            Syntax::init(&history.path)
        } else {
            Syntax::plaintext()
        };
        Self {
            scope: cx,
            buffer_id: BufferId::next(),
            buffer: cx.create_rw_signal(Buffer::new("")),
            syntax: cx.create_rw_signal(syntax),
            line_styles: Rc::new(RefCell::new(HashMap::new())),
            parser: Rc::new(RefCell::new(BracketParser::new(
                String::new(),
                config.editor.bracket_pair_colorization,
                config.editor.bracket_colorization_limit,
            ))),
            semantic_styles: cx.create_rw_signal(None),
            inlay_hints: cx.create_rw_signal(None),
            closing_labels: cx.create_rw_signal(None),
            method_separators: cx.create_rw_signal(None),
            diagnostics: DiagnosticData {
                expanded: cx.create_rw_signal(true),
                diagnostics: cx.create_rw_signal(im::Vector::new()),
                diagnostics_span: cx.create_rw_signal(SpansBuilder::new(0).build()),
            },
            completion_lens: cx.create_rw_signal(None),
            completion_pos: cx.create_rw_signal((0, 0)),
            inline_completion: cx.create_rw_signal(None),
            inline_completion_pos: cx.create_rw_signal((0, 0)),
            cache_rev: cx.create_rw_signal(0),
            content: cx.create_rw_signal(content),
            sticky_headers: Rc::new(RefCell::new(HashMap::new())),
            loaded: cx.create_rw_signal(true),
            histories: cx.create_rw_signal(im::HashMap::new()),
            head_changes: cx.create_rw_signal(im::Vector::new()),
            head_changes_rev: cx.create_rw_signal(None),
            code_actions: cx.create_rw_signal(im::HashMap::new()),
            find_result: FindResult::new(cx),
            preedit: PreeditData::new(cx),
            editors,
            common,
            code_lens: cx.create_rw_signal(im::HashMap::new()),
            folding_ranges: cx.create_rw_signal(FoldingRanges::default()),
            autosave_timer: cx.create_rw_signal(None),
            disk_revision_stale: cx.create_rw_signal(false),
            external_change_pending: cx.create_rw_signal(None),
            get_highlights_status: cx
                .create_rw_signal(DocumentHighlightsStatus::Ready),
            highlights: cx.create_rw_signal(None),
        }
    }

    /// Create a styling instance for this doc
    pub fn styling(self: &Rc<Doc>) -> Rc<DocStyling> {
        Rc::new(DocStyling {
            config: self.common.config,
            doc: self.clone(),
        })
    }

    /// Create an [`Editor`] instance from this [`Doc`]. Note that this needs to be registered
    /// appropriately to create the [`EditorData`] and such.
    pub fn create_editor(
        self: &Rc<Doc>,
        cx: Scope,
        id: EditorId,
        is_local: bool,
    ) -> Editor {
        let common = &self.common;
        let config = common.config.get_untracked();
        let modal = config.core.modal && !is_local;

        let register = common.register;
        // TODO: we could have these Rcs created once and stored somewhere, maybe on
        // common, to avoid recreating them everytime.
        let cursor_info = CursorInfo {
            blink_interval: Rc::new(move || config.editor.blink_interval()),
            blink_timer: common.window_common.cursor_blink_timer,
            hidden: common.window_common.hide_cursor,
            should_blink: Rc::new(should_blink(common.focus, common.keyboard_focus)),
        };
        let mut editor =
            Editor::new_direct(cx, id, self.clone(), self.styling(), modal);

        editor.register = register;
        editor.cursor_info = cursor_info;
        editor.ime_allowed = common.window_common.ime_allowed;

        editor.recreate_view_effects();

        editor
    }

    fn editor_data(&self, id: EditorId) -> Option<EditorData> {
        self.editors.editor_untracked(id)
    }

    pub fn syntax(&self) -> ReadSignal<Syntax> {
        self.syntax.read_only()
    }

    pub fn set_syntax(&self, syntax: Syntax) {
        batch(|| {
            self.syntax.set(syntax);
            if self.semantic_styles.with_untracked(|s| s.is_none()) {
                self.clear_style_cache();
            }
            self.clear_sticky_headers_cache();
        });
        self.queue_yaml_lint();
    }

    /// Set the syntax highlighting this document should use.
    pub fn set_language(&self, language: SparrowLanguage) {
        self.syntax.set(Syntax::from_language(language));
        self.queue_yaml_lint();
    }

    pub fn find(&self) -> &Find {
        &self.common.find
    }

    /// Whether or not the underlying buffer is loaded
    pub fn loaded(&self) -> bool {
        self.loaded.get_untracked()
    }

    //// Initialize the content with some text, this marks the document as loaded.
    pub fn init_content(&self, content: Rope) {
        batch(|| {
            self.syntax.with_untracked(|syntax| {
                self.buffer.update(|buffer| {
                    buffer.init_content(content);
                    buffer.detect_indent(|| {
                        IndentStyle::from_str(syntax.language.indent_unit())
                    });
                });
            });
            self.loaded.set(true);
            self.on_update(None);
            self.init_parser();
            self.init_diagnostics();
            self.retrieve_head();
        });
    }

    fn init_parser(&self) {
        let code = self.buffer.get_untracked().to_string();
        self.syntax.with_untracked(|syntax| {
            if syntax.styles.is_some() {
                self.parser.borrow_mut().update_code(
                    code,
                    &self.buffer.get_untracked(),
                    Some(syntax),
                );
            } else {
                self.parser.borrow_mut().update_code(
                    code,
                    &self.buffer.get_untracked(),
                    None,
                );
            }
        });
    }

    /// Reload the document's content, and is what you should typically use when you want to *set*
    /// an existing document's content.
    pub fn reload(&self, content: Rope, set_pristine: bool) {
        // self.code_actions.clear();
        // self.inlay_hints = None;
        if set_pristine {
            self.external_change_pending.set(None);
        }
        let delta = self
            .buffer
            .try_update(|buffer| buffer.reload(content, set_pristine))
            .unwrap();
        self.update_after_deltas(&[delta], crate::workspace_undo::ChangeKind::Other);
    }

    pub fn handle_file_changed(&self, content: Rope) {
        let content_matches = self.buffer.with_untracked(|buffer| {
            let current = buffer.text();
            current.len() == content.len()
                && current
                    .iter_chunks(..)
                    .flat_map(str::bytes)
                    .eq(content.iter_chunks(..).flat_map(str::bytes))
        });

        match external_file_change_action(self.is_pristine(), content_matches) {
            ExternalFileChangeAction::Unchanged => {
                self.external_change_pending.set(None);
            }
            ExternalFileChangeAction::Reload => {
                self.external_change_pending.set(None);
                self.reload(content, true);
            }
            ExternalFileChangeAction::PreserveLocalAndNotify => {
                self.notify_external_file_change(false);
            }
        }
    }

    pub fn handle_file_deleted(&self) {
        if !self.is_pristine() {
            self.notify_external_file_change(true);
        }
    }

    fn notify_external_file_change(&self, deleted: bool) {
        let notification = if deleted {
            ExternalFileChangeNotification::Deleted
        } else {
            ExternalFileChangeNotification::Changed
        };
        if !should_notify_external_file_change(
            self.external_change_pending.get_untracked(),
            notification,
        ) {
            return;
        }
        self.external_change_pending.set(Some(notification));
        if let Some(path) = self
            .content
            .with_untracked(|content| content.path().cloned())
        {
            self.common
                .internal_command
                .send(InternalCommand::ExternalFileChangeConflict { path, deleted });
        }
    }

    pub fn do_insert(
        &self,
        cursor: &mut Cursor,
        s: &str,
        config: &SparrowConfig,
    ) -> Vec<(Rope, RopeDelta, InvalLines)> {
        if self.content.with_untracked(|c| c.read_only()) {
            return Vec::new();
        }

        let old_cursor = cursor.mode.clone();
        let deltas = self.syntax.with_untracked(|syntax| {
            self.buffer
                .try_update(|buffer| {
                    Action::insert(
                        cursor,
                        buffer,
                        s,
                        &|buffer, c, offset| {
                            syntax_prev_unmatched(buffer, syntax, c, offset)
                        },
                        config.editor.auto_closing_matching_pairs,
                        config.editor.auto_surround,
                    )
                })
                .unwrap()
        });
        // Keep track of the change in the cursor mode for undo/redo
        self.buffer.update(|buffer| {
            buffer.set_cursor_before(old_cursor);
            buffer.set_cursor_after(cursor.mode.clone());
        });
        self.apply_deltas_with_kind(
            &deltas,
            crate::workspace_undo::ChangeKind::Insert,
        );
        deltas
    }

    pub fn do_raw_edit(
        &self,
        edits: &[(impl AsRef<Selection>, &str)],
        edit_type: EditType,
    ) -> Option<(Rope, RopeDelta, InvalLines)> {
        if self.content.with_untracked(|c| c.read_only()) {
            return None;
        }

        let unchanged = self.buffer.with_untracked(|buffer| {
            edits.iter().all(|(selection, text)| {
                selection.as_ref().regions().iter().all(|region| {
                    buffer.slice_to_cow(region.min()..region.max()).as_ref() == *text
                })
            })
        });
        if unchanged {
            return None;
        }
        let (text, delta, inval_lines) = self
            .buffer
            .try_update(|buffer| buffer.edit(edits, edit_type))
            .unwrap();
        self.apply_deltas_with_kind(
            &[(text.clone(), delta.clone(), inval_lines.clone())],
            crate::workspace_undo::ChangeKind::from_edit_type(edit_type),
        );
        Some((text, delta, inval_lines))
    }

    pub fn do_edit(
        &self,
        cursor: &mut Cursor,
        cmd: &EditCommand,
        modal: bool,
        register: &mut Register,
        smart_tab: bool,
    ) -> Vec<(Rope, RopeDelta, InvalLines)> {
        self.edit_with_paste(cursor, cmd, modal, register, smart_tab, None)
    }

    pub(crate) fn edit_with_paste(
        &self,
        cursor: &mut Cursor,
        cmd: &EditCommand,
        modal: bool,
        register: &mut Register,
        smart_tab: bool,
        paste: Option<&str>,
    ) -> Vec<(Rope, RopeDelta, InvalLines)> {
        if self.content.with_untracked(|c| c.read_only())
            && !cmd.not_changing_buffer()
        {
            return Vec::new();
        }

        let mut clipboard = crate::clipboard_history::EditorClipboard {
            system: floem::views::editor::text::SystemClipboard::new(),
            history: (matches!(
                cmd,
                EditCommand::ClipboardCopy | EditCommand::ClipboardCut
            ) && !self.content.with_untracked(DocContent::is_local))
            .then_some(&self.common.clipboard_history),
            paste,
        };
        let kind = crate::workspace_undo::ChangeKind::command(cmd, cursor);
        let old_cursor = cursor.mode.clone();
        let deltas = self.syntax.with_untracked(|syntax| {
            self.buffer
                .try_update(|buffer| {
                    if *cmd == EditCommand::NormalizeLineEndings
                        && !needs_line_ending_normalization(buffer)
                    {
                        return Vec::new();
                    }
                    Action::do_edit(
                        cursor,
                        buffer,
                        cmd,
                        &mut clipboard,
                        register,
                        EditConf {
                            comment_token: syntax.language.comment_token(),
                            modal,
                            smart_tab,
                            keep_indent: true,
                            auto_indent: true,
                        },
                    )
                })
                .unwrap()
        });

        if !deltas.is_empty() {
            self.buffer.update(|buffer| {
                buffer.set_cursor_before(old_cursor);
                buffer.set_cursor_after(cursor.mode.clone());
            });
            self.apply_deltas_with_kind(&deltas, kind);
        }

        deltas
    }

    pub(crate) fn apply_deltas_with_kind(
        &self,
        deltas: &[(Rope, RopeDelta, InvalLines)],
        kind: crate::workspace_undo::ChangeKind,
    ) {
        self.update_after_deltas(deltas, kind);
        if let Some(offset) =
            last_delta_offset(deltas.iter().map(|(_, delta, _)| delta))
            && let Some(path) = self
                .content
                .with_untracked(|content| content.path().cloned())
        {
            let position =
                self.buffer.with_untracked(|b| b.offset_to_position(offset));
            self.common
                .recent_locations
                .update(|locations| locations.edit(path.clone(), position));
            self.common.last_edit.set(Some((path, position)));
        }
    }

    fn update_after_deltas(
        &self,
        deltas: &[(Rope, RopeDelta, InvalLines)],
        kind: crate::workspace_undo::ChangeKind,
    ) {
        if self.content.with_untracked(|c| c.is_file()) {
            self.common.workspace_undo.borrow_mut().observe(
                self.buffer_id,
                kind,
                deltas.len(),
                self.rev(),
            );
        }
        let rev = self.rev() - deltas.len() as u64;
        batch(|| {
            for (i, (_, delta, inval)) in deltas.iter().enumerate() {
                self.update_styles(delta);
                self.update_inlay_hints(delta);
                self.update_diagnostics(delta);
                self.update_completion_lens(delta);
                self.update_find_result(delta);
                if let DocContent::File { path, .. } = self.content.get_untracked() {
                    self.update_file_markers(delta, &path, &inval.old_text);
                    self.common.proxy.update(
                        path,
                        delta.clone(),
                        rev + i as u64 + 1,
                    );
                }
            }
        });

        // TODO(minor): We could avoid this potential allocation since most apply_delta callers are actually using a Vec
        // which we could reuse.
        // We use a smallvec because there is unlikely to be more than a couple of deltas
        let edits: SmallVec<[SyntaxEdit; 3]> = deltas
            .iter()
            .map(|(before_text, delta, _)| {
                SyntaxEdit::from_delta(before_text, delta.clone())
            })
            .collect();
        self.on_update(Some(edits));
    }

    pub fn is_pristine(&self) -> bool {
        !self.disk_revision_stale.get_untracked()
            && self.buffer.with_untracked(|b| b.is_pristine())
    }

    /// Get the buffer's current revision. This is used to track whether the buffer has changed.
    pub fn rev(&self) -> u64 {
        self.buffer.with_untracked(|b| b.rev())
    }

    /// Get the buffer's line-ending.
    /// Note: this may not be the same as what the actual line endings in the file are, rather this
    /// is what the line-ending is set to (and what it will be saved as).
    pub fn line_ending(&self) -> LineEnding {
        self.buffer.with_untracked(|b| b.line_ending())
    }

    fn on_update(&self, edits: Option<SmallVec<[SyntaxEdit; 3]>>) {
        batch(|| {
            self.trigger_syntax_change(edits);
            self.queue_yaml_lint();
            self.trigger_head_change();
            self.check_auto_save();
            self.get_inlay_hints();
            self.find_result.reset();
            self.get_semantic_styles();
            self.do_bracket_colorization();
            self.clear_code_actions();
            self.clear_style_cache();
            self.get_code_lens();
            self.get_folding_range();
        });
    }

    fn queue_yaml_lint(&self) {
        if self.syntax.with_untracked(|s| s.language) != SparrowLanguage::Yaml {
            if self
                .diagnostics
                .diagnostics
                .with_untracked(|d| d.iter().any(yaml::is_builtin))
            {
                self.diagnostics.set_yaml(vec![]);
                self.init_diagnostics();
            }
            return;
        }
        if !self.loaded() {
            return;
        }
        let revision = self.rev();
        let doc = self.clone();
        exec_after(Duration::from_millis(150), move |_| {
            if doc
                .buffer
                .try_with_untracked(|b| b.as_ref().map(|b| b.rev()))
                != Some(revision)
                || doc
                    .syntax
                    .try_with_untracked(|s| s.as_ref().map(|s| s.language))
                    != Some(SparrowLanguage::Yaml)
            {
                return;
            }
            let text = doc.buffer.with_untracked(|b| b.to_string());
            let path = doc.content.with_untracked(|c| c.path().cloned());
            let scope = doc.scope;
            let package_doc = doc.clone();
            let atomic_revision = doc.buffer.with_untracked(|b| b.atomic_rev());
            let publish_packages = create_ext_action(scope, move |diagnostics| {
                if package_doc
                    .buffer
                    .try_with_untracked(|b| b.as_ref().map(|b| b.rev()))
                    == Some(revision)
                    && package_doc
                        .syntax
                        .try_with_untracked(|s| s.as_ref().map(|s| s.language))
                        == Some(SparrowLanguage::Yaml)
                {
                    package_doc.diagnostics.set_yaml(diagnostics);
                    package_doc.init_diagnostics();
                    package_doc.clear_code_actions();
                }
            });
            let progress = doc.common.background_tasks.reporter();
            let publish = create_ext_action(scope, move |diagnostics| {
                if doc
                    .buffer
                    .try_with_untracked(|b| b.as_ref().map(|b| b.rev()))
                    == Some(revision)
                    && doc
                        .syntax
                        .try_with_untracked(|s| s.as_ref().map(|s| s.language))
                        == Some(SparrowLanguage::Yaml)
                {
                    doc.diagnostics.set_yaml(diagnostics);
                    doc.init_diagnostics();
                }
            });
            rayon::spawn(move || {
                let task =
                    progress.begin("Validating YAML and dependency compatibility");
                let mut diagnostics = yaml::diagnostics(&text);
                let syntax_valid = diagnostics.is_empty();
                if syntax_valid && let Some(path) = &path {
                    diagnostics.extend(yaml_schema::diagnostics(path, &text));
                }
                let mut immediate = diagnostics.clone();
                if syntax_valid
                    && path.as_ref().is_some_and(|p| {
                        p.file_name().is_some_and(|n| n == "pubspec.yaml")
                    })
                {
                    immediate.push(Diagnostic {
                        range: Default::default(),
                        severity: Some(lsp_types::DiagnosticSeverity::HINT),
                        source: Some(yaml::SOURCE.into()),
                        message: "Pub is checking the complete dependency graph…"
                            .into(),
                        ..Default::default()
                    });
                }
                publish(immediate);
                if syntax_valid && let Some(path) = path {
                    task.report("Checking Pub dependency compatibility", None);
                    diagnostics.extend(pubdev::diagnostics(&path, &text, || {
                        atomic_revision.load(atomic::Ordering::Acquire) != revision
                    }));
                }
                publish_packages(diagnostics);
            });
        });
    }

    fn do_bracket_colorization(&self) {
        if self.parser.borrow().active {
            self.syntax.with_untracked(|syntax| {
                if syntax.rev == self.rev() && syntax.styles.is_some() {
                    self.parser.borrow_mut().update_code(
                        self.buffer.get_untracked().to_string(),
                        &self.buffer.get_untracked(),
                        Some(syntax),
                    );
                } else {
                    self.parser.borrow_mut().update_code(
                        self.buffer.get_untracked().to_string(),
                        &self.buffer.get_untracked(),
                        None,
                    );
                }
            })
        }
    }

    pub fn do_text_edit(&self, edits: &[TextEdit]) {
        let edits = self.buffer.with_untracked(|buffer| {
            edits
                .iter()
                .map(|edit| {
                    let selection = sparrow_core::selection::Selection::region(
                        buffer.offset_of_position(&edit.range.start),
                        buffer.offset_of_position(&edit.range.end),
                    );
                    (selection, edit.new_text.as_str())
                })
                .collect::<Vec<_>>()
        });
        self.do_raw_edit(&edits, EditType::Completion);
    }

    pub(crate) fn check_auto_save(&self) {
        if let Some(timer) = self.autosave_timer.get_untracked() {
            timer.cancel();
            self.autosave_timer.set(None);
        }
        let delay = self.common.config.get_untracked().editor.autosave_interval;
        let DocContent::File {
            path,
            read_only: false,
        } = self.content.get_untracked()
        else {
            return;
        };
        if delay == 0 || !self.loaded() || self.is_pristine() {
            return;
        }
        let revision = self.rev();
        let doc = self.clone();
        let timer = exec_after(Duration::from_millis(delay), move |timer| {
            if doc.autosave_timer.try_get_untracked() != Some(Some(timer)) {
                return;
            }
            doc.autosave_timer.set(None);
            doc.auto_save(path, revision);
        });
        self.autosave_timer.set(Some(timer));
    }

    fn can_auto_save(&self, path: &Path, revision: u64) -> bool {
        self.content.try_with_untracked(|content| {
            matches!(content, Some(DocContent::File { path: current, read_only: false }) if current == path)
        }) && self.buffer.try_with_untracked(|buffer| {
            buffer.is_some_and(|buffer| buffer.rev() == revision)
        }) && !self.is_pristine() && self.common.config.get_untracked().editor.autosave_interval != 0
    }

    fn auto_save(&self, path: PathBuf, revision: u64) {
        if !self.can_auto_save(&path, revision) {
            return;
        }
        let config = self.common.config.get_untracked();
        if !config.editor.format_on_save || !config.editor.format_on_autosave {
            self.save(|| {});
            return;
        }
        if crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available() {
            let doc = self.clone();
            let save_path = path.clone();
            let send = create_ext_action(
                self.scope,
                move |edits: Option<Vec<lsp_types::TextEdit>>| {
                    if !doc.can_auto_save(&save_path, revision) {
                        return;
                    }
                    let config = doc.common.config.get_untracked();
                    if config.editor.format_on_save
                        && config.editor.format_on_autosave
                        && doc.preedit.preedit.with_untracked(Option::is_none)
                        && let Some(edits) = edits
                    {
                        doc.do_text_edit(&edits);
                    }
                    doc.save(|| {});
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
                send(rx.recv_timeout(Duration::from_secs(1)).ok());
            });
            return;
        }
        let doc = self.clone();
        let format_path = path.clone();
        let send = create_ext_action(self.scope, move |result| {
            if !doc.can_auto_save(&path, revision) {
                return;
            }
            let config = doc.common.config.get_untracked();
            if config.editor.format_on_save
                && config.editor.format_on_autosave
                && doc.preedit.preedit.with_untracked(Option::is_none)
                && let Ok(Ok(ProxyResponse::GetDocumentFormatting { edits })) =
                    result
            {
                doc.do_text_edit(&edits);
            }
            doc.save(|| {});
        });
        let proxy = self.common.proxy.clone();
        // A slow or unavailable formatter must not prevent saving.
        std::thread::spawn(move || {
            let (tx, rx) = crossbeam_channel::bounded(1);
            proxy.get_document_formatting(format_path, move |result| {
                let _ = tx.send(result);
            });
            send(rx.recv_timeout(Duration::from_secs(1)));
        });
    }

    /// Update the styles after an edit, so the highlights are at the correct positions.
    /// This does not do a reparse of the document itself.
    fn update_styles(&self, delta: &RopeDelta) {
        batch(|| {
            self.semantic_styles.update(|styles| {
                if let Some(styles) = styles.as_mut() {
                    styles.apply_shape(delta);
                }
            });
            self.syntax.update(|syntax| {
                if let Some(styles) = syntax.styles.as_mut() {
                    styles.apply_shape(delta);
                }
                syntax.lens.apply_delta(delta);
            });
        });
    }

    /// Update the inlay hints so their positions are correct after an edit.
    fn update_inlay_hints(&self, delta: &RopeDelta) {
        self.inlay_hints.update(|inlay_hints| {
            if let Some(hints) = inlay_hints.as_mut() {
                hints.apply_shape(delta);
            }
        });
    }

    pub fn trigger_syntax_change(&self, edits: Option<SmallVec<[SyntaxEdit; 3]>>) {
        let (rev, text) =
            self.buffer.with_untracked(|b| (b.rev(), b.text().clone()));

        let doc = self.clone();
        let send = create_ext_action(self.scope, move |syntax| {
            if doc.buffer.with_untracked(|b| b.rev()) == rev {
                doc.syntax.set(syntax);
                doc.do_bracket_colorization();
                doc.clear_style_cache();
                doc.clear_sticky_headers_cache();
            }
        });

        self.syntax.update(|syntax| {
            syntax.cancel_flag.store(1, atomic::Ordering::Relaxed);
            syntax.cancel_flag = Arc::new(AtomicUsize::new(0));
        });
        let mut syntax = self.syntax.get_untracked();
        rayon::spawn(move || {
            syntax.parse(rev, text, edits.as_deref());
            send(syntax);
        });
    }

    fn clear_style_cache(&self) {
        self.line_styles.borrow_mut().clear();
        self.clear_text_cache();
    }

    fn clear_code_actions(&self) {
        self.code_actions.update(|c| {
            c.clear();
        });
    }

    /// Inform any dependents on this document that they should clear any cached text.
    pub fn clear_text_cache(&self) {
        self.cache_rev.try_update(|cache_rev| {
            *cache_rev += 1;

            // TODO: ???
            // Update the text layouts within the callback so that those alerted to cache rev
            // will see the now empty layouts.
            // self.text_layouts.borrow_mut().clear(*cache_rev, None);
        });
    }

    fn clear_sticky_headers_cache(&self) {
        self.sticky_headers.borrow_mut().clear();
    }

    /// Get the active style information, either the semantic styles or the
    /// tree-sitter syntax styles.
    fn styles(&self) -> Option<Spans<Style>> {
        if let Some(semantic_styles) = self.semantic_styles.get_untracked() {
            Some(semantic_styles)
        } else {
            self.syntax.with_untracked(|syntax| syntax.styles.clone())
        }
    }

    /// Get the style information for the particular line from semantic/syntax highlighting.
    /// This caches the result if possible.
    pub fn line_style(&self, line: usize) -> Arc<Vec<LineStyle>> {
        if self.line_styles.borrow().get(&line).is_none() {
            let styles = self.styles();

            let line_styles = styles
                .map(|styles| {
                    let text =
                        self.buffer.with_untracked(|buffer| buffer.text().clone());
                    line_styles(&text, line, &styles)
                })
                .unwrap_or_default();
            self.line_styles
                .borrow_mut()
                .insert(line, Arc::new(line_styles));
        }
        self.line_styles.borrow().get(&line).cloned().unwrap()
    }

    /// Request semantic styles for the buffer from the LSP through the proxy.
    pub fn get_semantic_styles(&self) {
        if !self.loaded() {
            return;
        }
        let path =
            if let DocContent::File { path, .. } = self.content.get_untracked() {
                path
            } else {
                return;
            };
        if !crate::dart::is_dart_path(&path) || !self.common.dart_lsp.is_available()
        {
            return;
        }
        let (atomic_rev, rev, len) = self
            .buffer
            .with_untracked(|b| (b.atomic_rev(), b.rev(), b.len()));

        // ── Dart fast path ─────────────────────────────────────────
        if crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available() {
            // File loading can request styles before the active-editor effect
            // publishes didOpen. Always synchronize this loaded buffer first.
            let content = self.buffer.with_untracked(|buffer| buffer.to_string());
            self.common
                .dart_lsp
                .sync_document(path.clone(), Some((content, rev as i64)));
            // Legend might not be captured yet — Ready notification will
            // trigger a re-request once it is.
            if self.common.dart_lsp.semantic_tokens_legend().is_none() {
                return;
            }
            let doc = self.clone();
            let trigger = create_ext_action(
                self.scope,
                move |tokens: Option<lsp_types::SemanticTokens>| {
                    let Some(tokens) = tokens else { return };
                    if doc.buffer.with_untracked(|b| b.rev()) != rev {
                        return;
                    }
                    let Some(legend) = doc.common.dart_lsp.semantic_tokens_legend()
                    else {
                        return;
                    };
                    let source = doc.buffer.with_untracked(|b| b.text().clone());
                    let line_styles = crate::dart::semantic_tokens::decode(
                        &tokens, &source, &legend,
                    );
                    let mut styles_span = SpansBuilder::new(len);
                    for style in line_styles {
                        styles_span.add_span(
                            Interval::new(style.start, style.end),
                            style.style,
                        );
                    }
                    let spans = styles_span.build();
                    doc.semantic_styles.set(Some(spans));
                    doc.clear_style_cache();
                },
            );
            let path_clone = path.clone();
            self.common.dart_lsp.semantic_tokens(&path_clone, trigger);
            return;
        }

        let doc = self.clone();
        let send = create_ext_action(self.scope, move |styles| {
            if let Some(styles) = styles
                && doc.buffer.with_untracked(|b| b.rev()) == rev
            {
                doc.semantic_styles.set(Some(styles));
                doc.clear_style_cache();
            }
        });

        self.common.proxy.get_semantic_tokens(path, move |result| {
            if let Ok(ProxyResponse::GetSemanticTokens { styles }) = result {
                if styles.styles.is_empty() {
                    send(None);
                    return;
                }
                if atomic_rev.load(atomic::Ordering::Acquire) != rev {
                    send(None);
                    return;
                }
                std::thread::spawn(move || {
                    let mut styles_span = SpansBuilder::new(len);
                    for style in styles.styles {
                        if atomic_rev.load(atomic::Ordering::Acquire) != rev {
                            send(None);
                            return;
                        }
                        styles_span.add_span(
                            Interval::new(style.start, style.end),
                            style.style,
                        );
                    }

                    let styles = styles_span.build();
                    send(Some(styles));
                });
            } else {
                send(None);
            }
        });
    }

    pub fn get_code_lens(&self) {
        if !self.loaded()
            || !self.content.with_untracked(|c| {
                c.path().is_some_and(|path| crate::dart::is_dart_path(path))
            })
        {
            return;
        }
        let cx = self.scope;
        let doc = self.clone();
        self.code_lens.update(|code_lens| {
            code_lens.clear();
        });
        let rev = self.rev();
        if let DocContent::File { path, .. } = doc.content.get_untracked() {
            let send = create_ext_action(cx, move |result| {
                if rev != doc.rev() {
                    return;
                }
                if let Ok(ProxyResponse::GetCodeLensResponse { plugin_id, resp }) =
                    result
                {
                    let Some(codelens) = resp else {
                        return;
                    };
                    doc.code_lens.update(|code_lens| {
                        for codelens in codelens {
                            if codelens.command.is_none() {
                                continue;
                            }
                            let entry = code_lens
                                .entry(codelens.range.start.line as usize)
                                .or_insert_with(|| {
                                    (
                                        plugin_id,
                                        doc.buffer.with_untracked(|b| {
                                            b.offset_of_line(
                                                codelens.range.start.line as usize,
                                            )
                                        }),
                                        im::Vector::new(),
                                    )
                                });
                            entry.2.push_back(codelens);
                        }
                    });
                }
            });
            self.common.proxy.get_code_lens(path, move |result| {
                send(result);
            });
        }
    }

    /// Request inlay hints for the buffer from the LSP through the proxy.
    pub fn get_inlay_hints(&self) {
        if !self.loaded() {
            return;
        }

        let path =
            if let DocContent::File { path, .. } = self.content.get_untracked() {
                path
            } else {
                return;
            };
        if !crate::dart::is_dart_path(&path) || !self.common.dart_lsp.is_available()
        {
            return;
        }

        let (buffer, rev, len) = self
            .buffer
            .with_untracked(|b| (b.clone(), b.rev(), b.len()));

        let doc = self.clone();
        let send = create_ext_action(self.scope, move |hints| {
            if doc.buffer.with_untracked(|b| b.rev()) == rev {
                doc.inlay_hints.set(Some(hints));
                doc.clear_text_cache();
            }
        });

        self.common.proxy.get_inlay_hints(path, move |result| {
            if let Ok(ProxyResponse::GetInlayHints { mut hints }) = result {
                // Sort the inlay hints by their position, as the LSP does not guarantee that it will
                // provide them in the order that they are in within the file
                // as well, Spans does not iterate in the order that they appear
                hints.sort_by_key(|left| left.position);

                let mut hints_span = SpansBuilder::new(len);
                for hint in hints {
                    let offset = buffer.offset_of_position(&hint.position).min(len);
                    hints_span.add_span(
                        Interval::new(offset, (offset + 1).min(len)),
                        hint,
                    );
                }
                let hints = hints_span.build();
                send(hints);
            }
        });
    }

    pub fn diagnostics(&self) -> &DiagnosticData {
        &self.diagnostics
    }

    /// Update the diagnostics' positions after an edit so that they appear in the correct place.
    fn update_diagnostics(&self, delta: &RopeDelta) {
        if self
            .diagnostics
            .diagnostics
            .with_untracked(|d| d.is_empty())
        {
            return;
        }

        self.diagnostics.diagnostics_span.update(|diagnostics| {
            diagnostics.apply_shape(delta);
        });
    }

    /// init diagnostics offset ranges from lsp positions
    pub fn init_diagnostics(&self) {
        let len = self.buffer.with_untracked(|b| b.len());
        let diagnostics = self.diagnostics.diagnostics.get_untracked();

        let span = self.buffer.with_untracked(|buffer| {
            let mut span = SpansBuilder::new(len);
            for diag in diagnostics.iter() {
                let start = buffer.offset_of_position(&diag.range.start);
                let end = buffer.offset_of_position(&diag.range.end);
                span.add_span(Interval::new(start, end), diag.to_owned());
            }
            span.build()
        });
        self.diagnostics.diagnostics_span.set(span);

        self.clear_text_cache();
        self.clear_code_actions();
    }

    pub fn get_folding_range(&self) {
        let doc = self.clone();
        let revision = self.rev();
        if let DocContent::File { path, .. } = self.content.get_untracked() {
            let send = create_ext_action(self.scope, move |result| {
                if revision != doc.rev() {
                    return;
                }
                if let Ok(ProxyResponse::LspFoldingRangeResponse { resp, .. }) =
                    result
                {
                    let ranges = resp
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|range| range.end_line > range.start_line)
                        .map(crate::editor::gutter::FoldingRange::from_lsp)
                        .collect();
                    doc.folding_ranges.update(|folding_ranges| {
                        folding_ranges.replace(ranges);
                    });
                }
            });
            self.common
                .proxy
                .get_lsp_folding_range(path, move |result| send(result));
        } else {
            self.folding_ranges.set(Default::default());
        }
    }

    /// Get the current completion lens text
    pub fn completion_lens(&self) -> Option<String> {
        self.completion_lens.get_untracked()
    }

    pub fn set_completion_lens(
        &self,
        completion_lens: String,
        line: usize,
        col: usize,
    ) {
        // TODO: more granular invalidation
        self.completion_lens.set(Some(completion_lens));
        self.completion_pos.set((line, col));
        self.clear_text_cache();
    }

    pub fn clear_completion_lens(&self) {
        // TODO: more granular invalidation
        if self.completion_lens.get_untracked().is_some() {
            self.completion_lens.set(None);
            self.clear_text_cache();
        }
    }

    fn update_file_markers(&self, delta: &RopeDelta, path: &Path, old_text: &Rope) {
        // Each delta has its own old text. The buffer already contains the final
        // edit batch, so consulting it here moves markers twice in multi-edits.
        let new_text = delta.apply(old_text);
        let (range, _) = delta.summary();
        let reload_delta;
        let delta = if range.start() == 0 && range.end() == old_text.len() {
            // Reload represents the entire buffer as one replacement. Preserve
            // markers outside the actual changed text instead of collapsing them.
            reload_delta = minimal_marker_delta(old_text, &new_text);
            &reload_delta
        } else {
            delta
        };
        if self
            .common
            .recent_locations
            .with_untracked(|locations| locations.contains(path))
        {
            self.common.recent_locations.update(|locations| {
                let first_changed_line =
                    old_text.line_of_offset(delta.summary().0.start());
                locations.rebase(path, |position| {
                    if (position.line as usize) < first_changed_line {
                        return position;
                    }
                    let offset = old_text.offset_of_position(&position);
                    new_text.offset_to_position(
                        Transformer::new(delta).transform(offset, false),
                    )
                });
            });
        }
        if self.common.last_edit.with_untracked(|edit| {
            edit.as_ref().is_some_and(|(file, _)| file == path)
        }) {
            self.common.last_edit.update(|edit| {
                if let Some((_, position)) = edit {
                    let offset = old_text.offset_of_position(position);
                    let offset = Transformer::new(delta).transform(offset, false);
                    *position = new_text.offset_to_position(offset);
                }
            });
        }
        if self
            .common
            .bookmarks
            .with_untracked(|items| items.contains_key(path))
        {
            self.common.bookmarks.update(|items| {
                if let Some(lines) = items.get_mut(path) {
                    let mut transform = Transformer::new(delta);
                    *lines = lines
                        .iter()
                        .map(|line| {
                            let offset = transform
                                .transform(old_text.offset_of_line(*line), false);
                            new_text.line_of_offset(offset)
                        })
                        .collect();
                }
            });
        }
        if self
            .common
            .breakpoints
            .with_untracked(|breakpoints| breakpoints.contains_key(path))
        {
            self.common.breakpoints.update(|breakpoints| {
                if let Some(path_breakpoints) = breakpoints.get_mut(path) {
                    let mut transformer = Transformer::new(delta);
                    {
                        *path_breakpoints = path_breakpoints
                            .clone()
                            .into_values()
                            .map(|mut b| {
                                let offset = old_text.offset_of_line(b.line);
                                let offset = transformer.transform(offset, false);
                                let line = new_text.line_of_offset(offset);
                                b.line = line;
                                b.offset = offset;
                                (b.line, b)
                            })
                            .collect();
                    }
                }
            });
        }
    }

    /// Update the completion lens position after an edit so that it appears in the correct place.
    pub fn update_completion_lens(&self, delta: &RopeDelta) {
        let Some(completion) = self.completion_lens.get_untracked() else {
            return;
        };

        let (line, col) = self.completion_pos.get_untracked();
        let offset = self
            .buffer
            .with_untracked(|b| b.offset_of_line_col(line, col));

        // If the edit is easily checkable + updateable from, then we alter the lens' text.
        // In normal typing, if we didn't do this, then the text would jitter forward and then
        // backwards as the completion lens is updated.
        // TODO: this could also handle simple deletion, but we don't currently keep track of
        // the past completion lens string content in the field.
        if delta.as_simple_insert().is_some() {
            let (iv, new_len) = delta.summary();
            if iv.start() == iv.end()
                && iv.start() == offset
                && new_len <= completion.len()
            {
                // Remove the # of newly inserted characters
                // These aren't necessarily the same as the characters literally in the
                // text, but the completion will be updated when the completion widget
                // receives the update event, and it will fix this if needed.
                // TODO: this could be smarter and use the insert's content
                self.completion_lens
                    .set(Some(completion[new_len..].to_string()));
            }
        }

        // Shift the position by the rope delta
        let mut transformer = Transformer::new(delta);

        let new_offset = transformer.transform(offset, true);
        let new_pos = self
            .buffer
            .with_untracked(|b| b.offset_to_line_col(new_offset));

        self.completion_pos.set(new_pos);
    }

    fn update_find_result(&self, delta: &RopeDelta) {
        self.find_result.occurrences.update(|s| {
            *s = s.apply_delta(delta, true, InsertDrift::Default);
        })
    }

    pub fn update_find(&self) {
        let find_rev = self.common.find.rev.get_untracked();
        if self.find_result.find_rev.get_untracked() != find_rev {
            if self
                .common
                .find
                .search_string
                .with_untracked(|search_string| {
                    search_string
                        .as_ref()
                        .map(|s| s.content.is_empty())
                        .unwrap_or(true)
                })
            {
                self.find_result.occurrences.set(Selection::new());
            }
            self.find_result.reset();
            self.find_result.find_rev.set(find_rev);
        }

        if self.find_result.progress.get_untracked() != FindProgress::Started {
            return;
        }

        let search = self.common.find.search_string.get_untracked();
        let search = match search {
            Some(search) => search,
            None => return,
        };
        if search.content.is_empty() {
            return;
        }

        self.find_result
            .progress
            .set(FindProgress::InProgress(Selection::new()));

        let find_result = self.find_result.clone();
        let send = create_ext_action(self.scope, move |occurrences: Selection| {
            find_result.occurrences.set(occurrences);
            find_result.progress.set(FindProgress::Ready);
        });

        let text = self.buffer.with_untracked(|b| b.text().clone());
        let case_matching = self.common.find.case_matching.get_untracked();
        let whole_words = self.common.find.whole_words.get_untracked();
        rayon::spawn(move || {
            let mut occurrences = Selection::new();
            Find::find(
                &text,
                &search,
                0,
                text.len(),
                case_matching,
                whole_words,
                true,
                &mut occurrences,
            );
            send(occurrences);
        });
    }

    /// Get the sticky headers for a particular line, creating them if necessary.
    pub fn sticky_headers(&self, line: usize) -> Option<Vec<usize>> {
        if let Some(lines) = self.sticky_headers.borrow().get(&line) {
            return lines.clone();
        }
        let lines = self.buffer.with_untracked(|buffer| {
            let offset = buffer.offset_of_line(line + 1);
            self.syntax.with_untracked(|syntax| {
                syntax.sticky_headers(offset).map(|offsets| {
                    offsets
                        .iter()
                        .filter_map(|offset| {
                            let l = buffer.line_of_offset(*offset);
                            if l <= line { Some(l) } else { None }
                        })
                        .dedup()
                        .sorted()
                        .collect()
                })
            })
        });
        self.sticky_headers.borrow_mut().insert(line, lines.clone());
        lines
    }

    pub fn head_changes(&self) -> RwSignal<im::Vector<DiffLines>> {
        self.head_changes
    }

    pub(crate) fn current_head_changes(&self) -> Option<im::Vector<DiffLines>> {
        (self.head_changes_rev.get_untracked() == Some(self.rev()))
            .then(|| self.head_changes.get_untracked())
    }

    pub(crate) fn head_text(&self) -> Option<Rope> {
        self.histories.with_untracked(|histories| {
            histories
                .get("head")
                .map(|history| history.buffer.text().clone())
        })
    }

    pub(crate) fn head_commit_id(&self) -> Option<String> {
        self.histories.with_untracked(|histories| {
            histories
                .get("head")
                .and_then(|history| history.commit_id.clone())
        })
    }

    /// Retrieve the `head` version of the buffer
    pub fn retrieve_head(&self) {
        if let DocContent::File { path, .. } = self.content.get_untracked() {
            let histories = self.histories;

            let send = {
                let path = path.clone();
                let doc = self.clone();
                create_ext_action(self.scope, move |result| {
                    if let Ok(ProxyResponse::BufferHeadResponse {
                        content,
                        commit_id,
                        ..
                    }) = result
                    {
                        let history = DocumentHistory::new(
                            path.clone(),
                            "head".to_string(),
                            &content,
                            commit_id,
                        );
                        histories.update(|histories| {
                            histories.insert("head".to_string(), history);
                        });

                        doc.trigger_head_change();
                    }
                })
            };

            let path = path.clone();
            let proxy = self.common.proxy.clone();
            std::thread::spawn(move || {
                proxy.get_buffer_head(path, move |result| {
                    send(result);
                });
            });
        }
    }

    pub fn trigger_head_change(&self) {
        let history = if let Some(text) =
            self.histories.with_untracked(|histories| {
                histories
                    .get("head")
                    .map(|history| history.buffer.text().clone())
            }) {
            text
        } else {
            return;
        };

        let rev = self.rev();
        let left_rope = history;
        let (atomic_rev, right_rope) = self
            .buffer
            .with_untracked(|b| (b.atomic_rev(), b.text().clone()));

        let send = {
            let atomic_rev = atomic_rev.clone();
            let head_changes = self.head_changes;
            let compared_rev = self.head_changes_rev;
            let histories = self.histories;
            let base = left_rope.clone();
            compared_rev.set(None);
            create_ext_action(self.scope, move |changes| {
                let changes = if let Some(changes) = changes {
                    changes
                } else {
                    return;
                };

                if atomic_rev.load(atomic::Ordering::Acquire) != rev {
                    return;
                }

                // HEAD may have changed during the diff without a buffer edit.
                if histories.with_untracked(|items| {
                    items
                        .get("head")
                        .is_some_and(|head| head.buffer.text().ptr_eq(&base))
                }) {
                    batch(|| {
                        head_changes.set(changes);
                        compared_rev.set(Some(rev));
                    });
                }
            })
        };

        rayon::spawn(move || {
            let changes =
                rope_diff(left_rope, right_rope, rev, atomic_rev.clone(), None);
            send(changes.map(im::Vector::from));
        });
    }

    pub fn save(&self, after_action: impl FnOnce() + 'static) {
        self.save_with_result(move |result| {
            if result.is_ok() {
                after_action();
            }
        });
    }

    /// Save the current revision and report failures to workflows that must wait
    /// for disk contents, such as package resolution.
    pub fn save_with_result(
        &self,
        after_action: impl FnOnce(Result<(), String>) + 'static,
    ) {
        let content = self.content.get_untracked();
        if content.read_only() {
            after_action(Err("The document is read-only.".into()));
            return;
        }
        let DocContent::File { path, .. } = content else {
            after_action(Err("The document has no file path.".into()));
            return;
        };
        let rev = self.rev();
        let buffer = self.buffer;
        let doc = self.clone();
        let saved_path = path.clone();
        let display_path = path.display().to_string();
        let send = create_ext_action(self.scope, move |result| {
            if !doc.content.try_with_untracked(|content| {
                content.and_then(DocContent::path) == Some(&saved_path)
            }) {
                after_action(Err(format!(
                    "{display_path}: The document moved while saving."
                )));
                return;
            }
            let current_rev = buffer.with_untracked(|buffer| buffer.rev());
            let written = matches!(&result, Ok(ProxyResponse::SaveResponse {}));
            if current_rev != rev && written {
                // An undo can return to the former pristine revision while
                // the previous edit is being written. That text needs saving too.
                doc.disk_revision_stale.set(true);
                if doc.autosave_timer.get_untracked().is_none() {
                    doc.check_auto_save();
                }
            }
            let result = saved_revision_result(rev, current_rev, result);
            let retry_auto_save =
                result.is_err() && current_rev == rev && !doc.is_pristine();
            if result.is_ok() {
                batch(|| {
                    buffer.update(|buffer| buffer.set_pristine());
                    doc.disk_revision_stale.set(false);
                    doc.external_change_pending.set(None);
                });
            }
            after_action(result.map_err(|error| format!("{display_path}: {error}")));
            if retry_auto_save {
                doc.check_auto_save();
            }
        });
        self.common.proxy.save(rev, path, true, send);
    }

    pub(crate) fn save_until_pristine(
        &self,
        after_action: impl FnOnce(Result<(), String>) + 'static,
    ) {
        self.save_until_pristine_with_callback(Rc::new(RefCell::new(Some(
            Box::new(after_action),
        ))));
    }

    fn save_until_pristine_with_callback(&self, after_action: SaveCompletion) {
        if self.is_pristine() {
            if let Some(after_action) = after_action.borrow_mut().take() {
                after_action(Ok(()));
            }
            return;
        }

        let doc = self.clone();
        self.save_with_result(move |result| {
            if result.is_ok() && doc.is_pristine() {
                if let Some(after_action) = after_action.borrow_mut().take() {
                    after_action(Ok(()));
                }
            } else if result
                .as_ref()
                .is_err_and(|error| error.contains("changed while saving"))
            {
                doc.save_until_pristine_with_callback(after_action);
            } else if let Some(after_action) = after_action.borrow_mut().take() {
                after_action(result);
            }
        });
    }

    pub fn set_inline_completion(
        &self,
        inline_completion: String,
        line: usize,
        col: usize,
    ) {
        // TODO: more granular invalidation
        batch(|| {
            self.inline_completion.set(Some(inline_completion));
            self.inline_completion_pos.set((line, col));
            self.clear_text_cache();
        });
    }

    pub fn clear_inline_completion(&self) {
        if self.inline_completion.with_untracked(Option::is_some) {
            self.inline_completion.set(None);
            self.clear_text_cache();
        }
    }

    pub fn update_inline_completion(&self, delta: &RopeDelta) {
        let Some(completion) = self.inline_completion.get_untracked() else {
            return;
        };

        let (line, col) = self.completion_pos.get_untracked();
        let offset = self
            .buffer
            .with_untracked(|b| b.offset_of_line_col(line, col));

        // If the edit is easily checkable + updateable from, then we alter the text.
        // In normal typing, if we didn't do this, then the text would jitter forward and then
        // backwards as the completion is updated.
        // TODO: this could also handle simple deletion, but we don't currently keep track of
        // the past completion string content in the field.
        if delta.as_simple_insert().is_some() {
            let (iv, new_len) = delta.summary();
            if iv.start() == iv.end()
                && iv.start() == offset
                && new_len <= completion.len()
            {
                // Remove the # of newly inserted characters
                // These aren't necessarily the same as the characters literally in the
                // text, but the completion will be updated when the completion widget
                // receives the update event, and it will fix this if needed.
                self.inline_completion
                    .set(Some(completion[new_len..].to_string()));
            }
        }

        // Shift the position by the rope delta
        let mut transformer = Transformer::new(delta);

        let new_offset = transformer.transform(offset, true);
        let new_pos = self
            .buffer
            .with_untracked(|b| b.offset_to_line_col(new_offset));

        self.inline_completion_pos.set(new_pos);
    }

    pub fn code_actions(&self) -> RwSignal<CodeActions> {
        self.code_actions
    }

    /// Returns the offsets of the brackets enclosing the given offset.
    /// Uses a language aware algorithm if syntax support is available for the current language,
    /// else falls back to a language unaware algorithm.
    pub fn find_enclosing_brackets(&self, offset: usize) -> Option<(usize, usize)> {
        let rev = self.rev();
        self.syntax
            .with_untracked(|syntax| {
                (!syntax.text.is_empty() && syntax.rev == rev)
                    .then(|| syntax.find_enclosing_pair(offset))
            })
            // If syntax.text is empty, either the buffer is empty or we don't have syntax support
            // for the current language.
            // Try a language unaware search for enclosing brackets in case it is the latter.
            .unwrap_or_else(|| {
                self.buffer.with_untracked(|buffer| {
                    WordCursor::new(buffer.text(), offset).find_enclosing_pair()
                })
            })
    }

    pub(crate) fn with_current_highlights<T>(
        &self,
        read: impl FnOnce(&[DocumentHighlight]) -> T,
    ) -> Option<T> {
        let revision = self.rev();
        self.highlights.with_untracked(|highlights| {
            let (source_revision, ranges) = highlights.as_ref()?;
            (*source_revision == revision).then(|| read(ranges))
        })
    }

    pub(crate) fn request_highlights(
        &self,
        offset: usize,
        callback: impl FnOnce(Option<Vec<DocumentHighlight>>) + 'static,
    ) {
        let Some(path) = self
            .content
            .with_untracked(|content| content.path().cloned())
            .filter(|_| self.loaded())
        else {
            callback(None);
            return;
        };
        let (position, rev) = self.buffer.with_untracked(|buffer| {
            (
                buffer.offset_to_position(offset.min(buffer.len())),
                buffer.rev(),
            )
        });
        let doc = self.clone();
        let receive = create_ext_action(
            self.scope,
            move |highlights: Vec<lsp_types::DocumentHighlight>| {
                callback(doc.buffer.with_untracked(|buffer| {
                    (buffer.rev() == rev)
                        .then(|| DocumentHighlight::from_lsp(buffer, highlights))
                }));
            },
        );
        if crate::dart::is_dart_path(&path) && self.common.dart_lsp.is_available() {
            // A caret or buffer effect can run before the regular Dart sync effect.
            self.common
                .dart_lsp
                .sync_document_if_needed(&path, rev as i64, || {
                    self.buffer.with_untracked(|buffer| buffer.to_string())
                });
            self.common
                .dart_lsp
                .document_highlights(&path, position, receive);
        } else {
            self.common.proxy.get_document_highlights(
                path,
                position,
                move |response| {
                    let highlights = match response {
                        Ok(ProxyResponse::GetDocumentHighlights { highlights }) => {
                            highlights.unwrap_or_default()
                        }
                        _ => Vec::new(),
                    };
                    receive(highlights);
                },
            );
        }
    }

    pub fn update_highlights(&self, offset: usize) {
        if !self.loaded()
            || !self.content.with_untracked(|content| content.is_file())
            || self.with_current_highlights(|ranges| {
                DocumentHighlight::find_for_offset(ranges, offset).is_some()
            }) == Some(true)
        {
            return;
        }
        let need_start = matches!(
            self.get_highlights_status.get_untracked(),
            DocumentHighlightsStatus::Ready
        );
        self.get_highlights_status
            .set(DocumentHighlightsStatus::Busy(offset));
        if !need_start {
            return;
        }

        let doc = self.clone();
        self.request_highlights(offset, move |ranges| {
            let DocumentHighlightsStatus::Busy(current_offset) =
                doc.get_highlights_status.get_untracked()
            else {
                return;
            };
            doc.get_highlights_status
                .set(DocumentHighlightsStatus::Ready);
            if doc.with_current_highlights(|ranges| {
                DocumentHighlight::find_for_offset(ranges, current_offset).is_some()
            }) == Some(true)
            {
                return;
            }
            match ranges {
                Some(ranges)
                    if DocumentHighlight::find_for_offset(
                        &ranges,
                        current_offset,
                    )
                    .is_some() =>
                {
                    doc.highlights.set(Some((doc.rev(), ranges)));
                }
                Some(_) if current_offset == offset => doc.highlights.set(None),
                _ => {
                    doc.highlights.set(None);
                    doc.update_highlights(current_offset);
                }
            }
        });
    }
}

impl Document for Doc {
    fn text(&self) -> Rope {
        self.buffer.with_untracked(|buffer| buffer.text().clone())
    }

    fn cache_rev(&self) -> RwSignal<u64> {
        self.cache_rev
    }

    fn find_unmatched(&self, offset: usize, previous: bool, ch: char) -> usize {
        self.syntax().with_untracked(|syntax| {
            if syntax.layers.is_some() {
                syntax
                    .find_tag(offset, previous, &CharBuffer::from(ch))
                    .unwrap_or(offset)
            } else {
                let text = self.text();
                let mut cursor = WordCursor::new(&text, offset);
                let new_offset = if previous {
                    cursor.previous_unmatched(ch)
                } else {
                    cursor.next_unmatched(ch)
                };

                new_offset.unwrap_or(offset)
            }
        })
    }

    fn find_matching_pair(&self, offset: usize) -> usize {
        self.syntax().with_untracked(|syntax| {
            if syntax.layers.is_some() {
                syntax.find_matching_pair(offset).unwrap_or(offset)
            } else {
                let text = self.text();
                WordCursor::new(&text, offset)
                    .match_pairs()
                    .unwrap_or(offset)
            }
        })
    }

    fn preedit(&self) -> PreeditData {
        self.preedit.clone()
    }

    fn compute_screen_lines(
        &self,
        editor: &Editor,
        base: RwSignal<ScreenLinesBase>,
    ) -> ScreenLines {
        let Some(editor_data) = self.editor_data(editor.id()) else {
            return ScreenLines {
                lines: Default::default(),
                info: Default::default(),
                diff_sections: Default::default(),
                base,
            };
        };

        compute_screen_lines(
            self.common.config,
            base,
            editor_data.kind.read_only(),
            &editor_data.doc_signal().get(),
            editor.lines(),
            editor.text_prov(),
            editor.config_id(),
        )
    }

    fn run_command(
        &self,
        ed: &Editor,
        cmd: &Command,
        count: Option<usize>,
        modifiers: Modifiers,
    ) -> CommandExecuted {
        let Some(editor_data) = self.editor_data(ed.id()) else {
            return CommandExecuted::No;
        };

        let cmd = CommandKind::from(cmd.clone());
        let cmd = SparrowCommand {
            kind: cmd,
            data: None,
        };
        editor_data.run_command(&cmd, count, modifiers)
    }

    fn receive_char(&self, ed: &Editor, c: &str) {
        let Some(editor_data) = self.editor_data(ed.id()) else {
            return;
        };

        editor_data.receive_char(c);
    }

    fn edit(
        &self,
        iter: &mut dyn Iterator<Item = (Selection, &str)>,
        edit_type: EditType,
    ) {
        let delta = self
            .buffer
            .try_update(|buffer| buffer.edit(iter, edit_type))
            .unwrap();
        self.apply_deltas_with_kind(
            &[delta],
            crate::workspace_undo::ChangeKind::from_edit_type(edit_type),
        );
    }
}

impl DocumentPhantom for Doc {
    fn phantom_text(
        &self,
        _: EditorId,
        _: &EditorStyle,
        line: usize,
    ) -> PhantomTextLine {
        let config = &self.common.config.get_untracked();

        let (start_offset, end_offset) = self.buffer.with_untracked(|buffer| {
            (buffer.offset_of_line(line), buffer.offset_of_line(line + 1))
        });

        let inlay_hints = self.inlay_hints.get_untracked();
        // If hints are enabled, and the hints field is filled, then get the hints for this line
        // and convert them into PhantomText instances
        let hints = config
            .editor
            .enable_inlay_hints
            .then_some(())
            .and(inlay_hints.as_ref())
            .map(|hints| hints.iter_chunks(start_offset..end_offset))
            .into_iter()
            .flatten()
            .filter(|(interval, _)| {
                interval.start >= start_offset && interval.start < end_offset
            })
            .map(|(interval, inlay_hint)| {
                let (col, affinity) = self.buffer.with_untracked(|b| {
                    let mut cursor =
                        lapce_xi_rope::Cursor::new(b.text(), interval.start);

                    let next_char = cursor.peek_next_codepoint();
                    let prev_char = cursor.prev_codepoint();

                    let mut affinity = None;
                    if let Some(prev_char) = prev_char {
                        let c = get_char_property(prev_char);
                        if c == CharClassification::Other {
                            affinity = Some(CursorAffinity::Backward)
                        } else if matches!(
                            c,
                            CharClassification::Lf
                                | CharClassification::Cr
                                | CharClassification::Space
                        ) {
                            affinity = Some(CursorAffinity::Forward)
                        }
                    };
                    if affinity.is_none()
                        && let Some(next_char) = next_char
                    {
                        let c = get_char_property(next_char);
                        if c == CharClassification::Other {
                            affinity = Some(CursorAffinity::Forward)
                        } else if matches!(
                            c,
                            CharClassification::Lf
                                | CharClassification::Cr
                                | CharClassification::Space
                        ) {
                            affinity = Some(CursorAffinity::Backward)
                        }
                    }

                    let (_, col) = b.offset_to_line_col(interval.start);
                    (col, affinity)
                });
                let text = match &inlay_hint.label {
                    InlayHintLabel::String(label) => label.to_string(),
                    InlayHintLabel::LabelParts(parts) => {
                        parts.iter().map(|p| &p.value).join("")
                    }
                };
                PhantomText {
                    kind: PhantomTextKind::InlayHint,
                    col,
                    text,
                    affinity,
                    fg: Some(config.color(SparrowColor::INLAY_HINT_FOREGROUND)),
                    // font_family: Some(config.editor.inlay_hint_font_family()),
                    font_size: Some(config.editor.inlay_hint_font_size()),
                    bg: Some(config.color(SparrowColor::INLAY_HINT_BACKGROUND)),
                    under_line: None,
                }
            });
        // You're quite unlikely to have more than six hints on a single line
        // this later has the diagnostics added onto it, but that's still likely to be below six
        // overall.
        let mut text: SmallVec<[PhantomText; 6]> = hints.collect();
        if let Some(values) = self.common.debug_inline_values.get_untracked()
            && values.line == line
            && self
                .content
                .with_untracked(|c| c.path() == Some(&values.path))
        {
            let col = self.buffer.with_untracked(|b| {
                b.line_content(line).trim_end_matches(['\r', '\n']).len()
            });
            text.push(PhantomText {
                kind: PhantomTextKind::InlayHint,
                col,
                text: format!("  {}", values.text),
                affinity: Some(CursorAffinity::Forward),
                fg: Some(config.color(SparrowColor::INLAY_HINT_FOREGROUND)),
                font_size: Some(config.editor.inlay_hint_font_size()),
                bg: None,
                under_line: None,
            });
        }

        // If error lens is enabled, and the diagnostics field is filled, then get the diagnostics
        // that end on this line which have a severity worse than HINT and convert them into
        // PhantomText instances

        let mut diag_text: SmallVec<[PhantomText; 6]> =
            self.buffer.with_untracked(|buffer| {
                config
                    .editor
                    .enable_error_lens
                    .then_some(())
                    .map(|_| self.diagnostics.diagnostics_span.get_untracked())
                    .map(|diags| {
                        diags
                            .iter_chunks(start_offset..end_offset)
                            .filter_map(|(iv, diag)| {
                                let end = iv.end();
                                let end_line = buffer.line_of_offset(end);
                                if end_line == line
                                    && diag.severity < Some(DiagnosticSeverity::HINT)
                                {
                                    let fg = {
                                        let severity = diag
                                            .severity
                                            .unwrap_or(DiagnosticSeverity::WARNING);
                                        let theme_prop = if severity
                                            == DiagnosticSeverity::ERROR
                                        {
                                            SparrowColor::ERROR_LENS_ERROR_FOREGROUND
                                        } else if severity
                                            == DiagnosticSeverity::WARNING
                                        {
                                            SparrowColor::ERROR_LENS_WARNING_FOREGROUND
                                        } else {
                                            // information + hint (if we keep that) + things without a severity
                                            SparrowColor::ERROR_LENS_OTHER_FOREGROUND
                                        };

                                        config.color(theme_prop)
                                    };

                                    let text =
                                        if config.editor.only_render_error_styling {
                                            "".to_string()
                                        } else if config.editor.error_lens_multiline
                                        {
                                            format!("    {}", diag.message)
                                        } else {
                                            format!(
                                                "    {}",
                                                diag.message.lines().join(" ")
                                            )
                                        };
                                    Some(PhantomText {
                                        kind: PhantomTextKind::Diagnostic,
                                        col: end_offset - start_offset,
                                        affinity: Some(CursorAffinity::Backward),
                                        text,
                                        fg: Some(fg),
                                        font_size: Some(
                                            config.editor.error_lens_font_size(),
                                        ),
                                        bg: None,
                                        under_line: None,
                                    })
                                } else {
                                    None
                                }
                            })
                            .collect::<SmallVec<[PhantomText; 6]>>()
                    })
                    .unwrap_or_default()
            });

        text.append(&mut diag_text);

        // ── Flutter / Dart Closing Labels ─────────────────────────────
        if let Some(labels) = self
            .closing_labels
            .get_untracked()
            .filter(|_| config.editor.enable_inlay_hints)
        {
            for label in labels {
                if label.range.end.line as usize == line {
                    let source_line = self.buffer.with_untracked(|buffer| {
                        buffer
                            .text()
                            .slice_to_cow(start_offset..end_offset)
                            .into_owned()
                    });
                    let col = crate::dart::closing_labels::inlay_column(
                        &source_line,
                        label.range.end.character as usize,
                    );
                    // Existing source comments already identify the widget.
                    if source_line.get(col..).is_some_and(|tail| {
                        tail.contains(&format!("// {}", label.label))
                    }) {
                        continue;
                    }
                    text.push(PhantomText {
                        kind: PhantomTextKind::InlayHint,
                        col,
                        text: format!(" {} ", label.label),
                        affinity: Some(CursorAffinity::Forward),
                        fg: Some(config.color(SparrowColor::INLAY_HINT_FOREGROUND)),
                        font_size: Some(config.editor.inlay_hint_font_size()),
                        bg: None,
                        under_line: None,
                    });
                }
            }
        }

        let (completion_line, completion_col) = self.completion_pos.get_untracked();
        let completion_text = config
            .editor
            .enable_completion_lens
            .then_some(())
            .and(self.completion_lens.get_untracked())
            // TODO: We're probably missing on various useful completion things to include here!
            .filter(|_| line == completion_line)
            .map(|completion| PhantomText {
                kind: PhantomTextKind::Completion,
                col: completion_col,
                text: completion.clone(),
                fg: Some(config.color(SparrowColor::COMPLETION_LENS_FOREGROUND)),
                font_size: Some(config.editor.completion_lens_font_size()),
                affinity: Some(CursorAffinity::Backward),
                // font_family: Some(config.editor.completion_lens_font_family()),
                bg: None,
                under_line: None,
                // TODO: italics?
            });
        if let Some(completion_text) = completion_text {
            text.push(completion_text);
        }

        // TODO: don't display completion lens and inline completion at the same time
        // and/or merge them so that they can be shifted between like multiple inline completions
        // can
        let (inline_completion_line, inline_completion_col) =
            self.inline_completion_pos.get_untracked();
        let inline_completion_text = config
            .editor
            .enable_inline_completion
            .then_some(())
            .and(self.inline_completion.get_untracked())
            .filter(|_| line == inline_completion_line)
            .map(|completion| PhantomText {
                kind: PhantomTextKind::Completion,
                col: inline_completion_col,
                text: completion.clone(),
                affinity: Some(CursorAffinity::Backward),
                fg: Some(config.color(SparrowColor::COMPLETION_LENS_FOREGROUND)),
                font_size: Some(config.editor.completion_lens_font_size()),
                // font_family: Some(config.editor.completion_lens_font_family()),
                bg: None,
                under_line: None,
                // TODO: italics?
            });
        if let Some(inline_completion_text) = inline_completion_text {
            text.push(inline_completion_text);
        }

        if let Some(preedit) = self.preedit_phantom(
            Some(config.color(SparrowColor::EDITOR_FOREGROUND)),
            line,
        ) {
            text.push(preedit)
        }

        text.sort_by(|a, b| {
            if a.col == b.col {
                a.kind.cmp(&b.kind)
            } else {
                a.col.cmp(&b.col)
            }
        });

        PhantomTextLine { text }
    }

    fn has_multiline_phantom(&self, _: EditorId, _: &EditorStyle) -> bool {
        // TODO: actually check
        true
    }
}
impl CommonAction for Doc {
    fn exec_motion_mode(
        &self,
        _ed: &Editor,
        cursor: &mut Cursor,
        motion_mode: MotionMode,
        range: Range<usize>,
        is_vertical: bool,
        register: &mut Register,
    ) {
        let deltas = self
            .buffer
            .try_update(move |buffer| {
                Action::execute_motion_mode(
                    cursor,
                    buffer,
                    motion_mode,
                    range,
                    is_vertical,
                    register,
                )
            })
            .unwrap();
        self.apply_deltas_with_kind(
            &deltas,
            crate::workspace_undo::ChangeKind::Other,
        );
    }

    fn do_edit(
        &self,
        _ed: &Editor,
        cursor: &mut Cursor,
        cmd: &EditCommand,
        modal: bool,
        register: &mut Register,
        smart_tab: bool,
    ) -> bool {
        let deltas = Doc::do_edit(self, cursor, cmd, modal, register, smart_tab);
        !deltas.is_empty()
    }
}

#[derive(Clone)]
pub struct DocStyling {
    config: ReadSignal<Arc<SparrowConfig>>,
    doc: Rc<Doc>,
}
impl DocStyling {
    fn apply_colorization(
        &self,
        edid: EditorId,
        style: &EditorStyle,
        line: usize,
        attrs: &Attrs,
        attrs_list: &mut AttrsList,
    ) {
        let config = self.config.get_untracked();
        let phantom_text = self.doc.phantom_text(edid, style, line);
        if let Some(bracket_styles) = self.doc.parser.borrow().bracket_pos.get(&line)
        {
            for bracket_style in bracket_styles.iter() {
                if let Some(fg_color) = bracket_style.style.fg_color.as_ref()
                    && let Some(fg_color) = config.style_color(fg_color)
                {
                    let start = phantom_text.col_at(bracket_style.start);
                    let end = phantom_text.col_at(bracket_style.end);
                    attrs_list.add_span(start..end, attrs.clone().color(fg_color));
                }
            }
        }
    }
}
impl Styling for DocStyling {
    fn id(&self) -> u64 {
        self.config.with_untracked(|config| config.id)
    }

    fn font_size(&self, _: EditorId, _line: usize) -> usize {
        self.config
            .with_untracked(|config| config.editor.font_size())
    }

    fn line_height(&self, _: EditorId, _line: usize) -> f32 {
        self.config
            .with_untracked(|config| config.editor.line_height()) as f32
    }

    fn font_family(
        &self,
        _: EditorId,
        _line: usize,
    ) -> std::borrow::Cow<'_, [floem::text::FamilyOwned]> {
        // TODO: cache this
        Cow::Owned(self.config.with_untracked(|config| {
            FamilyOwned::parse_list(&config.editor.font_family).collect()
        }))
    }

    fn weight(&self, _: EditorId, _line: usize) -> floem::text::Weight {
        floem::text::Weight::NORMAL
    }

    fn italic_style(&self, _: EditorId, _line: usize) -> floem::text::Style {
        floem::text::Style::Normal
    }

    fn stretch(&self, _: EditorId, _line: usize) -> floem::text::Stretch {
        floem::text::Stretch::Normal
    }

    fn indent_line(&self, _: EditorId, line: usize, line_content: &str) -> usize {
        if line_content.trim().is_empty() {
            let text = self.doc.rope_text();
            let offset = text.offset_of_line(line);
            if let Some(offset) =
                self.doc.syntax.with_untracked(|s| s.parent_offset(offset))
            {
                return text.line_of_offset(offset);
            }
        }

        line
    }

    fn tab_width(&self, _: EditorId, _line: usize) -> usize {
        self.config.with_untracked(|config| config.editor.tab_width)
    }

    fn atomic_soft_tabs(&self, _: EditorId, _line: usize) -> bool {
        self.config
            .with_untracked(|config| config.editor.atomic_soft_tabs)
    }

    fn apply_attr_styles(
        &self,
        edid: EditorId,
        style: &EditorStyle,
        line: usize,
        default: Attrs,
        attrs_list: &mut AttrsList,
    ) {
        let config = self.doc.common.config.get_untracked();

        self.apply_colorization(edid, style, line, &default, attrs_list);

        let phantom_text = self.doc.phantom_text(edid, style, line);
        for line_style in self.doc.line_style(line).iter() {
            if let Some(fg_color) = line_style.style.fg_color.as_ref()
                && let Some(fg_color) = config.style_color(fg_color)
            {
                let start = phantom_text.col_at(line_style.start);
                let end = phantom_text.col_at(line_style.end);
                attrs_list.add_span(start..end, default.clone().color(fg_color));
            }
        }
        let (line_start, line_end) = self.doc.buffer.with_untracked(|b| {
            (b.offset_of_line(line), b.offset_of_line(line + 1))
        });
        self.doc
            .diagnostics
            .diagnostics_span
            .with_untracked(|diagnostics| {
                for (range, diagnostic) in
                    diagnostics.iter_chunks(line_start..line_end)
                {
                    if diagnostic.tags.as_ref().is_some_and(|tags| {
                        tags.contains(&lsp_types::DiagnosticTag::UNNECESSARY)
                    }) {
                        let start = phantom_text.col_after(
                            range.start().max(line_start) - line_start,
                            true,
                        );
                        let end = phantom_text.col_after(
                            range.end().min(line_end) - line_start,
                            false,
                        );
                        if start < end {
                            attrs_list.add_span(
                                start..end,
                                default
                                    .clone()
                                    .color(config.color(SparrowColor::EDITOR_DIM)),
                            );
                        }
                    }
                }
            });
    }

    fn apply_layout_styles(
        &self,
        edid: EditorId,
        style: &EditorStyle,
        line: usize,
        layout_line: &mut TextLayoutLine,
    ) {
        let doc = &self.doc;
        let config = doc.common.config.get_untracked();

        layout_line.extra_style.clear();
        let layout = &layout_line.text;

        let phantom_text = doc.phantom_text(edid, style, line);

        let phantom_styles = phantom_text
            .offset_size_iter()
            .filter(move |(_, _, _, p)| p.bg.is_some() || p.under_line.is_some())
            .flat_map(move |(col_shift, size, col, phantom)| {
                let start = col + col_shift;
                let end = start + size;

                extra_styles_for_range(
                    layout,
                    start,
                    end,
                    phantom.bg,
                    phantom.under_line,
                    None,
                )
            });
        layout_line.extra_style.extend(phantom_styles);

        let (start_offset, end_offset) = doc.buffer.with_untracked(|buffer| {
            (buffer.offset_of_line(line), buffer.offset_of_line(line + 1))
        });

        let mut max_severity: Option<DiagnosticSeverity> = None;
        doc.diagnostics.diagnostics_span.with_untracked(|diags| {
            diags
                .iter_chunks(start_offset..end_offset)
                .for_each(|(iv, diag)| {
                    let start = iv.start();
                    let end = iv.end();

                    if start <= end_offset && end >= start_offset {
                        let start = start.max(start_offset) - start_offset;
                        let end = end.min(end_offset) - start_offset;
                        let start = phantom_text.col_after(start, true);
                        let end = phantom_text.col_after(end, false);

                        if diag.tags.as_ref().is_some_and(|tags| {
                            tags.contains(&lsp_types::DiagnosticTag::DEPRECATED)
                        }) {
                            let styles = extra_styles_for_range(
                                layout,
                                start,
                                end,
                                None,
                                Some(config.color(SparrowColor::EDITOR_FOREGROUND)),
                                None,
                            )
                            .map(|mut style| {
                                style.height *= 0.55;
                                style
                            });
                            layout_line.extra_style.extend(styles);
                            return;
                        }
                        if diag.severity.is_some_and(|severity| {
                            severity >= DiagnosticSeverity::HINT
                        }) {
                            return;
                        }

                        match (diag.severity, max_severity) {
                            (Some(severity), Some(max)) => {
                                if severity < max {
                                    max_severity = Some(severity);
                                }
                            }
                            (Some(severity), None) => {
                                max_severity = Some(severity);
                            }
                            _ => {}
                        }

                        let color_name = match diag.severity {
                            Some(DiagnosticSeverity::ERROR) => {
                                SparrowColor::SPARROW_ERROR
                            }
                            _ => SparrowColor::SPARROW_WARN,
                        };
                        let color = config.color(color_name);
                        let styles = extra_styles_for_range(
                            layout,
                            start,
                            end,
                            None,
                            None,
                            Some(color),
                        );
                        layout_line.extra_style.extend(styles);
                    }
                });
        });

        // Add the styling for the diagnostic severity, if applicable
        if let Some(max_severity) =
            max_severity.filter(|_| config.editor.enable_error_lens)
        {
            let theme_prop = if max_severity == DiagnosticSeverity::ERROR {
                SparrowColor::ERROR_LENS_ERROR_BACKGROUND
            } else if max_severity == DiagnosticSeverity::WARNING {
                SparrowColor::ERROR_LENS_WARNING_BACKGROUND
            } else {
                SparrowColor::ERROR_LENS_OTHER_BACKGROUND
            };

            let size = layout.size();
            let x1 = if !config.editor.error_lens_end_of_line {
                let error_end_x = size.width;
                Some(error_end_x.max(size.width))
            } else {
                None
            };

            // TODO(minor): Should we show the background only on wrapped lines that have the
            // diagnostic actually on that line?
            // That would make it more obvious where it is from and matches other editors.
            layout_line.extra_style.push(LineExtraStyle {
                x: 0.0,
                y: 0.0,
                width: x1,
                height: size.height,
                bg_color: Some(config.color(theme_prop)),
                under_line: None,
                wave_line: None,
            });
        }
    }

    fn paint_caret(&self, edid: EditorId, _line: usize) -> bool {
        let Some(e_data) = self.doc.editor_data(edid) else {
            return true;
        };

        // If the find is active, then we don't want to paint the caret
        !e_data.find_focus.get_untracked()
    }
}

impl std::fmt::Debug for Doc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&format!("Document {:?}", self.buffer_id))
    }
}

/// Get the previous unmatched character `c` from the `offset` using `syntax` if applicable
fn syntax_prev_unmatched(
    buffer: &Buffer,
    syntax: &Syntax,
    c: char,
    offset: usize,
) -> Option<usize> {
    if syntax.layers.is_some() {
        syntax.find_tag(offset, true, &CharBuffer::new(c))
    } else {
        WordCursor::new(buffer.text(), offset).previous_unmatched(c)
    }
}

fn should_blink(
    focus: RwSignal<Focus>,
    keyboard_focus: RwSignal<Option<ViewId>>,
) -> impl Fn() -> bool {
    move || {
        let Some(focus) = focus.try_get_untracked() else {
            return false;
        };
        if matches!(
            focus,
            Focus::Workbench
                | Focus::Palette
                | Focus::Panel(PanelKind::Plugin)
                | Focus::Panel(PanelKind::Search)
                | Focus::Panel(PanelKind::SourceControl)
        ) {
            return true;
        }

        if keyboard_focus.get_untracked().is_some() {
            return true;
        }
        false
    }
}

pub(crate) fn extra_styles_for_range(
    text_layout: &TextLayout,
    start: usize,
    end: usize,
    bg_color: Option<Color>,
    under_line: Option<Color>,
    wave_line: Option<Color>,
) -> impl Iterator<Item = LineExtraStyle> + '_ {
    let start_hit = text_layout.hit_position(start);
    let end_hit = text_layout.hit_position(end);

    text_layout
        .layout_runs()
        .enumerate()
        .filter_map(move |(current_line, run)| {
            if current_line < start_hit.line || current_line > end_hit.line {
                return None;
            }

            let x = if current_line == start_hit.line {
                start_hit.point.x
            } else {
                run.glyphs.first().map(|g| g.x).unwrap_or(0.0) as f64
            };
            let end_x = if current_line == end_hit.line {
                end_hit.point.x
            } else {
                run.glyphs.last().map(|g| g.x + g.w).unwrap_or(0.0) as f64
            };
            let width = end_x - x;

            if width == 0.0 {
                return None;
            }

            let height = (run.max_ascent + run.max_descent) as f64;
            let y = run.line_y as f64 - run.max_ascent as f64;

            Some(LineExtraStyle {
                x,
                y,
                width: Some(width),
                height,
                bg_color,
                under_line,
                wave_line,
            })
        })
}

/// A successful disk write must still match the editor revision before a caller
/// starts a process that reads the file.
fn saved_revision_result(
    saved: u64,
    current: u64,
    response: Result<ProxyResponse, sparrow_rpc::RpcError>,
) -> Result<(), String> {
    match response {
        Ok(ProxyResponse::SaveResponse {}) if saved == current => Ok(()),
        Ok(ProxyResponse::SaveResponse {}) => Err(
            "The document changed while saving. Run the command again to use the latest changes."
                .into(),
        ),
        Err(error) => Err(error.message),
        Ok(_) => Err("Unexpected response while saving the document.".into()),
    }
}

fn needs_line_ending_normalization(buffer: &Buffer) -> bool {
    // Floem can return an identity delta when all line endings already match.
    // Applying it would create an undo group and discard pending redos.
    buffer
        .line_ending()
        .normalize_delta(buffer.text())
        .is_some_and(|delta| !delta.is_identity())
}

#[cfg(test)]
mod document_highlight_tests {
    use super::*;
    use lsp_types::{DocumentHighlight as LspHighlight, Position, Range};

    #[test]
    fn occurrences_wrap_in_both_directions_and_keep_utf16_positions() {
        let buffer = Buffer::new("x('🙂'); x(); x();\n");
        let highlight = |start| LspHighlight {
            range: Range::new(Position::new(0, start), Position::new(0, start + 1)),
            kind: None,
        };
        let ranges = DocumentHighlight::from_lsp(
            &buffer,
            vec![
                highlight(14),
                highlight(0),
                highlight(9),
                highlight(9),
                highlight(80),
            ],
        );
        assert_eq!(
            ranges.iter().map(|range| range.start).collect::<Vec<_>>(),
            [0, 11, 16]
        );
        assert_eq!(
            DocumentHighlight::adjacent_start(&ranges, 0, true),
            Some(16)
        );
        assert_eq!(
            DocumentHighlight::adjacent_start(&ranges, 16, false),
            Some(0)
        );
        assert_eq!(
            DocumentHighlight::adjacent_start(&ranges, 11, false),
            Some(16)
        );
        assert_eq!(DocumentHighlight::adjacent_start(&ranges, 6, false), None);
    }
}

#[cfg(test)]
mod save_result_tests {
    use super::*;

    #[test]
    fn external_change_notifies_for_dirty_documents_without_reloading() {
        assert_eq!(
            external_file_change_action(false, false),
            ExternalFileChangeAction::PreserveLocalAndNotify
        );
        assert_eq!(
            external_file_change_action(true, false),
            ExternalFileChangeAction::Reload
        );
        assert_eq!(
            external_file_change_action(false, true),
            ExternalFileChangeAction::Unchanged
        );
    }

    #[test]
    fn external_delete_preserves_dirty_documents_and_removes_pristine_ones() {
        assert_eq!(
            external_file_delete_action(false),
            ExternalFileDeleteAction::PreserveLocalAndNotify
        );
        assert_eq!(
            external_file_delete_action(true),
            ExternalFileDeleteAction::RemoveDocument
        );
    }

    #[test]
    fn distinct_external_change_kinds_each_get_a_notification() {
        assert!(!should_notify_external_file_change(
            Some(ExternalFileChangeNotification::Changed),
            ExternalFileChangeNotification::Changed,
        ));
        assert!(should_notify_external_file_change(
            Some(ExternalFileChangeNotification::Changed),
            ExternalFileChangeNotification::Deleted,
        ));
    }

    #[test]
    fn normalizing_matching_line_endings_preserves_redo() {
        let mut buffer = Buffer::new("original\n");
        buffer.edit(
            &[(Selection::caret(0), "// suppression\n")],
            EditType::Other,
        );
        buffer.do_undo().unwrap();

        assert!(!needs_line_ending_normalization(&buffer));
        buffer.set_pristine();
        assert!(buffer.do_redo().is_some());
        assert_eq!(buffer.text().to_string(), "// suppression\noriginal\n");

        buffer.set_line_ending(LineEnding::CrLf);
        assert!(needs_line_ending_normalization(&buffer));
    }

    #[test]
    fn workflow_save_requires_matching_revision_and_propagates_disk_errors() {
        assert!(
            saved_revision_result(4, 4, Ok(ProxyResponse::SaveResponse {})).is_ok()
        );
        assert!(
            saved_revision_result(4, 5, Ok(ProxyResponse::SaveResponse {}))
                .unwrap_err()
                .contains("changed while saving")
        );
        let result = saved_revision_result(
            4,
            4,
            Err(sparrow_rpc::RpcError {
                code: 0,
                message: "Permission denied".into(),
            }),
        );
        assert_eq!(result.unwrap_err(), "Permission denied");
    }
}

fn last_delta_offset<'a>(
    mut deltas: impl DoubleEndedIterator<Item = &'a RopeDelta>,
) -> Option<usize> {
    deltas
        .rfind(|delta| !delta.is_identity())
        .map(|delta| delta.summary().0.start())
}

fn minimal_marker_delta(old: &Rope, new: &Rope) -> RopeDelta {
    let old_text = old.to_string();
    let new_text = new.to_string();
    let prefix = old_text
        .chars()
        .zip(new_text.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = old_text[prefix..]
        .chars()
        .rev()
        .zip(new_text[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    RopeDelta::simple_edit(
        Interval::new(prefix, old.len() - suffix),
        Rope::from(&new_text[prefix..new.len() - suffix]),
        old.len(),
    )
}
#[cfg(test)]
mod gutter_reload_tests {
    use super::*;
    #[test]
    fn reload_preserves_markers_and_tracks_inserted_lines_with_unicode() {
        let old = Rope::from("// café\nfirst\nsecond\nlast\n");
        let same_line_edit = Rope::from("// café\nfirst changed\nsecond\nlast\n");
        let delta = minimal_marker_delta(&old, &same_line_edit);
        let offset =
            Transformer::new(&delta).transform(old.offset_of_line(2), false);
        assert_eq!(same_line_edit.line_of_offset(offset), 2);
        let inserted = Rope::from("// café\ninserted\nfirst\nsecond\nlast\n");
        let delta = minimal_marker_delta(&old, &inserted);
        let offset =
            Transformer::new(&delta).transform(old.offset_of_line(2), false);
        assert_eq!(inserted.line_of_offset(offset), 3);
        assert_eq!(delta.apply(&old).to_string(), inserted.to_string());
    }
}

#[cfg(test)]
mod last_edit_tests {
    use super::*;

    #[test]
    fn finds_the_last_actual_edit_after_a_trailing_no_op() {
        let first = RopeDelta::simple_edit(Interval::new(0, 0), Rope::from("a"), 3);
        let last = RopeDelta::simple_edit(Interval::new(3, 4), Rope::from(""), 4);
        let identity =
            RopeDelta::simple_edit(Interval::new(0, 0), Rope::from(""), 3);
        assert_eq!(
            last_delta_offset([&first, &last, &identity].into_iter()),
            Some(3)
        );
        assert_eq!(last_delta_offset([&identity].into_iter()), None);
    }
}
