use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use floem::{
    peniko::{
        Color,
        kurbo::{Point, Rect},
    },
    reactive::{
        Memo, ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith,
        create_memo, create_rw_signal,
    },
    views::editor::id::EditorId,
};
use serde::{Deserialize, Serialize};
use sparrow_rpc::plugin::VoltID;

use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    doc::{Doc, DocContent},
    editor::{
        EditorData, EditorInfo,
        diff::{DiffEditorData, DiffEditorInfo},
        location::EditorLocation,
    },
    id::{
        DiffEditorId, EditorTabId, KeymapId, SettingsId, SplitId,
        ThemeColorSettingsId, VoltViewId,
    },
    main_split::{Editors, MainSplitData},
    plugin::PluginData,
    window_tab::WindowTabData,
};

#[derive(Clone, Serialize, Deserialize)]
pub enum EditorTabChildInfo {
    Editor(EditorInfo),
    DiffEditor(DiffEditorInfo),
    Settings,
    ThemeColorSettings,
    Keymap,
    Volt(VoltID),
}

impl EditorTabChildInfo {
    pub fn to_data(
        &self,
        data: MainSplitData,
        editor_tab_id: EditorTabId,
    ) -> EditorTabChild {
        match &self {
            EditorTabChildInfo::Editor(editor_info) => {
                let editor_id = editor_info.to_data(data, editor_tab_id);
                EditorTabChild::Editor(editor_id)
            }
            EditorTabChildInfo::DiffEditor(diff_editor_info) => {
                let diff_editor_data = diff_editor_info.to_data(data, editor_tab_id);
                EditorTabChild::DiffEditor(diff_editor_data.id)
            }
            EditorTabChildInfo::Settings => {
                EditorTabChild::Settings(SettingsId::next())
            }
            EditorTabChildInfo::ThemeColorSettings => {
                EditorTabChild::ThemeColorSettings(ThemeColorSettingsId::next())
            }
            EditorTabChildInfo::Keymap => EditorTabChild::Keymap(KeymapId::next()),
            EditorTabChildInfo::Volt(id) => {
                EditorTabChild::Volt(VoltViewId::next(), id.to_owned())
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct EditorTabInfo {
    pub active: usize,
    pub is_focus: bool,
    pub children: Vec<EditorTabChildInfo>,
}

impl EditorTabInfo {
    // Clipboard comparisons are in-memory snapshots. Restoring them as ordinary
    // history documents would show the Git HEAD revision instead.
    fn for_session(
        active: usize,
        is_focus: bool,
        children: impl Iterator<Item = Option<EditorTabChildInfo>>,
    ) -> Option<Self> {
        let mut saved = Vec::new();
        let mut saved_active = 0;
        for (index, child) in children.enumerate() {
            let child = child?;
            if let EditorTabChildInfo::DiffEditor(diff) = &child
                && [&diff.left_content, &diff.right_content]
                    .into_iter()
                    .any(|side| side.clipboard_label().is_some())
            {
                continue;
            }
            if index <= active {
                saved_active = saved.len();
            }
            saved.push(child);
        }
        Some(Self {
            active: saved_active,
            is_focus,
            children: saved,
        })
    }

    pub fn to_data(
        &self,
        data: MainSplitData,
        split: SplitId,
    ) -> RwSignal<EditorTabData> {
        let editor_tab_id = EditorTabId::next();
        let editor_tab_data = {
            let cx = data.scope.create_child();
            let editor_tab_data = EditorTabData {
                scope: cx,
                editor_tab_id,
                split,
                active: self.active,
                children: self
                    .children
                    .iter()
                    .map(|child| {
                        (
                            cx.create_rw_signal(0),
                            cx.create_rw_signal(Rect::ZERO),
                            child.to_data(data.clone(), editor_tab_id),
                        )
                    })
                    .collect(),
                layout_rect: Rect::ZERO,
                window_origin: Point::ZERO,
                locations: cx.create_rw_signal(im::Vector::new()),
                current_location: cx.create_rw_signal(0),
            };
            cx.create_rw_signal(editor_tab_data)
        };
        if self.is_focus {
            data.active_editor_tab.set(Some(editor_tab_id));
        }
        data.editor_tabs.update(|editor_tabs| {
            editor_tabs.insert(editor_tab_id, editor_tab_data);
        });
        editor_tab_data
    }
}

pub enum EditorTabChildSource {
    Editor { path: PathBuf, doc: Rc<Doc> },
    DiffEditor { left: Rc<Doc>, right: Rc<Doc> },
    NewFileEditor,
    Settings,
    ThemeColorSettings,
    Keymap,
    Volt(VoltID),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorTabChild {
    Editor(EditorId),
    DiffEditor(DiffEditorId),
    Settings(SettingsId),
    ThemeColorSettings(ThemeColorSettingsId),
    Keymap(KeymapId),
    Volt(VoltViewId, VoltID),
}

#[derive(PartialEq)]
pub struct EditorTabChildViewInfo {
    pub icon: String,
    pub color: Option<Color>,
    pub name: String,
    pub path: Option<PathBuf>,
    pub confirmed: Option<RwSignal<bool>>,
}

impl EditorTabChild {
    pub fn id(&self) -> u64 {
        match self {
            EditorTabChild::Editor(id) => id.to_raw(),
            EditorTabChild::DiffEditor(id) => id.to_raw(),
            EditorTabChild::Settings(id) => id.to_raw(),
            EditorTabChild::ThemeColorSettings(id) => id.to_raw(),
            EditorTabChild::Keymap(id) => id.to_raw(),
            EditorTabChild::Volt(id, _) => id.to_raw(),
        }
    }

    pub fn is_settings(&self) -> bool {
        matches!(self, EditorTabChild::Settings(_))
    }

    pub fn child_info(
        &self,
        editors: &Editors,
        diffs: &im::HashMap<DiffEditorId, DiffEditorData>,
    ) -> Option<EditorTabChildInfo> {
        Some(match &self {
            EditorTabChild::Editor(editor_id) => {
                let editor_data = editors.editor_untracked(*editor_id)?;
                EditorTabChildInfo::Editor(editor_data.editor_info())
            }
            EditorTabChild::DiffEditor(diff_editor_id) => {
                let diff_editor_data = diffs.get(diff_editor_id).cloned()?;
                EditorTabChildInfo::DiffEditor(diff_editor_data.diff_editor_info())
            }
            EditorTabChild::Settings(_) => EditorTabChildInfo::Settings,
            EditorTabChild::ThemeColorSettings(_) => {
                EditorTabChildInfo::ThemeColorSettings
            }
            EditorTabChild::Keymap(_) => EditorTabChildInfo::Keymap,
            EditorTabChild::Volt(_, id) => EditorTabChildInfo::Volt(id.to_owned()),
        })
    }

    pub fn view_info(
        &self,
        editors: Editors,
        diff_editors: RwSignal<im::HashMap<DiffEditorId, DiffEditorData>>,
        plugin: PluginData,
        config: ReadSignal<Arc<SparrowConfig>>,
    ) -> Memo<EditorTabChildViewInfo> {
        match self.clone() {
            EditorTabChild::Editor(editor_id) => create_memo(move |_| {
                let config = config.get();
                let editor_data = editors.editor(editor_id);
                let path = if let Some(editor_data) = editor_data {
                    let doc = editor_data.doc_signal().get();
                    let (content, confirmed) =
                        (doc.content.get(), editor_data.confirmed);
                    match content {
                        DocContent::File { path, .. } => Some((path, confirmed)),
                        DocContent::Local => None,
                        DocContent::History(_) => None,
                        DocContent::Scratch { name, .. } => {
                            Some((PathBuf::from(name), confirmed))
                        }
                    }
                } else {
                    None
                };
                let (icon, color, name, confirmed) = match path {
                    Some((ref path, confirmed)) => {
                        let (svg, color) = config.file_svg(path);
                        (
                            svg,
                            color,
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                            confirmed,
                        )
                    }
                    None => (
                        config.ui_svg(SparrowIcons::FILE),
                        Some(config.color(SparrowColor::SPARROW_ICON_ACTIVE)),
                        "local".to_string(),
                        create_rw_signal(true),
                    ),
                };
                EditorTabChildViewInfo {
                    icon,
                    color,
                    name,
                    path: path.map(|opt| opt.0),
                    confirmed: Some(confirmed),
                }
            }),
            EditorTabChild::DiffEditor(diff_editor_id) => create_memo(move |_| {
                let config = config.get();
                let diff_editor_data = diff_editors
                    .with(|diff_editors| diff_editors.get(&diff_editor_id).cloned());
                let confirmed = diff_editor_data.as_ref().map(|d| d.confirmed);

                let info = diff_editor_data
                    .map(|diff_editor_data| {
                        [diff_editor_data.left, diff_editor_data.right].map(|data| {
                            let content =
                                data.doc_signal().with(|doc| doc.content.get());
                            match content {
                                DocContent::File { path, .. } => Some(path),
                                DocContent::Local => None,
                                DocContent::History(_) => {
                                    content.clipboard_label().map(PathBuf::from)
                                }
                                DocContent::Scratch { name, .. } => {
                                    Some(PathBuf::from(name))
                                }
                            }
                        })
                    })
                    .unwrap_or([None, None]);

                let (icon, color, path) = match info {
                    [Some(path), None] | [None, Some(path)] => {
                        let (svg, color) = config.file_svg(&path);
                        (
                            svg,
                            color,
                            format!(
                                "{} (Diff)",
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                            ),
                        )
                    }
                    [Some(left_path), Some(right_path)] => {
                        let (svg, color) =
                            config.files_svg(&[&left_path, &right_path]);
                        let [left_file_name, right_file_name] =
                            [&left_path, &right_path].map(|path| {
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                            });
                        (
                            svg,
                            color,
                            format!("{left_file_name} - {right_file_name} (Diff)"),
                        )
                    }
                    [None, None] => (
                        config.ui_svg(SparrowIcons::FILE),
                        Some(config.color(SparrowColor::SPARROW_ICON_ACTIVE)),
                        "local".to_string(),
                    ),
                };
                EditorTabChildViewInfo {
                    icon,
                    color,
                    name: path,
                    path: None,
                    confirmed,
                }
            }),
            EditorTabChild::Settings(_) => create_memo(move |_| {
                let config = config.get();
                EditorTabChildViewInfo {
                    icon: config.ui_svg(SparrowIcons::SETTINGS),
                    color: Some(config.color(SparrowColor::SPARROW_ICON_ACTIVE)),
                    name: "Settings".to_string(),
                    path: None,
                    confirmed: None,
                }
            }),
            EditorTabChild::ThemeColorSettings(_) => create_memo(move |_| {
                let config = config.get();
                EditorTabChildViewInfo {
                    icon: config.ui_svg(SparrowIcons::SYMBOL_COLOR),
                    color: Some(config.color(SparrowColor::SPARROW_ICON_ACTIVE)),
                    name: "Theme Colors".to_string(),
                    path: None,
                    confirmed: None,
                }
            }),
            EditorTabChild::Keymap(_) => create_memo(move |_| {
                let config = config.get();
                EditorTabChildViewInfo {
                    icon: config.ui_svg(SparrowIcons::KEYBOARD),
                    color: Some(config.color(SparrowColor::SPARROW_ICON_ACTIVE)),
                    name: "Keyboard Shortcuts".to_string(),
                    path: None,
                    confirmed: None,
                }
            }),
            EditorTabChild::Volt(_, id) => create_memo(move |_| {
                let config = config.get();
                let display_name = plugin
                    .installed
                    .with(|volts| volts.get(&id).cloned())
                    .map(|volt| volt.meta.with(|m| m.display_name.clone()))
                    .unwrap_or_else(|| id.name.clone());
                EditorTabChildViewInfo {
                    icon: config.ui_svg(SparrowIcons::SETTINGS),
                    color: Some(config.color(SparrowColor::SPARROW_ICON_ACTIVE)),
                    name: display_name,
                    path: None,
                    confirmed: None,
                }
            }),
        }
    }
}

#[derive(Clone)]
pub struct EditorTabData {
    pub scope: Scope,
    pub split: SplitId,
    pub editor_tab_id: EditorTabId,
    pub active: usize,
    pub children: Vec<(RwSignal<usize>, RwSignal<Rect>, EditorTabChild)>,
    pub window_origin: Point,
    pub layout_rect: Rect,
    pub locations: RwSignal<im::Vector<EditorLocation>>,
    pub current_location: RwSignal<usize>,
}

impl EditorTabData {
    pub fn get_editor(
        &self,
        editors: Editors,
        path: &Path,
    ) -> Option<(usize, EditorData)> {
        for (i, child) in self.children.iter().enumerate() {
            if let (_, _, EditorTabChild::Editor(editor_id)) = child
                && let Some(editor) = editors.editor_untracked(*editor_id)
            {
                let is_path = editor.doc().content.with_untracked(|content| {
                    if let DocContent::File { path: p, .. } = content {
                        p == path
                    } else {
                        false
                    }
                });
                if is_path {
                    return Some((i, editor));
                }
            }
        }
        None
    }

    pub fn get_unconfirmed_editor_tab_child(
        &self,
        editors: Editors,
        diff_editors: &im::HashMap<EditorId, DiffEditorData>,
    ) -> Option<(usize, EditorTabChild)> {
        for (i, (_, _, child)) in self.children.iter().enumerate() {
            match child {
                EditorTabChild::Editor(editor_id) => {
                    if let Some(editor) = editors.editor_untracked(*editor_id) {
                        let confirmed = editor.confirmed.get_untracked();
                        if !confirmed {
                            return Some((i, child.clone()));
                        }
                    }
                }
                EditorTabChild::DiffEditor(diff_editor_id) => {
                    if let Some(diff_editor) = diff_editors.get(diff_editor_id) {
                        let confirmed = diff_editor.confirmed.get_untracked();
                        if !confirmed {
                            return Some((i, child.clone()));
                        }
                    }
                }
                _ => (),
            }
        }
        None
    }

    pub fn tab_info(&self, data: &WindowTabData) -> Option<EditorTabInfo> {
        let diffs = data.main_split.diff_editors.get_untracked();
        EditorTabInfo::for_session(
            self.active,
            data.main_split.active_editor_tab.get_untracked()
                == Some(self.editor_tab_id),
            self.children.iter().map(|(_, _, child)| {
                child.child_info(&data.main_split.editors, &diffs)
            }),
        )
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    fn diff(version: &str, right_content: DocContent) -> EditorTabChildInfo {
        EditorTabChildInfo::DiffEditor(DiffEditorInfo {
            left_content: DocContent::History(crate::doc::DocHistory {
                path: "lib/main.dart".into(),
                version: version.into(),
            }),
            right_content,
        })
    }

    #[test]
    fn transient_diffs_do_not_shift_the_saved_active_tab() {
        let file = DocContent::File {
            path: "lib/main.dart".into(),
            read_only: false,
        };
        let children = [
            EditorTabChildInfo::Settings,
            diff("clipboard:1", file.clone()),
            diff("head", file),
            diff(
                "clipboard:2",
                DocContent::History(crate::doc::DocHistory {
                    path: "lib/main.dart".into(),
                    version: "selection:2".into(),
                }),
            ),
            EditorTabChildInfo::Keymap,
        ];
        for (active, expected) in [0, 0, 1, 1, 2].into_iter().enumerate() {
            let saved = EditorTabInfo::for_session(
                active,
                true,
                children.iter().cloned().map(Some),
            )
            .unwrap();
            assert_eq!(saved.active, expected);
            assert!(saved.is_focus);
            assert!(matches!(
                saved.children.as_slice(),
                [
                    EditorTabChildInfo::Settings,
                    EditorTabChildInfo::DiffEditor(_),
                    EditorTabChildInfo::Keymap
                ]
            ));
            let encoded = serde_json::to_string(&saved).unwrap();
            assert!(encoded.contains("head"));
            assert!(
                !encoded.contains("clipboard:") && !encoded.contains("selection:")
            );
        }
    }

    #[test]
    fn clipboard_only_split_is_empty_but_missing_editors_still_abort_snapshot() {
        let clipboard = Some(diff("clipboard:3", DocContent::Local));
        let saved =
            EditorTabInfo::for_session(0, false, std::iter::once(clipboard.clone()))
                .unwrap();
        assert_eq!(saved.active, 0);
        assert!(saved.children.is_empty());
        assert!(
            EditorTabInfo::for_session(0, false, [clipboard, None].into_iter())
                .is_none()
        );
    }

    #[test]
    fn missing_editor_aborts_snapshot_instead_of_panicking_or_dropping_tabs() {
        let scope = Scope::new();
        let editors = Editors(scope.create_rw_signal(im::HashMap::new()));
        let diffs = im::HashMap::new();
        let closed = EditorTabChild::Editor(EditorId::next());
        let closed_diff = EditorTabChild::DiffEditor(DiffEditorId::next());
        let live = EditorTabChild::Settings(SettingsId::next());
        assert!(closed.child_info(&editors, &diffs).is_none());
        assert!(closed_diff.child_info(&editors, &diffs).is_none());
        let incomplete = [live.clone(), closed]
            .iter()
            .map(|child| child.child_info(&editors, &diffs))
            .collect::<Option<Vec<_>>>();
        assert!(incomplete.is_none());
        assert!(live.child_info(&editors, &diffs).is_some());
        scope.dispose();
    }
}
