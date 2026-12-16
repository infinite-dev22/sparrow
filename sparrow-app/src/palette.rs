pub(crate) mod view;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    time::Instant,
};

use self::{
    item::{PaletteItem, PaletteItemContent},
    kind::PaletteKind,
};
use crate::{
    command::{
        CommandExecuted, CommandKind, InternalCommand, SparrowCommand, WindowCommand,
    },
    db::SparrowDb,
    debug::{RunDebugConfigs, RunDebugMode},
    editor::{
        EditorData,
        location::{EditorLocation, EditorPosition},
    },
    keypress::{KeyPressData, KeyPressFocus, condition::Condition},
    main_split::MainSplitData,
    outline::OutlineData,
    source_control::SourceControlData,
    window_tab::{CommonData, Focus},
    workspace::{SparrowWorkspace, SparrowWorkspaceType, SshHost},
};
use anyhow::Result;
use floem::{
    ext_event::{create_ext_action, create_signal_from_channel},
    keyboard::Modifiers,
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, batch,
        use_context,
    },
    views::editor::id::EditorId,
};
use im::Vector;
use itertools::Itertools;
use lapce_xi_rope::Rope;
use lsp_types::{DocumentSymbol, DocumentSymbolResponse};
use nucleo::Utf32Str;
use sparrow_core::{
    buffer::rope_text::RopeText, command::FocusCommand, language::SparrowLanguage,
    line_ending::LineEnding, mode::Mode, movement::Movement, selection::Selection,
    syntax::Syntax,
};
use sparrow_rpc::{
    buffer::BufferId,
    proxy::{PathRequest, ProxyResponse},
};
use strum::{EnumMessage, IntoEnumIterator};
use tracing::error;

mod clipboard;
mod context_info;
pub mod item;
pub mod kind;
mod usages;
mod workspace_symbols;

pub const DEFAULT_RUN_TOML: &str = include_str!("../../defaults/run.toml");

#[derive(Clone, PartialEq, Eq)]
pub enum PaletteStatus {
    Inactive,
    Started,
    Done,
}

#[derive(Clone, Debug)]
pub struct PaletteInput {
    pub input: String,
    pub kind: PaletteKind,
}

impl PaletteInput {
    /// Update the current input in the palette, and the kind of palette it is
    pub fn update_input(&mut self, input: String, kind: PaletteKind) {
        self.kind = kind.get_palette_kind(&input);
        self.input = self.kind.get_input(&input).to_string();
    }
}

#[derive(Clone)]
pub struct PaletteData {
    run_id_counter: Arc<AtomicU64>,
    pub run_id: RwSignal<u64>,
    pub workspace: Arc<SparrowWorkspace>,
    pub status: RwSignal<PaletteStatus>,
    pub index: RwSignal<usize>,
    pub preselect_index: RwSignal<Option<usize>>,
    pub items: RwSignal<im::Vector<PaletteItem>>,
    filtered_items: RwSignal<Vector<PaletteItem>>,
    pub input: RwSignal<PaletteInput>,
    pub(crate) kind: RwSignal<PaletteKind>,
    pub input_editor: EditorData,
    pub preview_editor: EditorData,
    pub has_preview: RwSignal<bool>,
    pub keypress: ReadSignal<KeyPressData>,
    /// Listened on for which entry in the palette has been clicked
    pub clicked_index: RwSignal<Option<usize>>,
    pub executed_commands: Rc<RefCell<HashMap<String, Instant>>>,
    pub executed_run_configs: Rc<RefCell<HashMap<(RunDebugMode, String), Instant>>>,
    pub main_split: MainSplitData,
    outline: OutlineData,
    pub references: RwSignal<Vec<EditorLocation>>,
    source_message: RwSignal<String>,
    paste_target: RwSignal<Option<(EditorId, BufferId)>>,
    pub source_control: SourceControlData,
    pub common: Rc<CommonData>,
    left_diff_path: RwSignal<Option<PathBuf>>,
    file_chooser_directory: RwSignal<Option<PathBuf>>,
}

impl std::fmt::Debug for PaletteData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaletteData").finish()
    }
}

impl PaletteData {
    pub fn new(
        cx: Scope,
        workspace: Arc<SparrowWorkspace>,
        main_split: MainSplitData,
        outline: OutlineData,
        keypress: ReadSignal<KeyPressData>,
        source_control: SourceControlData,
        common: Rc<CommonData>,
    ) -> Self {
        let status = cx.create_rw_signal(PaletteStatus::Inactive);
        let items = cx.create_rw_signal(im::Vector::new());
        let preselect_index = cx.create_rw_signal(None);
        let index = cx.create_rw_signal(0);
        let references = cx.create_rw_signal(Vec::new());
        let input = cx.create_rw_signal(PaletteInput {
            input: "".to_string(),
            kind: PaletteKind::File,
        });
        let kind = cx.create_rw_signal(PaletteKind::File);
        let input_editor = main_split.editors.make_local(cx, common.clone());
        let preview_editor = main_split.editors.make_local(cx, common.clone());
        let has_preview = cx.create_rw_signal(false);
        let run_id = cx.create_rw_signal(0);
        let run_id_counter = Arc::new(AtomicU64::new(0));

        let (run_tx, run_rx) = channel();
        {
            let run_id = run_id.read_only();
            let input = input.read_only();
            let items = items.read_only();
            let tx = run_tx;
            {
                let tx = tx.clone();
                // this effect only monitors items change
                cx.create_effect(move |_| {
                    let items = items.get();
                    let input = input.get_untracked();
                    let run_id = run_id.get_untracked();
                    let preselect_index =
                        preselect_index.try_update(|i| i.take()).unwrap();
                    if let Err(err) =
                        tx.send((run_id, input.input, items, preselect_index))
                    {
                        tracing::error!("{:?}", err);
                    }
                });
            }
            // this effect only monitors input change
            cx.create_effect(move |last_kind| {
                let input = input.get();
                let kind = input.kind;
                if last_kind != Some(kind) {
                    return kind;
                }
                let items = items.get_untracked();
                let run_id = run_id.get_untracked();
                if let Err(err) = tx.send((run_id, input.input, items, None)) {
                    tracing::error!("{:?}", err);
                }
                kind
            });
        }
        let (resp_tx, resp_rx) = channel();
        {
            let run_id = run_id_counter.clone();
            std::thread::Builder::new()
                .name("PaletteUpdateProcess".to_owned())
                .spawn(move || {
                    Self::update_process(run_id, run_rx, resp_tx);
                })
                .unwrap();
        }
        let filtered_items = cx.create_rw_signal(Vector::new());
        {
            let resp = create_signal_from_channel(resp_rx);
            let run_id = run_id.read_only();
            let input = input.read_only();
            cx.create_effect(move |_| {
                if let Some((
                    filter_run_id,
                    filter_input,
                    new_items,
                    preselect_index,
                )) = resp.get()
                    && run_id.get_untracked() == filter_run_id
                    && input.get_untracked().input == filter_input
                {
                    filtered_items.set(new_items);
                    let i = preselect_index.unwrap_or(0);
                    index.set(i);
                }
            });
        }

        let clicked_index = cx.create_rw_signal(Option::<usize>::None);
        let left_diff_path = cx.create_rw_signal(None);
        let cached_path = cx.create_rw_signal(None);

        let palette = Self {
            run_id_counter,
            main_split,
            outline,
            run_id,
            workspace,
            status,
            index,
            preselect_index,
            items,
            filtered_items,
            input_editor,
            preview_editor,
            has_preview,
            input,
            kind,
            keypress,
            clicked_index,
            executed_commands: Rc::new(RefCell::new(HashMap::new())),
            executed_run_configs: Rc::new(RefCell::new(HashMap::new())),
            references,
            source_message: cx.create_rw_signal(String::new()),
            paste_target: cx.create_rw_signal(None),
            source_control,
            common,
            left_diff_path,
            file_chooser_directory: cached_path,
        };

        {
            let palette = palette.clone();
            let clicked_index = clicked_index.read_only();
            let index = index.write_only();
            cx.create_effect(move |_| {
                if let Some(clicked_index) = clicked_index.get() {
                    index.set(clicked_index);
                    palette.select();
                }
            });
        }

        {
            let palette = palette.clone();
            let doc = palette.input_editor.doc();
            let input = palette.input;
            let status = palette.status.read_only();
            let preset_kind = palette.kind.read_only();
            // Monitors when the palette's input changes, so that it can update the stored input
            // and kind of palette.
            cx.create_effect(move |last_input| {
                // TODO(minor, perf): this could have perf issues if the user accidentally pasted a huge amount of text into the palette.
                let new_input = doc.buffer.with(|buffer| buffer.to_string());

                if status.get() == PaletteStatus::Inactive {
                    // If the status is inactive, we set the input to None,
                    // so that when we actually run the palette, the input
                    // can be compared with this None.
                    return None;
                }

                let last_input: Option<(String, PaletteKind)> = last_input.flatten();
                let preset_kind = preset_kind.get_untracked();
                let state = (new_input, preset_kind);
                let preset_changed = last_input
                    .as_ref()
                    .is_none_or(|(_, previous)| *previous != preset_kind);

                if last_input.as_ref() != Some(&state) {
                    let new_kind = input
                        .try_update(|input| {
                            let kind = input.kind;
                            input.update_input(state.0.clone(), preset_kind);
                            if preset_changed || kind != input.kind {
                                Some(input.kind)
                            } else {
                                None
                            }
                        })
                        .unwrap();
                    if let Some(new_kind) = new_kind {
                        palette.run_inner(new_kind);
                    } else {
                        let kind = input.with_untracked(|i| i.kind);
                        if kind == PaletteKind::ClipboardHistory {
                            // A previous query's selection must never paste while filtering.
                            palette.filtered_items.set(Vector::new());
                        }
                        if matches!(
                            kind,
                            PaletteKind::WorkspaceSymbol
                                | PaletteKind::WorkspaceClass
                                | PaletteKind::PubPackage
                        ) {
                            palette.run_inner(kind);
                        }
                    }
                }
                Some(state)
            });
        }

        {
            let palette = palette.clone();
            cx.create_effect(move |_| {
                let _ = palette.index.get();
                palette.preview();
            });
        }

        {
            let palette = palette.clone();
            cx.create_effect(move |_| {
                let focus = palette.common.focus.get();
                if focus != Focus::Palette
                    && palette.status.get_untracked() != PaletteStatus::Inactive
                {
                    palette.cancel();
                }
            });
        }

        palette
    }

    /// Start and focus the palette for the given kind.
    pub fn run(&self, kind: PaletteKind) {
        batch(|| {
            self.common.focus.set(Focus::Palette);
            self.status.set(PaletteStatus::Started);
            let symbol = kind.symbol();
            self.kind.set(kind);
            // Refresh the palette input with only the symbol prefix, losing old content.
            self.input_editor.doc().reload(Rope::from(symbol), true);
            self.input_editor
                .cursor()
                .update(|cursor| cursor.set_insert(Selection::caret(symbol.len())));
        });
    }

    /// Get the placeholder text to use in the palette input field.
    pub fn placeholder_text(&self) -> &'static str {
        match self.kind.get() {
            PaletteKind::ClipboardHistory => "Search clipboard history",
            PaletteKind::Bookmarks => "Search line bookmarks",
            PaletteKind::QuickDefinition => "Filter definitions",
            PaletteKind::ContextInfo => "Filter enclosing declarations",
            PaletteKind::ShowUsages => "Filter usages by path or line",
            PaletteKind::RecentFiles => "Search recent files",
            PaletteKind::RecentLocations => "Search recent locations",
            PaletteKind::RecentEdits => "Search recent edit locations",
            PaletteKind::SshHost => {
                "Type [user@]host or select a previously connected workspace below"
            }
            PaletteKind::DiffFiles => {
                if self.left_diff_path.with(Option::is_some) {
                    "Select right file"
                } else {
                    "Seleft left file"
                }
            }
            _ => "",
        }
    }

    /// Execute the internal behavior of the palette for the given kind. This ignores updating and
    /// focusing the palette input.
    fn run_inner(&self, kind: PaletteKind) {
        self.has_preview.set(false);

        let run_id = self.run_id_counter.fetch_add(1, Ordering::Relaxed) + 1;
        self.run_id.set(run_id);

        match kind {
            PaletteKind::PaletteHelp => self.get_palette_help(),
            PaletteKind::File | PaletteKind::DiffFiles => {
                self.get_files();
            }
            PaletteKind::FileChooser => {
                self.get_files_in_file_chooser_dir();
            }
            PaletteKind::HelpAndFile => self.get_palette_help_and_file(),
            PaletteKind::Line => {
                self.get_lines();
            }
            PaletteKind::Command => {
                self.get_commands();
            }
            PaletteKind::Workspace => {
                self.get_workspaces();
            }
            PaletteKind::ClipboardHistory => {
                let target = self
                    .main_split
                    .active_editor
                    .get_untracked()
                    .map(|editor| (editor.id(), editor.doc().buffer_id));
                self.paste_target.set(target);
                let items: Vector<_> = self
                    .common
                    .clipboard_history
                    .entries()
                    .into_iter()
                    .map(clipboard::item)
                    .collect();
                self.source_message.set(if items.is_empty() {
                    "Copy or cut text in the editor to add it here.".into()
                } else {
                    "No matching clipboard entries".into()
                });
                self.filtered_items.set(items.clone());
                self.index.set(0);
                self.items.set(items);
            }
            PaletteKind::RecentFiles => {
                self.filtered_items.set(Vector::new());
                self.get_recent_files();
            }
            PaletteKind::RecentLocations | PaletteKind::RecentEdits => {
                self.filtered_items.set(Vector::new());
                self.get_recent_locations(kind == PaletteKind::RecentEdits);
            }
            PaletteKind::Bookmarks => {
                self.filtered_items.set(Vector::new());
                self.get_bookmarks();
            }
            PaletteKind::Reference | PaletteKind::QuickDefinition => {
                if kind == PaletteKind::QuickDefinition {
                    self.filtered_items.set(Vector::new());
                }
                self.get_references();
            }
            PaletteKind::ShowUsages => self.get_usages(),
            PaletteKind::ContextInfo => self.get_context_info(),
            PaletteKind::DocumentSymbol => {
                self.get_document_symbols();
            }
            PaletteKind::WorkspaceSymbol | PaletteKind::WorkspaceClass => {
                self.get_workspace_symbols(kind);
            }
            PaletteKind::SshHost => {
                self.get_ssh_hosts();
            }
            #[cfg(windows)]
            PaletteKind::WslHost => {
                self.get_wsl_hosts();
            }
            PaletteKind::RunAndDebug => {
                self.get_run_configs();
            }
            PaletteKind::ColorTheme => {
                self.get_color_themes();
            }
            PaletteKind::IconTheme => {
                self.get_icon_themes();
            }
            PaletteKind::Language => {
                self.get_languages();
            }
            PaletteKind::LineEnding => {
                self.get_line_endings();
            }
            PaletteKind::SCMReferences => {
                self.get_scm_references();
            }
            PaletteKind::TerminalProfile => self.get_terminal_profiles(),
            PaletteKind::PubPackage => self.get_pub_packages(),
        }
    }

    /// Initialize the palette with a list of the available palette kinds.
    fn get_palette_help(&self) {
        let items = self.get_palette_help_items();
        self.items.set(items);
    }

    fn get_files_in_file_chooser_dir(&self) {
        let input = self.file_chooser_directory.get_untracked();
        let items_set = self.items.write_only();
        let internal_command_sender = self.common.internal_command;
        let file_chooser_directory_writer = self.file_chooser_directory.write_only();
        let send =
            create_ext_action(self.common.scope, move |result| match result {
                Ok(ProxyResponse::ReadDirResponse { items, dir }) => {
                    let mut palette_items = Vec::new();
                    let main_path = dir.path.clone();
                    palette_items.push(PaletteItem {
                        content: PaletteItemContent::ConfirmFileChooserEntry {
                            full_path: main_path.clone(),
                        },
                        filter_text: main_path
                            .file_name()
                            .unwrap_or(&OsString::from("/"))
                            .to_str()
                            .unwrap()
                            .to_string(),
                        score: 0,
                        indices: vec![],
                    });
                    if let Some(parent) = main_path.parent() {
                        palette_items.push(PaletteItem {
                            content: PaletteItemContent::FileChooserEntry {
                                path: parent.to_path_buf(),
                                full_path: parent.to_path_buf(),
                                is_dir: true,
                            },
                            filter_text: "..".to_string(),
                            score: 0,
                            indices: vec![],
                        });
                    }
                    for item in items {
                        palette_items.push(PaletteItem {
                            content: PaletteItemContent::FileChooserEntry {
                                path: item.path.clone(),
                                full_path: item.path.clone(),
                                is_dir: item.is_dir,
                            },
                            filter_text: item
                                .path
                                .file_name()
                                .unwrap()
                                .to_str()
                                .unwrap()
                                .to_string(),
                            score: 0,
                            indices: vec![],
                        });
                    }
                    // let item_len = palette_items.len();
                    items_set.set(palette_items.into());
                }
                _ => {
                    internal_command_sender.send(InternalCommand::ShowAlert {
                        title: "Error loading files.".to_string(),
                        msg: "Could not load file picker.".to_string(),
                        buttons: Vec::new(),
                    });
                    file_chooser_directory_writer.set(None);
                }
            });
        let input = match input {
            None => PathRequest::Home,
            Some(path) => PathRequest::Path(path),
        };
        self.common.proxy.read_dir(input, send);
    }

    fn get_palette_help_items(&self) -> Vector<PaletteItem> {
        PaletteKind::iter()
            .filter_map(|kind| {
                // Don't include PaletteHelp as the user is already here.
                (kind != PaletteKind::PaletteHelp)
                    .then(|| {
                        let symbol = kind.symbol();

                        // Only include palette kinds accessible by typing a prefix into the
                        // palette.
                        (kind == PaletteKind::File || !symbol.is_empty())
                            .then_some(kind)
                    })
                    .flatten()
            })
            .filter_map(|kind| kind.command().map(|cmd| (kind, cmd)))
            .map(|(kind, cmd)| {
                let description = kind.symbol().to_string()
                    + " "
                    + cmd.get_message().unwrap_or("");

                PaletteItem {
                    content: PaletteItemContent::PaletteHelp { cmd },
                    filter_text: description,
                    score: 0,
                    indices: vec![],
                }
            })
            .collect()
    }

    fn get_palette_help_and_file(&self) {
        let help_items: Vector<PaletteItem> = self.get_palette_help_items();
        self.get_files_and_prepend(Some(help_items));
    }

    // get the files in the current workspace
    // and prepend items if prepend is some
    // e.g. help_and_file
    fn get_files_and_prepend(&self, prepend: Option<im::Vector<PaletteItem>>) {
        let workspace = self.workspace.clone();
        let set_items = self.items.write_only();
        let run_id = self.run_id;
        let run = run_id.get_untracked();
        let status = self.status;
        let send =
            create_ext_action(self.common.scope, move |items: Vec<PathBuf>| {
                if run_id.get_untracked() != run
                    || status.get_untracked() == PaletteStatus::Inactive
                {
                    return;
                }
                let items = items
                    .into_iter()
                    .map(|full_path| file_item(workspace.path.as_deref(), full_path))
                    .collect::<im::Vector<_>>();
                let mut new_items = im::Vector::new();
                if let Some(prepend) = prepend {
                    new_items.append(prepend);
                }
                new_items.append(items);
                set_items.set(new_items);
            });
        self.common.proxy.get_files(move |result| {
            if let Ok(ProxyResponse::GetFilesResponse { items }) = result {
                send(items);
            }
        });
    }

    /// Initialize the palette with the files in the current workspace.
    fn get_files(&self) {
        self.get_files_and_prepend(None);
    }

    fn get_recent_files(&self) {
        let paths = self
            .common
            .recent_files
            .with_untracked(|files| files.paths().to_vec());
        let current =
            self.main_split
                .active_editor
                .get_untracked()
                .and_then(|editor| {
                    editor
                        .doc()
                        .content
                        .with_untracked(|content| content.path().cloned())
                });
        let root = self.workspace.path.clone();
        let local = self.workspace.kind.is_local();
        let unsaved: std::collections::HashSet<_> =
            self.main_split.docs.with_untracked(|docs| {
                paths
                    .iter()
                    .filter(|path| {
                        docs.get(*path)
                            .is_some_and(|doc| doc.loaded() && !doc.is_pristine())
                    })
                    .cloned()
                    .collect()
            });
        let palette = self.clone();
        let run = self.run_id.get_untracked();
        let send =
            create_ext_action(self.common.scope, move |paths: Vec<PathBuf>| {
                if palette.run_id.get_untracked() != run
                    || palette.status.get_untracked() == PaletteStatus::Inactive
                {
                    return;
                }
                if paths.len() > 1
                    && paths.first() == current.as_ref()
                    && palette.input.with_untracked(|input| input.input.is_empty())
                {
                    palette.preselect_index.set(Some(1));
                }
                palette.items.set(
                    paths
                        .into_iter()
                        .map(|path| file_item(root.as_deref(), path))
                        .collect(),
                );
            });
        rayon::spawn(move || {
            let available = paths
                .into_iter()
                .filter(|path| !local || path.is_file() || unsaved.contains(path))
                .collect();
            send(available);
        });
    }

    fn get_recent_locations(&self, edited_only: bool) {
        let locations = self
            .common
            .recent_locations
            .with_untracked(|history| history.entries(edited_only).to_vec());
        let root = self.workspace.path.as_deref();
        let items = self.main_split.docs.with_untracked(|docs| {
            locations
                .into_iter()
                .map(|entry| {
                    let path = root
                        .and_then(|root| entry.path.strip_prefix(root).ok())
                        .unwrap_or(&entry.path);
                    let line = entry.position.line as usize;
                    let mut label = format!("{}:{}", path.display(), line + 1);
                    if let Some(doc) = docs.get(&entry.path)
                        && doc.loaded()
                    {
                        let snippet = doc.buffer.with_untracked(|buffer| {
                            recent_location_excerpt(buffer.text(), line)
                        });
                        if !snippet.is_empty() {
                            label.push_str("   ");
                            label.push_str(&snippet);
                        }
                    }
                    PaletteItem {
                        content: PaletteItemContent::SourceLocation {
                            location: EditorLocation {
                                path: entry.path,
                                position: Some(EditorPosition::Position(
                                    entry.position,
                                )),
                                scroll_offset: None,
                                ignore_unconfirmed: false,
                                same_editor_tab: false,
                            },
                        },
                        filter_text: label,
                        score: 0,
                        indices: Vec::new(),
                    }
                })
                .collect()
        });
        self.items.set(items);
    }

    /// Initialize the palette with the lines in the current document.
    fn get_lines(&self) {
        let editor = self.main_split.active_editor.get_untracked();
        let doc = match editor {
            Some(editor) => editor.doc(),
            None => {
                return;
            }
        };

        let buffer = doc.buffer.get_untracked();
        let last_line_number = buffer.last_line() + 1;
        let last_line_number_len = last_line_number.to_string().len();
        let items = buffer
            .text()
            .lines(0..buffer.len())
            .enumerate()
            .map(|(i, l)| {
                let line_number = i + 1;
                let text = format!(
                    "{}{} {}",
                    line_number,
                    vec![" "; last_line_number_len - line_number.to_string().len()]
                        .join(""),
                    l
                );
                PaletteItem {
                    content: PaletteItemContent::Line {
                        line: i,
                        content: text.clone(),
                    },
                    filter_text: text,
                    score: 0,
                    indices: vec![],
                }
            })
            .collect();
        self.items.set(items);
    }

    fn get_commands(&self) {
        const EXCLUDED_ITEMS: &[&str] = &["palette.command"];

        let items = self.keypress.with_untracked(|keypress| {
            // Get all the commands we've executed, and sort them by how recently they were
            // executed. Ignore commands without descriptions.
            let mut items: im::Vector<PaletteItem> = self
                .executed_commands
                .borrow()
                .iter()
                .sorted_by_key(|(_, i)| *i)
                .rev()
                .filter_map(|(key, _)| {
                    keypress.commands.get(key).and_then(|c| {
                        c.kind.desc().as_ref().map(|m| PaletteItem {
                            content: PaletteItemContent::Command { cmd: c.clone() },
                            filter_text: m.to_string(),
                            score: 0,
                            indices: vec![],
                        })
                    })
                })
                .collect();
            // Add all the rest of the commands, ignoring palette commands (because we're in it)
            // and commands that are sorted earlier due to being executed.
            items.extend(keypress.commands.iter().filter_map(|(_, c)| {
                if EXCLUDED_ITEMS.contains(&c.kind.str()) {
                    return None;
                }

                if self.executed_commands.borrow().contains_key(c.kind.str()) {
                    return None;
                }

                c.kind.desc().as_ref().map(|m| PaletteItem {
                    content: PaletteItemContent::Command { cmd: c.clone() },
                    filter_text: m.to_string(),
                    score: 0,
                    indices: vec![],
                })
            }));

            items
        });

        self.items.set(items);
    }

    /// Initialize the palette with all the available workspaces, local and remote.
    fn get_workspaces(&self) {
        let db: Arc<SparrowDb> = use_context().unwrap();
        let workspaces = db.recent_workspaces().unwrap_or_default();

        let items = workspaces
            .into_iter()
            .filter_map(|w| {
                let text = w.path.as_ref()?.to_str()?.to_string();
                let filter_text = match &w.kind {
                    SparrowWorkspaceType::Local => text,
                    SparrowWorkspaceType::RemoteSSH(remote) => {
                        format!("[{remote}] {text}")
                    }
                    #[cfg(windows)]
                    SparrowWorkspaceType::RemoteWSL(remote) => {
                        format!("[{remote}] {text}")
                    }
                };
                Some(PaletteItem {
                    content: PaletteItemContent::Workspace { workspace: w },
                    filter_text,
                    score: 0,
                    indices: vec![],
                })
            })
            .collect();

        self.items.set(items);
    }

    fn get_bookmarks(&self) {
        let root = self.workspace.path.as_deref();
        let mut items: Vec<PaletteItem> =
            self.common.bookmarks.with_untracked(|bookmarks| {
                bookmarks
                    .iter()
                    .flat_map(|(full_path, lines)| {
                        let path = root
                            .and_then(|root| full_path.strip_prefix(root).ok())
                            .unwrap_or(full_path);
                        lines.iter().map(move |&line| {
                            let display_line = line.saturating_add(1);
                            PaletteItem {
                                content: PaletteItemContent::Bookmark {
                                    path: path.to_path_buf(),
                                    line: display_line,
                                    number: None,
                                    location: crate::bookmarks::location(
                                        full_path, line,
                                    ),
                                },
                                filter_text: format!(
                                    "{}:{display_line}",
                                    path.display()
                                ),
                                score: 0,
                                indices: vec![],
                            }
                        })
                    })
                    .collect()
            });
        self.common.numbered_bookmarks.with_untracked(|bookmarks| {
            for (&number, target) in bookmarks {
                let path = root
                    .and_then(|root| target.path.strip_prefix(root).ok())
                    .unwrap_or(&target.path);
                let line = target.line.saturating_add(1);
                items.push(PaletteItem {
                    content: PaletteItemContent::Bookmark {
                        path: path.to_path_buf(),
                        line,
                        number: Some(number),
                        location: crate::bookmarks::location(
                            &target.path,
                            target.line,
                        ),
                    },
                    filter_text: format!("{} [{number}]:{line}", path.display()),
                    score: 0,
                    indices: vec![],
                });
            }
        });
        self.items.set(items.into());
    }

    /// Initialize the list of references in the file, from the current editor location.
    fn get_references(&self) {
        let items = self
            .references
            .get_untracked()
            .into_iter()
            .map(|l| {
                let full_path = l.path.clone();
                let mut path = l.path.clone();
                if let Some(workspace_path) = self.workspace.path.as_ref() {
                    path = path
                        .strip_prefix(workspace_path)
                        .unwrap_or(&full_path)
                        .to_path_buf();
                }
                let filter_text = path.to_str().unwrap_or("").to_string();
                PaletteItem {
                    content: PaletteItemContent::Reference { path, location: l },
                    filter_text,
                    score: 0,
                    indices: vec![],
                }
            })
            .collect();

        self.items.set(items);
    }

    fn get_document_symbols(&self) {
        let editor = self.main_split.active_editor.get_untracked();
        let doc = match editor {
            Some(editor) => editor.doc(),
            None => {
                self.items.update(|items| items.clear());
                return;
            }
        };
        let path = doc
            .content
            .with_untracked(|content| content.path().cloned());
        let path = match path {
            Some(path) => path,
            None => {
                self.items.update(|items| items.clear());
                return;
            }
        };

        let lsp = &self.common.dart_lsp;
        if !crate::dart::is_dart_path(&path) || !lsp.is_available() {
            self.items.update(|items| items.clear());
            return;
        }
        let set_items = self.items.write_only();
        let status = self.status;
        let current_run = self.run_id;
        let requested_run = current_run.get_untracked();
        let send = create_ext_action(self.common.scope, move |symbols| {
            if status.get_untracked() == PaletteStatus::Started
                && current_run.get_untracked() == requested_run
            {
                set_items.set(Self::format_document_symbol_resp(
                    DocumentSymbolResponse::Nested(symbols),
                ));
            }
        });
        lsp.document_symbols(&path, send);
    }

    fn format_document_symbol_resp(
        resp: DocumentSymbolResponse,
    ) -> im::Vector<PaletteItem> {
        match resp {
            DocumentSymbolResponse::Flat(symbols) => symbols
                .iter()
                .map(|s| {
                    let mut filter_text = s.name.clone();
                    if let Some(container_name) = s.container_name.as_ref() {
                        filter_text += container_name;
                    }
                    PaletteItem {
                        content: PaletteItemContent::DocumentSymbol {
                            kind: s.kind,
                            name: s.name.replace('\n', "↵"),
                            range: s.location.range,
                            container_name: s.container_name.clone(),
                        },
                        filter_text,
                        score: 0,
                        indices: Vec::new(),
                    }
                })
                .collect(),
            DocumentSymbolResponse::Nested(symbols) => {
                let mut items = im::Vector::new();
                for s in symbols {
                    Self::format_document_symbol(&mut items, None, s)
                }
                items
            }
        }
    }

    fn format_document_symbol(
        items: &mut im::Vector<PaletteItem>,
        parent: Option<String>,
        s: DocumentSymbol,
    ) {
        items.push_back(PaletteItem {
            content: PaletteItemContent::DocumentSymbol {
                kind: s.kind,
                name: s.name.replace('\n', "↵"),
                range: s.selection_range,
                container_name: parent,
            },
            filter_text: s.name.clone(),
            score: 0,
            indices: Vec::new(),
        });
        if let Some(children) = s.children {
            let parent = Some(s.name.replace('\n', "↵"));
            for child in children {
                Self::format_document_symbol(items, parent.clone(), child);
            }
        }
    }

    fn get_ssh_hosts(&self) {
        let db: Arc<SparrowDb> = use_context().unwrap();
        let workspaces = db.recent_workspaces().unwrap_or_default();
        let mut hosts = HashSet::new();
        for workspace in workspaces.iter() {
            if let SparrowWorkspaceType::RemoteSSH(host) = &workspace.kind {
                hosts.insert(host.clone());
            }
        }

        let items = hosts
            .iter()
            .map(|host| PaletteItem {
                content: PaletteItemContent::SshHost { host: host.clone() },
                filter_text: host.to_string(),
                score: 0,
                indices: vec![],
            })
            .collect();
        self.items.set(items);
    }

    #[cfg(windows)]
    fn get_wsl_hosts(&self) {
        use std::{os::windows::process::CommandExt, process};
        let cmd = process::Command::new("wsl")
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .arg("-l")
            .arg("-v")
            .stdout(process::Stdio::piped())
            .output();

        let distros = if let Ok(proc) = cmd {
            let distros = String::from_utf16(bytemuck::cast_slice(&proc.stdout))
                .unwrap_or_default()
                .lines()
                .skip(1)
                .filter_map(|line| {
                    let line = line.trim_start();
                    // let default = line.starts_with('*');
                    let name = line
                        .trim_start_matches('*')
                        .trim_start()
                        .split(' ')
                        .next()?;
                    Some(name.to_string())
                })
                .collect();

            distros
        } else {
            vec![]
        };

        let db: Arc<SparrowDb> = use_context().unwrap();
        let workspaces = db.recent_workspaces().unwrap_or_default();
        let mut hosts = HashSet::new();
        for distro in distros {
            hosts.insert(distro);
        }

        for workspace in workspaces.iter() {
            if let SparrowWorkspaceType::RemoteWSL(host) = &workspace.kind {
                hosts.insert(host.host.clone());
            }
        }

        let items = hosts
            .iter()
            .map(|host| PaletteItem {
                content: PaletteItemContent::WslHost {
                    host: crate::workspace::WslHost { host: host.clone() },
                },
                filter_text: host.to_string(),
                score: 0,
                indices: vec![],
            })
            .collect();
        self.items.set(items);
    }

    fn set_run_configs(&self, content: String) {
        let configs: Option<RunDebugConfigs> = toml::from_str(&content).ok();
        if configs.is_none()
            && let Some(path) = self.workspace.path.as_ref()
        {
            let path = path.join(".sparrow").join("run.toml");
            self.common
                .internal_command
                .send(InternalCommand::OpenFile { path });
        }

        let executed_run_configs = self.executed_run_configs.borrow();
        let mut items = Vec::new();
        if let Some(configs) = configs.as_ref() {
            for config in &configs.configs {
                items.push((
                    executed_run_configs
                        .get(&(RunDebugMode::Run, config.name.clone())),
                    PaletteItem {
                        content: PaletteItemContent::RunAndDebug {
                            mode: RunDebugMode::Run,
                            config: config.clone(),
                        },
                        filter_text: format!(
                            "Run {} {} {}",
                            config.name,
                            config.program,
                            config.args.clone().unwrap_or_default().join(" ")
                        ),
                        score: 0,
                        indices: vec![],
                    },
                ));
                if config.ty.is_some() {
                    items.push((
                        executed_run_configs
                            .get(&(RunDebugMode::Debug, config.name.clone())),
                        PaletteItem {
                            content: PaletteItemContent::RunAndDebug {
                                mode: RunDebugMode::Debug,
                                config: config.clone(),
                            },
                            filter_text: format!(
                                "Debug {} {} {}",
                                config.name,
                                config.program,
                                config.args.clone().unwrap_or_default().join(" ")
                            ),
                            score: 0,
                            indices: vec![],
                        },
                    ));
                }
            }
        }

        items.sort_by_key(|(executed, _item)| std::cmp::Reverse(executed.copied()));
        self.items
            .set(items.into_iter().map(|(_, item)| item).collect());
    }

    fn get_run_configs(&self) {
        if let Some(workspace) = self.common.workspace.path.as_deref() {
            let run_toml = workspace.join(".sparrow").join("run.toml");
            let (doc, new_doc) = self.main_split.get_doc(run_toml.clone(), None);
            if !new_doc {
                let content = doc.buffer.with_untracked(|b| b.to_string());
                self.set_run_configs(content);
            } else {
                let loaded = doc.loaded;
                let palette = self.clone();
                self.common.scope.create_effect(move |prev_loaded| {
                    if prev_loaded == Some(true) {
                        return true;
                    }

                    let loaded = loaded.get();
                    if loaded {
                        let content = doc.buffer.with_untracked(|b| b.to_string());
                        if content.is_empty() {
                            doc.reload(Rope::from(DEFAULT_RUN_TOML), false);
                        }
                        palette.set_run_configs(content);
                    }
                    loaded
                });
            }
        }
    }

    fn get_color_themes(&self) {
        let config = self.common.config.get_untracked();
        let items = config
            .color_theme_list()
            .iter()
            .map(|name| PaletteItem {
                content: PaletteItemContent::ColorTheme { name: name.clone() },
                filter_text: name.clone(),
                score: 0,
                indices: Vec::new(),
            })
            .collect();
        self.preselect_matching(
            &items,
            &self.common.config.get_untracked().color_theme.name,
        );
        self.items.set(items);
    }

    fn get_icon_themes(&self) {
        let config = self.common.config.get_untracked();
        let items = config
            .icon_theme_list()
            .iter()
            .map(|name| PaletteItem {
                content: PaletteItemContent::IconTheme { name: name.clone() },
                filter_text: name.clone(),
                score: 0,
                indices: Vec::new(),
            })
            .collect();
        self.preselect_matching(
            &items,
            &self.common.config.get_untracked().icon_theme.name,
        );
        self.items.set(items);
    }

    fn get_languages(&self) {
        let langs = SparrowLanguage::languages();
        let items = langs
            .iter()
            .map(|lang| PaletteItem {
                content: PaletteItemContent::Language {
                    name: lang.to_string(),
                },
                filter_text: lang.to_string(),
                score: 0,
                indices: Vec::new(),
            })
            .collect();
        if let Some(editor) = self.main_split.active_editor.get_untracked() {
            let doc = editor.doc();
            let language =
                doc.syntax().with_untracked(|syntax| syntax.language.name());
            self.preselect_matching(&items, language);
        }
        self.items.set(items);
    }

    fn get_line_endings(&self) {
        let items = [LineEnding::Lf, LineEnding::CrLf]
            .iter()
            .map(|l| PaletteItem {
                content: PaletteItemContent::LineEnding { kind: *l },
                filter_text: l.as_str().to_string(),
                score: 0,
                indices: Vec::new(),
            })
            .collect();
        if let Some(editor) = self.main_split.active_editor.get_untracked() {
            let doc = editor.doc();
            let line_ending = doc.line_ending();
            self.preselect_matching(&items, line_ending.as_str());
        }
        self.items.set(items);
    }

    fn get_scm_references(&self) {
        let branches = self.source_control.branches.get_untracked();
        let tags = self.source_control.tags.get_untracked();
        let mut items: im::Vector<PaletteItem> = im::Vector::new();
        for refs in branches.into_iter() {
            items.push_back(PaletteItem {
                content: PaletteItemContent::SCMReference {
                    name: refs.to_owned(),
                },
                filter_text: refs.to_owned(),
                score: 0,
                indices: Vec::new(),
            });
        }
        for refs in tags.into_iter() {
            items.push_back(PaletteItem {
                content: PaletteItemContent::SCMReference {
                    name: refs.to_owned(),
                },
                filter_text: refs.to_owned(),
                score: 0,
                indices: Vec::new(),
            });
        }
        self.items.set(items);
    }

    fn get_terminal_profiles(&self) {
        let profiles = self.common.config.get().terminal.profiles.clone();
        let mut items: im::Vector<PaletteItem> = im::Vector::new();

        for (name, profile) in profiles.into_iter() {
            let uri = match lsp_types::Url::parse(&format!(
                "file://{}",
                profile.workdir.unwrap_or_default().display()
            )) {
                Ok(v) => Some(v),
                Err(e) => {
                    error!("Failed to parse uri: {e}");
                    None
                }
            };

            items.push_back(PaletteItem {
                content: PaletteItemContent::TerminalProfile {
                    name: name.to_owned(),
                    profile: sparrow_rpc::terminal::TerminalProfile {
                        name: name.to_owned(),
                        command: profile.command,
                        arguments: profile.arguments,
                        workdir: uri,
                        environment: profile.environment,
                    },
                },
                filter_text: name.to_owned(),
                score: 0,
                indices: Vec::new(),
            });
        }

        self.items.set(items);
    }

    fn query_active(&self, run: u64) -> bool {
        self.status.try_get_untracked() == Some(PaletteStatus::Started)
            && self.run_id.try_get_untracked() == Some(run)
    }

    fn get_pub_packages(&self) {
        let run = self.run_id.get_untracked();
        let palette = self.clone();
        let query = self.input.get_untracked().input;
        let set_items = self.items.write_only();
        let scope = self.common.scope;

        let send = floem::ext_event::create_ext_action(
            scope,
            move |packages: Vec<PubPackageInfo>| {
                if !palette.query_active(run) {
                    return;
                }
                let items: im::Vector<PaletteItem> = packages
                    .into_iter()
                    .map(|p| PaletteItem {
                        content: PaletteItemContent::PubPackage {
                            name: p.name.clone(),
                            description: p.description,
                            version: p.version,
                        },
                        filter_text: p.name,
                        score: 0,
                        indices: Vec::new(),
                    })
                    .collect();
                set_items.set(items);
            },
        );

        std::thread::spawn(move || {
            let packages = fetch_pub_packages(&query).unwrap_or_default();
            send(packages);
        });
    }

    fn preselect_matching(&self, items: &im::Vector<PaletteItem>, matching: &str) {
        let Some((idx, _)) = items
            .iter()
            .find_position(|item| item.filter_text == matching)
        else {
            return;
        };

        self.preselect_index.set(Some(idx));
    }

    fn select(&self) {
        let index = self.index.get_untracked();
        let items = self.filtered_items.get_untracked();
        self.close();
        if let Some(item) = items.get(index) {
            match &item.content {
                PaletteItemContent::Clipboard { text } => {
                    if self.kind.get_untracked() == PaletteKind::ClipboardHistory
                        && let Some(editor) =
                            self.main_split.active_editor.get_untracked()
                        && self.paste_target.get_untracked()
                            == Some((editor.id(), editor.doc().buffer_id))
                    {
                        editor.paste_from_history(text);
                    }
                }
                PaletteItemContent::PubPackage { name, .. } => {
                    self.common.internal_command.send(
                        InternalCommand::RunProjectTask {
                            program: "flutter".to_string(),
                            args: vec![
                                "pub".to_string(),
                                "add".to_string(),
                                name.clone(),
                            ],
                            name: format!("pub add {name}"),
                            cwd: None,
                        },
                    );
                }
                PaletteItemContent::PaletteHelp { cmd } => {
                    let cmd = SparrowCommand {
                        kind: CommandKind::Workbench(cmd.clone()),
                        data: None,
                    };

                    self.common.sparrow_command.send(cmd);
                }
                PaletteItemContent::File { full_path, .. } => {
                    if self.kind.get_untracked() == PaletteKind::DiffFiles {
                        if let Some(left_path) =
                            self.left_diff_path.try_update(Option::take).flatten()
                        {
                            self.common.internal_command.send(
                                InternalCommand::OpenDiffFiles {
                                    left_path,
                                    right_path: full_path.clone(),
                                },
                            );
                        } else {
                            self.left_diff_path.set(Some(full_path.clone()));
                            self.run(PaletteKind::DiffFiles);
                        }
                    } else {
                        self.common.internal_command.send(
                            InternalCommand::OpenFile {
                                path: full_path.clone(),
                            },
                        );
                    }
                }
                PaletteItemContent::FileChooserEntry {
                    full_path, is_dir, ..
                } => {
                    if *is_dir {
                        self.file_chooser_directory.set(Some(full_path.clone()));
                        self.run(PaletteKind::FileChooser);
                    } else {
                        self.common.internal_command.send(
                            InternalCommand::OpenFile {
                                path: full_path.clone(),
                            },
                        );
                    }
                }
                PaletteItemContent::ConfirmFileChooserEntry {
                    full_path, ..
                } => {
                    let kind = self.workspace.kind.clone();
                    let workspace = SparrowWorkspace {
                        kind,
                        path: Some(full_path.clone()),
                        last_open: std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap()
                            .as_secs(),
                    };
                    self.common
                        .window_common
                        .window_command
                        .send(WindowCommand::SetWorkspace { workspace });
                }
                PaletteItemContent::Line { line, .. } => {
                    let editor = self.main_split.active_editor.get_untracked();
                    let doc = match editor {
                        Some(editor) => editor.doc(),
                        None => {
                            return;
                        }
                    };
                    let path = doc
                        .content
                        .with_untracked(|content| content.path().cloned());
                    let path = match path {
                        Some(path) => path,
                        None => return,
                    };
                    self.common.internal_command.send(
                        InternalCommand::JumpToLocation {
                            location: EditorLocation {
                                path,
                                position: Some(EditorPosition::Line(*line)),
                                scroll_offset: None,
                                ignore_unconfirmed: false,
                                same_editor_tab: false,
                            },
                        },
                    );
                }
                PaletteItemContent::Command { cmd } => {
                    self.common.sparrow_command.send(cmd.clone());
                }
                PaletteItemContent::Workspace { workspace } => {
                    self.common.window_common.window_command.send(
                        WindowCommand::SetWorkspace {
                            workspace: workspace.clone(),
                        },
                    );
                }
                PaletteItemContent::Bookmark { location, .. }
                | PaletteItemContent::Reference { location, .. }
                | PaletteItemContent::SourceLocation { location } => {
                    self.common.internal_command.send(
                        InternalCommand::JumpToLocation {
                            location: location.clone(),
                        },
                    );
                }
                PaletteItemContent::SshHost { host } => {
                    self.common.window_common.window_command.send(
                        WindowCommand::SetWorkspace {
                            workspace: SparrowWorkspace {
                                kind: SparrowWorkspaceType::RemoteSSH(host.clone()),
                                path: None,
                                last_open: 0,
                            },
                        },
                    );
                }
                #[cfg(windows)]
                PaletteItemContent::WslHost { host } => {
                    self.common.window_common.window_command.send(
                        WindowCommand::SetWorkspace {
                            workspace: SparrowWorkspace {
                                kind: SparrowWorkspaceType::RemoteWSL(host.clone()),
                                path: None,
                                last_open: 0,
                            },
                        },
                    );
                }
                PaletteItemContent::DocumentSymbol { range, .. } => {
                    let editor = self.main_split.active_editor.get_untracked();
                    let doc = match editor {
                        Some(editor) => editor.doc(),
                        None => {
                            return;
                        }
                    };
                    let path = doc
                        .content
                        .with_untracked(|content| content.path().cloned());
                    let path = match path {
                        Some(path) => path,
                        None => return,
                    };
                    self.common.internal_command.send(
                        InternalCommand::JumpToLocation {
                            location: EditorLocation {
                                path,
                                position: Some(EditorPosition::Position(
                                    range.start,
                                )),
                                scroll_offset: None,
                                ignore_unconfirmed: false,
                                same_editor_tab: false,
                            },
                        },
                    );
                }
                PaletteItemContent::WorkspaceSymbol { location, .. } => {
                    self.common.internal_command.send(
                        InternalCommand::JumpToLocation {
                            location: location.clone(),
                        },
                    );
                }
                PaletteItemContent::RunAndDebug { mode, config } => {
                    self.common.internal_command.send(
                        InternalCommand::RunAndDebug {
                            mode: *mode,
                            config: config.clone(),
                        },
                    );
                }
                PaletteItemContent::ColorTheme { name } => self
                    .common
                    .internal_command
                    .send(InternalCommand::SetColorTheme {
                        name: name.clone(),
                        save: true,
                    }),
                PaletteItemContent::IconTheme { name } => self
                    .common
                    .internal_command
                    .send(InternalCommand::SetIconTheme {
                        name: name.clone(),
                        save: true,
                    }),
                PaletteItemContent::Language { name } => {
                    let editor = self.main_split.active_editor.get_untracked();
                    let doc = match editor {
                        Some(editor) => editor.doc(),
                        None => {
                            return;
                        }
                    };
                    if name.is_empty() || name.to_lowercase().eq("plain text") {
                        doc.set_syntax(Syntax::plaintext())
                    } else {
                        let lang = match SparrowLanguage::from_name(name) {
                            Some(v) => v,
                            None => return,
                        };
                        doc.set_language(lang);
                    }
                    doc.trigger_syntax_change(None);
                }
                PaletteItemContent::LineEnding { kind } => {
                    let Some(editor) = self.main_split.active_editor.get_untracked()
                    else {
                        return;
                    };
                    let doc = editor.doc();

                    doc.buffer.update(|buffer| {
                        buffer.set_line_ending(*kind);
                    });
                }
                PaletteItemContent::SCMReference { name } => {
                    self.common
                        .sparrow_command
                        .send(crate::command::SparrowCommand {
                        kind: CommandKind::Workbench(
                            crate::command::SparrowWorkbenchCommand::CheckoutReference,
                        ),
                        data: Some(serde_json::json!(name.to_owned())),
                    });
                }
                PaletteItemContent::TerminalProfile { name: _, profile } => self
                    .common
                    .internal_command
                    .send(InternalCommand::NewTerminal {
                        profile: Some(profile.to_owned()),
                    }),
            }
        } else if self.kind.get_untracked() == PaletteKind::SshHost {
            let input = self.input.with_untracked(|input| input.input.clone());
            let ssh = SshHost::from_string(&input);
            self.common.window_common.window_command.send(
                WindowCommand::SetWorkspace {
                    workspace: SparrowWorkspace {
                        kind: SparrowWorkspaceType::RemoteSSH(ssh),
                        path: None,
                        last_open: 0,
                    },
                },
            );
        }
    }

    /// Update the preview for the currently active palette item, if it has one.
    fn preview(&self) {
        if self.status.get_untracked() == PaletteStatus::Inactive {
            return;
        }

        let index = self.index.get_untracked();
        let items = self.filtered_items.get_untracked();
        if self.kind.get_untracked().uses_read_only_preview() && items.is_empty() {
            self.has_preview.set(false);
        }
        if let Some(item) = items.get(index) {
            match &item.content {
                PaletteItemContent::Clipboard { .. } => {}
                PaletteItemContent::PaletteHelp { .. } => {}
                PaletteItemContent::File { .. } => {}
                PaletteItemContent::FileChooserEntry { .. } => {}
                PaletteItemContent::ConfirmFileChooserEntry { .. } => {}
                PaletteItemContent::Line { line, .. } => {
                    self.has_preview.set(true);
                    let editor = self.main_split.active_editor.get_untracked();
                    let doc = match editor {
                        Some(editor) => editor.doc(),
                        None => {
                            return;
                        }
                    };
                    let path = doc
                        .content
                        .with_untracked(|content| content.path().cloned());
                    let path = match path {
                        Some(path) => path,
                        None => return,
                    };
                    self.preview_editor.update_doc(doc);
                    self.preview_editor.go_to_location(
                        EditorLocation {
                            path,
                            position: Some(EditorPosition::Line(*line)),
                            scroll_offset: None,
                            ignore_unconfirmed: false,
                            same_editor_tab: false,
                        },
                        false,
                        None,
                    );
                }
                PaletteItemContent::Command { .. } => {}
                PaletteItemContent::Workspace { .. } => {}
                PaletteItemContent::RunAndDebug { .. } => {}
                PaletteItemContent::SshHost { .. } => {}
                #[cfg(windows)]
                PaletteItemContent::WslHost { .. } => {}
                PaletteItemContent::Language { .. } => {}
                PaletteItemContent::LineEnding { .. } => {}
                PaletteItemContent::Bookmark { location, .. }
                | PaletteItemContent::Reference { location, .. }
                | PaletteItemContent::WorkspaceSymbol { location, .. }
                | PaletteItemContent::SourceLocation { location } => {
                    self.preview_file_location(location);
                }
                PaletteItemContent::DocumentSymbol { range, .. } => {
                    self.has_preview.set(true);
                    let editor = self.main_split.active_editor.get_untracked();
                    let doc = match editor {
                        Some(editor) => editor.doc(),
                        None => {
                            return;
                        }
                    };
                    let path = doc
                        .content
                        .with_untracked(|content| content.path().cloned());
                    let path = match path {
                        Some(path) => path,
                        None => return,
                    };
                    self.preview_editor.update_doc(doc);
                    self.preview_editor.go_to_location(
                        EditorLocation {
                            path,
                            position: Some(EditorPosition::Position(range.start)),
                            scroll_offset: None,
                            ignore_unconfirmed: false,
                            same_editor_tab: false,
                        },
                        false,
                        None,
                    );
                }
                PaletteItemContent::ColorTheme { name } => self
                    .common
                    .internal_command
                    .send(InternalCommand::SetColorTheme {
                        name: name.clone(),
                        save: false,
                    }),
                PaletteItemContent::IconTheme { name } => self
                    .common
                    .internal_command
                    .send(InternalCommand::SetIconTheme {
                        name: name.clone(),
                        save: false,
                    }),
                PaletteItemContent::SCMReference { .. } => {}
                PaletteItemContent::TerminalProfile { .. } => {}
                PaletteItemContent::PubPackage { name, .. } => {
                    self.common.internal_command.send(
                        InternalCommand::RunProjectTask {
                            program: "flutter".to_string(),
                            args: vec![
                                "pub".to_string(),
                                "add".to_string(),
                                name.clone(),
                            ],
                            name: format!("pub add {name}"),
                            cwd: None,
                        },
                    );
                }
            }
        }
    }

    /// Cancel the palette, doing cleanup specific to the palette kind.
    fn cancel(&self) {
        if let PaletteKind::ColorTheme | PaletteKind::IconTheme =
            self.kind.get_untracked()
        {
            // TODO(minor): We don't really need to reload the *entire config* here!
            self.common
                .internal_command
                .send(InternalCommand::ReloadConfig);
        }

        self.left_diff_path.set(None);
        self.close();
    }

    fn preview_file_location(&self, location: &EditorLocation) {
        let (doc, _) = self.main_split.get_doc(location.path.clone(), None);
        let loaded = doc.loaded();
        self.preview_editor.update_doc(doc.clone());
        self.has_preview.set(true);
        if loaded {
            self.preview_editor
                .go_to_location(location.clone(), false, None);
            return;
        }

        let location = location.clone();
        let palette = self.clone();
        let run = self.run_id.get_untracked();
        let scope = self.preview_editor.scope.create_child();
        scope.create_effect(move |_| {
            if palette.status.get() == PaletteStatus::Inactive
                || palette.run_id.get() != run
            {
                scope.dispose();
                return;
            }
            let index = palette.index.get();
            let matches_selection =
                palette.filtered_items.with(|items| {
                    items.get(index).is_some_and(|item| match &item.content {
                    PaletteItemContent::Bookmark {
                        location: target, ..
                    }
                    | PaletteItemContent::Reference {
                        location: target, ..
                    }
                    | PaletteItemContent::WorkspaceSymbol { location: target, .. }
                    | PaletteItemContent::SourceLocation {
                        location: target,
                    } => target == &location,
                    _ => false,
                })
                });
            if !matches_selection {
                scope.dispose();
            } else if doc.loaded.get() {
                palette
                    .preview_editor
                    .go_to_location(location.clone(), false, None);
                scope.dispose();
            }
        });
    }

    /// Close the palette, reverting focus back to the workbench.
    fn close(&self) {
        self.status.set(PaletteStatus::Inactive);
        if self.common.focus.get_untracked() == Focus::Palette {
            self.common.focus.set(Focus::Workbench);
            self.common
                .window_common
                .app_view_id
                .get_untracked()
                .request_focus();
        }
        self.has_preview.set(false);
        self.items.update(|items| items.clear());
        self.input_editor.doc().reload(Rope::from(""), true);
        self.input_editor
            .cursor()
            .update(|cursor| cursor.set_insert(Selection::caret(0)));
    }

    /// Move to the next entry in the palette list, wrapping around if needed.
    fn next(&self) {
        let index = self.index.get_untracked();
        let len = self.filtered_items.with_untracked(|i| i.len());
        let new_index = Movement::Down.update_index(index, len, 1, true);
        self.index.set(new_index);
    }

    /// Move to the previous entry in the palette list, wrapping around if needed.
    fn previous(&self) {
        let index = self.index.get_untracked();
        let len = self.filtered_items.with_untracked(|i| i.len());
        let new_index = Movement::Up.update_index(index, len, 1, true);
        self.index.set(new_index);
    }

    fn next_page(&self) {
        const PAGE_SIZE: usize = 10;
        let index = self.index.get_untracked();
        let len = self.filtered_items.with_untracked(|items| items.len());
        let new_index = Movement::Down.update_index(index, len, PAGE_SIZE, false);
        self.index.set(new_index);
    }

    fn previous_page(&self) {
        const PAGE_SIZE: usize = 10;
        let index = self.index.get_untracked();
        let len = self.filtered_items.with_untracked(|items| items.len());
        let new_index = Movement::Up.update_index(index, len, PAGE_SIZE, false);
        self.index.set(new_index);
    }

    fn run_focus_command(&self, cmd: &FocusCommand) -> CommandExecuted {
        match cmd {
            FocusCommand::ModalClose => {
                self.cancel();
            }
            FocusCommand::ListNext => {
                self.next();
            }
            FocusCommand::ListNextPage => {
                self.next_page();
            }
            FocusCommand::ListPrevious => {
                self.previous();
            }
            FocusCommand::ListPreviousPage => {
                self.previous_page();
            }
            FocusCommand::ListSelect => {
                self.select();
            }
            _ => return CommandExecuted::No,
        }
        CommandExecuted::Yes
    }

    fn filter_items(
        run_id: Arc<AtomicU64>,
        current_run_id: u64,
        input: &str,
        items: im::Vector<PaletteItem>,
        matcher: &mut nucleo::Matcher,
    ) -> Option<im::Vector<PaletteItem>> {
        // The analyzer already matched and ranked workspace symbols.
        if input.is_empty()
            || matches!(
                items.front().map(|item| &item.content),
                Some(PaletteItemContent::WorkspaceSymbol { .. })
            )
        {
            return Some(items);
        }

        let pattern = nucleo::pattern::Pattern::parse(
            input,
            nucleo::pattern::CaseMatching::Ignore,
            nucleo::pattern::Normalization::Smart,
        );

        // NOTE: We collect into a Vec to sort as we are hitting a worst-case behavior in
        // `im::Vector` that can lead to a stack overflow!
        let mut filtered_items = Vec::new();
        let mut indices = Vec::new();
        let mut filter_text_buf = Vec::new();
        for i in &items {
            // If the run id has ever changed, then we'll just bail out of this filtering to avoid
            // wasting effort. This would happen, for example, on the user continuing to type.
            if run_id.load(std::sync::atomic::Ordering::Acquire) != current_run_id {
                return None;
            }

            indices.clear();
            filter_text_buf.clear();
            let searchable = match &i.content {
                PaletteItemContent::Clipboard { text } => text.as_ref(),
                _ => i.filter_text.as_str(),
            };
            let filter_text = Utf32Str::new(searchable, &mut filter_text_buf);
            if let Some(score) = pattern.indices(filter_text, matcher, &mut indices)
            {
                let mut item = i.clone();
                item.score = score;
                item.indices = indices.iter().map(|i| *i as usize).collect();
                filtered_items.push(item);
            }
        }

        filtered_items.sort_by(|a, b| {
            let order = b.score.cmp(&a.score);
            match order {
                std::cmp::Ordering::Equal => a.filter_text.cmp(&b.filter_text),
                _ => order,
            }
        });

        if run_id.load(std::sync::atomic::Ordering::Acquire) != current_run_id {
            return None;
        }
        Some(filtered_items.into())
    }

    fn update_process(
        run_id: Arc<AtomicU64>,
        receiver: Receiver<(u64, String, im::Vector<PaletteItem>, Option<usize>)>,
        resp_tx: Sender<(u64, String, im::Vector<PaletteItem>, Option<usize>)>,
    ) {
        fn receive_batch(
            receiver: &Receiver<(
                u64,
                String,
                im::Vector<PaletteItem>,
                Option<usize>,
            )>,
        ) -> Result<(u64, String, im::Vector<PaletteItem>, Option<usize>)> {
            let (mut run_id, mut input, mut items, mut preselect_index) =
                receiver.recv()?;
            loop {
                match receiver.try_recv() {
                    Ok(update) => {
                        run_id = update.0;
                        input = update.1;
                        items = update.2;
                        preselect_index = update.3;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            Ok((run_id, input, items, preselect_index))
        }

        let mut matcher =
            nucleo::Matcher::new(nucleo::Config::DEFAULT.match_paths());
        loop {
            if let Ok((current_run_id, input, items, preselect_index)) =
                receive_batch(&receiver)
            {
                if let Some(filtered_items) = Self::filter_items(
                    run_id.clone(),
                    current_run_id,
                    &input,
                    items,
                    &mut matcher,
                ) && let Err(err) = resp_tx.send((
                    current_run_id,
                    input,
                    filtered_items,
                    preselect_index,
                )) {
                    tracing::error!("{:?}", err);
                }
            } else {
                return;
            }
        }
    }
}

impl KeyPressFocus for PaletteData {
    fn get_mode(&self) -> sparrow_core::mode::Mode {
        Mode::Insert
    }

    fn check_condition(
        &self,
        condition: crate::keypress::condition::Condition,
    ) -> bool {
        matches!(
            condition,
            Condition::ListFocus | Condition::PaletteFocus | Condition::ModalFocus
        )
    }

    fn run_command(
        &self,
        command: &crate::command::SparrowCommand,
        count: Option<usize>,
        mods: Modifiers,
    ) -> CommandExecuted {
        match &command.kind {
            CommandKind::Workbench(_) => {}
            CommandKind::Scroll(_) => {}
            CommandKind::Focus(cmd) => {
                self.run_focus_command(cmd);
            }
            CommandKind::Edit(_)
            | CommandKind::Move(_)
            | CommandKind::MultiSelection(_) => {
                self.input_editor.run_command(command, count, mods);
            }
            CommandKind::MotionMode(_) => {}
        }
        CommandExecuted::Yes
    }

    fn receive_char(&self, c: &str) {
        self.input_editor.receive_char(c);
    }
}

fn recent_location_excerpt(text: &Rope, line: usize) -> String {
    let start = RopeText::offset_of_line(text, line);
    let end = RopeText::offset_of_line(text, line.saturating_add(1));
    let bounded_end = text
        .at_or_prev_codepoint_boundary(end.min(start + 256))
        .unwrap_or(start);
    text.slice_to_cow(start..bounded_end).trim().to_owned()
}

fn file_item(root: Option<&Path>, full_path: PathBuf) -> PaletteItem {
    let path = root
        .and_then(|root| full_path.strip_prefix(root).ok())
        .unwrap_or(&full_path)
        .to_path_buf();
    PaletteItem {
        filter_text: path.to_string_lossy().into_owned(),
        content: PaletteItemContent::File { path, full_path },
        score: 0,
        indices: Vec::new(),
    }
}

#[derive(Debug, Clone)]
struct PubPackageInfo {
    name: String,
    description: String,
    version: String,
}

fn fetch_pub_packages(query: &str) -> anyhow::Result<Vec<PubPackageInfo>> {
    // Empty query → top packages. Substring → matching packages.
    let search_url = if query.is_empty() {
        "https://pub.dev/api/search?q=".to_string()
    } else {
        format!(
            "https://pub.dev/api/search?q={}",
            url::form_urlencoded::byte_serialize(query.as_bytes())
                .collect::<String>()
        )
    };
    let resp = sparrow_proxy::get_url(&search_url, None)?;
    if !resp.status().is_success() {
        return Err(anyhow::anyhow!("pub.dev search failed: {}", resp.status()));
    }
    let data: serde_json::Value = resp.json()?;
    let names: Vec<String> = data
        .get("packages")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.get("package").and_then(|v| v.as_str()))
                .map(|s| s.to_string())
                .take(20)
                .collect()
        })
        .unwrap_or_default();

    // Fetch descriptions in parallel-ish (sequential is fine for ≤20).
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let url = format!("https://pub.dev/api/packages/{name}");
        let Ok(resp) = sparrow_proxy::get_url(&url, None) else {
            continue;
        };
        let Ok(info) = resp.json::<serde_json::Value>() else {
            continue;
        };
        let description = info
            .get("latest")
            .and_then(|v| v.get("pubspec"))
            .and_then(|v| v.get("description"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let version = info
            .get("latest")
            .and_then(|v| v.get("version"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        out.push(PubPackageInfo {
            name,
            description,
            version,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod recent_location_tests {
    use super::*;

    #[test]
    fn excerpts_use_current_line_text_and_bound_unicode_safely() {
        let source =
            Rope::from(format!("  Widget build() {{\n{}é end\n", "x".repeat(255)));
        assert_eq!(recent_location_excerpt(&source, 0), "Widget build() {");
        assert_eq!(recent_location_excerpt(&source, 1), "x".repeat(255));
        assert!(recent_location_excerpt(&source, 30).is_empty());
    }
}

#[cfg(test)]
mod recent_file_tests {
    use super::*;

    #[test]
    fn recent_files_preserve_recency_and_filter_by_relative_path() {
        let root = Path::new("/project");
        let paths = [
            "test/counter_test.dart",
            "lib/counter.dart",
            "lib/widgets/button.dart",
        ];
        let items = paths
            .into_iter()
            .map(|path| file_item(Some(root), root.join(path)))
            .collect();
        let run_id = Arc::new(AtomicU64::new(1));
        let mut matcher = nucleo::Matcher::new(nucleo::Config::DEFAULT);
        let unfiltered =
            PaletteData::filter_items(run_id.clone(), 1, "", items, &mut matcher)
                .unwrap();
        assert_eq!(
            unfiltered
                .iter()
                .map(|item| item.filter_text.as_str())
                .collect::<Vec<_>>(),
            paths,
        );
        let filtered = PaletteData::filter_items(
            run_id,
            1,
            "widgets/button",
            unfiltered,
            &mut matcher,
        )
        .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].filter_text, "lib/widgets/button.dart");
    }
}

#[cfg(test)]
mod dart_symbol_tests {
    use super::*;
    #[test]
    fn nested_dart_symbols_keep_parent_and_jump_to_identifier() {
        let symbol: DocumentSymbol = serde_json::from_value(serde_json::json!({
            "name": "Counter", "kind": 5,
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 8, "character": 1}},
            "selectionRange": {"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 13}},
            "children": [{"name": "increment", "kind": 6,
                "range": {"start": {"line": 2, "character": 2}, "end": {"line": 4, "character": 3}},
                "selectionRange": {"start": {"line": 2, "character": 7}, "end": {"line": 2, "character": 16}}}]
        })).unwrap();
        let items = PaletteData::format_document_symbol_resp(
            DocumentSymbolResponse::Nested(vec![symbol]),
        );
        assert_eq!(items.len(), 2);
        match &items[1].content {
            PaletteItemContent::DocumentSymbol {
                name,
                range,
                container_name,
                ..
            } => {
                assert_eq!(name, "increment");
                assert_eq!(container_name.as_deref(), Some("Counter"));
                assert_eq!(range.start, lsp_types::Position::new(2, 7));
            }
            _ => panic!("expected Dart symbol"),
        }
    }
}
