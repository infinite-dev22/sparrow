use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use floem::{
    ViewId,
    action::TimerToken,
    ext_event::create_ext_action,
    peniko::kurbo::{Point, Size},
    reactive::{
        Memo, ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith,
        use_context,
    },
    window::WindowId,
};
use serde::{Deserialize, Serialize};

use crate::{
    app::AppCommand,
    command::{InternalCommand, WindowCommand},
    config::SparrowConfig,
    db::SparrowDb,
    keypress::EventRef,
    listener::Listener,
    update::ReleaseInfo,
    widgets::alert::AlertButton,
    window_tab::{WindowTabData, WorkspaceInitialization},
    workspace::SparrowWorkspace,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabsInfo {
    pub active_tab: usize,
    pub workspaces: Vec<SparrowWorkspace>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub size: Size,
    pub pos: Point,
    pub maximised: bool,
    pub tabs: TabsInfo,
}

fn make_window_info(
    size: Size,
    pos: Point,
    maximised: bool,
    tabs: TabsInfo,
) -> WindowInfo {
    WindowInfo {
        size,
        pos,
        maximised,
        tabs,
    }
}

fn initial_layout_size(size: Size) -> Size {
    if size.width.is_finite()
        && size.height.is_finite()
        && size.width > 0.0
        && size.height > 0.0
    {
        size
    } else {
        Size::new(900.0, 640.0)
    }
}

#[derive(Clone)]
pub struct WindowCommonData {
    pub window_command: Listener<WindowCommand>,
    pub window_scale: RwSignal<f64>,
    pub size: RwSignal<Size>,
    pub geometry_revision: RwSignal<u64>,
    pub num_window_tabs: Memo<usize>,
    pub window_maximized: RwSignal<bool>,
    pub window_tab_header_height: RwSignal<f64>,
    pub latest_release: ReadSignal<Arc<Option<ReleaseInfo>>>,
    pub ime_allowed: RwSignal<bool>,
    pub cursor_blink_timer: RwSignal<TimerToken>,
    // the value to be update by cursor blinking
    pub hide_cursor: RwSignal<bool>,
    pub app_view_id: RwSignal<ViewId>,
    pub extra_plugin_paths: Arc<Vec<PathBuf>>,
}

/// `WindowData` is the application model for a top-level window.
///
/// A top-level window can be independently moved around and
/// resized using your window manager. Normally Sparrow has only one
/// top-level window, but new ones can be created using the "New Window"
/// command.
///
/// Each window has its own collection of "window tabs" (again, there is
/// normally only one window tab), size, position etc.
#[derive(Clone)]
pub struct WindowData {
    pub window_id: WindowId,
    pub scope: Scope,
    /// The set of tabs within the window. These tabs are high-level
    /// constructs for workspaces, in particular they are not **editor tabs**.
    pub window_tabs: RwSignal<im::Vector<(RwSignal<usize>, Rc<WindowTabData>)>>,
    pub num_window_tabs: Memo<usize>,
    /// The index of the active window tab.
    pub active: RwSignal<usize>,
    pub app_command: Listener<AppCommand>,
    pub position: RwSignal<Point>,
    pub root_view_id: RwSignal<ViewId>,
    pub window_scale: RwSignal<f64>,
    pub config: RwSignal<Arc<SparrowConfig>>,
    pub ime_enabled: RwSignal<bool>,
    pub common: Rc<WindowCommonData>,
    workspace_switch_requests: WorkspaceSwitchRequests,
    config_reload_revision: Arc<AtomicU64>,
    pub(crate) initial_workspace: Option<SparrowWorkspace>,
}

pub(crate) struct WindowInit {
    pub(crate) window_id: WindowId,
    pub(crate) app_view_id: RwSignal<ViewId>,
    pub(crate) info: WindowInfo,
    pub(crate) config: Arc<SparrowConfig>,
    pub(crate) window_scale: RwSignal<f64>,
    pub(crate) latest_release: ReadSignal<Arc<Option<ReleaseInfo>>>,
    pub(crate) extra_plugin_paths: Arc<Vec<PathBuf>>,
    pub(crate) app_command: Listener<AppCommand>,
}

#[derive(Clone, Default)]
struct WorkspaceSwitchRequests(Rc<Cell<u64>>);

impl WorkspaceSwitchRequests {
    fn begin(&self) -> u64 {
        let next = self.0.get().wrapping_add(1);
        self.0.set(next);
        next
    }

    fn is_current(&self, request: u64) -> bool {
        self.0.get() == request
    }
}

impl WindowData {
    pub(crate) fn new(init: WindowInit) -> Self {
        let WindowInit {
            window_id,
            app_view_id,
            info,
            config,
            window_scale,
            latest_release,
            extra_plugin_paths,
            app_command,
        } = init;
        let cx = Scope::new();
        let initial_size = initial_layout_size(info.size);
        let config = cx.create_rw_signal(config);
        let root_view_id = cx.create_rw_signal(ViewId::new());

        let window_tabs = cx.create_rw_signal(im::Vector::new());
        let num_window_tabs =
            cx.create_memo(move |_| window_tabs.with(|tabs| tabs.len()));

        let window_command = Listener::new_empty(cx);
        let ime_allowed = cx.create_rw_signal(false);
        let window_maximized = cx.create_rw_signal(info.maximised);
        let size = cx.create_rw_signal(initial_size);
        let geometry_revision = cx.create_rw_signal(0);
        let window_tab_header_height = cx.create_rw_signal(0.0);
        let cursor_blink_timer = cx.create_rw_signal(TimerToken::INVALID);
        let hide_cursor = cx.create_rw_signal(false);

        let common = Rc::new(WindowCommonData {
            window_command,
            window_scale,
            size,
            geometry_revision,
            num_window_tabs,
            window_maximized,
            window_tab_header_height,
            latest_release,
            ime_allowed,
            cursor_blink_timer,
            hide_cursor,
            app_view_id,
            extra_plugin_paths,
        });

        let requested_workspace = info
            .tabs
            .workspaces
            .into_iter()
            .nth(info.tabs.active_tab)
            .unwrap_or_default();
        let initial_workspace = (requested_workspace.path.is_some()
            || requested_workspace.kind.is_remote())
        .then_some(requested_workspace.clone());
        let workspace = initial_workspace
            .as_ref()
            .map(|_| SparrowWorkspace::default())
            .unwrap_or(requested_workspace.clone());
        crate::widgets::file_picker::set_project(
            workspace
                .path
                .clone()
                .filter(|_| !workspace.kind.is_remote()),
        );
        if let Some(db) = use_context::<Arc<SparrowDb>>() {
            let _ = db.update_recent_workspace(&requested_workspace);
        }
        let window_tab = if initial_workspace.is_some() {
            Rc::new(WindowTabData::new_with_initialization(
                cx,
                Arc::new(workspace),
                common.clone(),
                WorkspaceInitialization::placeholder(
                    config.get_untracked().as_ref().clone(),
                ),
            ))
        } else {
            Rc::new(WindowTabData::new(cx, Arc::new(workspace), common.clone()))
        };
        window_tabs
            .update(|tabs| tabs.push_back((cx.create_rw_signal(0), window_tab)));

        let active = cx.create_rw_signal(0);
        let position = cx.create_rw_signal(info.pos);

        let window_data = Self {
            window_id,
            scope: cx,
            window_tabs,
            num_window_tabs,
            active,
            position,
            root_view_id,
            window_scale,
            app_command,
            config,
            ime_enabled: cx.create_rw_signal(false),
            common,
            workspace_switch_requests: WorkspaceSwitchRequests::default(),
            config_reload_revision: Arc::new(AtomicU64::new(0)),
            initial_workspace,
        };

        {
            let window_data = window_data.clone();
            window_data.common.window_command.listen(move |cmd| {
                window_data.run_window_command(cmd);
            });
        }

        {
            cx.create_effect(move |_| {
                let active = active.get();
                let tab = window_tabs
                    .with(|tabs| tabs.get(active).map(|(_, tab)| tab.clone()));
                if let Some(tab) = tab {
                    tab.common
                        .internal_command
                        .send(InternalCommand::ResetBlinkCursor);
                }
            })
        }

        window_data
    }

    pub fn reload_config(&self) {
        let revision =
            self.config_reload_revision.fetch_add(1, Ordering::Relaxed) + 1;
        let current_revision = self.config_reload_revision.clone();
        let window = self.clone();
        let send = create_ext_action(self.scope, move |(revision, config)| {
            if current_revision.load(Ordering::Relaxed) == revision {
                window.reload_config_with(Arc::new(config));
            }
        });
        let extra_plugin_paths = self.common.extra_plugin_paths.clone();
        std::thread::spawn(move || {
            let config = SparrowConfig::load(
                &SparrowWorkspace::default(),
                &[],
                &extra_plugin_paths,
            );
            send((revision, config));
        });
    }

    pub(crate) fn reload_config_with(&self, config: Arc<SparrowConfig>) {
        self.config_reload_revision.fetch_add(1, Ordering::Relaxed);
        self.config.set(config);
        let window_tabs = self.window_tabs.get_untracked();
        for (_, window_tab) in window_tabs {
            window_tab.reload_config();
        }
    }

    pub(crate) fn request_workspace(
        &self,
        workspace: SparrowWorkspace,
        files: Vec<sparrow_rpc::file::PathObject>,
    ) {
        let Some(current) = self.active_window_tab() else {
            return;
        };
        let request_id = self.workspace_switch_requests.begin();
        if current.workspace.kind == workspace.kind
            && current.workspace.path == workspace.path
        {
            current.open_paths(&files);
            return;
        }
        let opening = workspace.path.is_some() || workspace.kind.is_remote();
        let project_name = workspace.display().unwrap_or_default();
        let switch = {
            let window = self.clone();
            let workspace = workspace.clone();
            let files = files.clone();
            move || {
                switch_workspace_after_save(
                    window.clone(),
                    workspace.clone(),
                    files.clone(),
                    request_id,
                )
            }
        };
        let has_project =
            current.workspace.path.is_some() || current.workspace.kind.is_remote();
        let dirty = current
            .main_split
            .editors
            .with_editors_untracked(|editors| {
                editors.values().any(|editor| {
                    let doc = editor.doc();
                    !doc.is_pristine()
                        && !doc.content.with_untracked(|content| {
                            matches!(
                                content,
                                crate::doc::DocContent::File {
                                    read_only: false,
                                    ..
                                }
                            )
                        })
                })
            });
        if !has_project && !dirty {
            switch();
            return;
        }
        let active = current.alert_data.active;
        if opening {
            let db: Arc<SparrowDb> = use_context().unwrap();
            let app_command = self.app_command;
            if let Some(new_window) = db.open_project_in_new_window() {
                if new_window {
                    app_command.send(AppCommand::OpenWorkspaceInNewWindow {
                        workspace,
                        files,
                    });
                } else {
                    switch();
                }
                return;
            }

            let this_window_db = db.clone();
            let this_window = Rc::new(move |remember| {
                if remember
                    && let Err(error) =
                        this_window_db.save_open_project_in_new_window(false)
                {
                    tracing::error!(%error, "Could not save project-open preference");
                }
                switch();
            });
            let new_window_db = db;
            let new_window_workspace = workspace;
            let new_window_files = files;
            let new_window = Rc::new(move |remember| {
                if remember
                    && let Err(error) =
                        new_window_db.save_open_project_in_new_window(true)
                {
                    tracing::error!(%error, "Could not save project-open preference");
                }
                app_command.send(AppCommand::OpenWorkspaceInNewWindow {
                    workspace: new_window_workspace.clone(),
                    files: new_window_files.clone(),
                });
            });
            current.alert_data.project_open.set(Some(
                crate::widgets::alert::ProjectOpenPrompt {
                    project_name,
                    unsaved_changes: dirty,
                    dont_ask_again: current.scope.create_rw_signal(false),
                    this_window,
                    new_window,
                },
            ));
            active.set(true);
            return;
        }

        let message = if dirty {
            "Close the current project? Open files will be saved first."
        } else {
            "Close the current project?"
        };
        current.alert_data.title.set("Close Project".into());
        current.alert_data.msg.set(message.into());
        current
            .alert_data
            .buttons
            .set(vec![crate::widgets::alert::AlertButton {
                text: "Close Project".into(),
                action: Rc::new(move || {
                    active.set(false);
                    switch();
                }),
            }]);
        active.set(true);
    }

    fn replace_workspace(
        &self,
        workspace: SparrowWorkspace,
        initialization: crate::window_tab::WorkspaceInitialization,
    ) {
        crate::widgets::file_picker::close_active();
        crate::widgets::file_picker::set_project(
            workspace
                .path
                .clone()
                .filter(|_| !workspace.kind.is_remote()),
        );
        let db: Arc<SparrowDb> = use_context().unwrap();
        for (_, old) in self.window_tabs.get_untracked() {
            if let Err(error) = db.save_window_tab(old.clone()) {
                tracing::error!(%error, "Could not save workspace state");
            }
            old.proxy.shutdown();
        }
        let _ = db.update_recent_workspace(&workspace);
        let tab = Rc::new(WindowTabData::new_with_initialization(
            self.scope,
            Arc::new(workspace),
            self.common.clone(),
            initialization,
        ));
        self.window_tabs
            .set(im::vector![(self.scope.create_rw_signal(0), tab)]);
        self.active.set(0);
        self.app_command.send(AppCommand::SaveApp);
    }

    pub(crate) fn save_unsaved_files(
        &self,
        complete: impl FnOnce(Result<(), String>) + 'static,
    ) {
        let complete: WindowSaveCompletion =
            Rc::new(RefCell::new(Some(Box::new(complete))));
        save_window_tabs_until_clean(self.clone(), complete);
    }

    fn has_unsaved_files(&self) -> bool {
        self.window_tabs.with_untracked(|tabs| {
            tabs.iter()
                .any(|(_, tab)| tab.main_split.has_unsaved_files())
        })
    }

    pub fn run_window_command(&self, cmd: WindowCommand) {
        match cmd {
            WindowCommand::OpenPaths(paths) => {
                if let Some(folder) = paths.iter().find(|path| path.is_dir) {
                    let path = folder.path.clone();
                    let kind = self
                        .active_window_tab()
                        .map(|tab| tab.workspace.kind.clone())
                        .unwrap_or(crate::workspace::SparrowWorkspaceType::Local);
                    self.request_workspace(
                        SparrowWorkspace {
                            kind,
                            path: Some(path),
                            last_open: 0,
                        },
                        paths.into_iter().filter(|path| !path.is_dir).collect(),
                    );
                } else if let Some(tab) = self.active_window_tab() {
                    tab.open_paths(&paths);
                }
            }
            WindowCommand::SetWorkspace { workspace }
            | WindowCommand::OpenProjectTab { workspace }
            | WindowCommand::NewWorkspaceTab { workspace, .. } => {
                self.request_workspace(workspace, Vec::new());
            }
            WindowCommand::CloseWorkspaceTab { .. } => {
                self.request_workspace(SparrowWorkspace::default(), Vec::new());
            }
            WindowCommand::NextWorkspaceTab => {
                let active = self.active.get_untracked();
                let tabs_len = self.window_tabs.with_untracked(|tabs| tabs.len());
                if tabs_len > 1 {
                    let active = if active >= tabs_len - 1 {
                        0
                    } else {
                        active + 1
                    };
                    self.active.set(active);
                }
            }
            WindowCommand::PreviousWorkspaceTab => {
                let active = self.active.get_untracked();
                let tabs_len = self.window_tabs.with_untracked(|tabs| tabs.len());
                if tabs_len > 1 {
                    let active = if active == 0 {
                        tabs_len - 1
                    } else {
                        active - 1
                    };
                    self.active.set(active);
                }
            }
            WindowCommand::CloseWindow => {
                self.app_command
                    .send(AppCommand::CloseWindow(self.window_id));
            }
        }
        self.app_command.send(AppCommand::SaveApp);
    }

    pub fn key_down<'a>(&self, event: impl Into<EventRef<'a>> + Copy) -> bool {
        let active = self.active.get_untracked();
        let window_tab = self.window_tabs.with_untracked(|window_tabs| {
            window_tabs
                .get(active)
                .or_else(|| window_tabs.last())
                .cloned()
        });
        if let Some((_, window_tab)) = window_tab {
            window_tab.key_down(event)
        } else {
            false
        }
    }

    pub fn info(&self) -> WindowInfo {
        let workspaces: Vec<SparrowWorkspace> = self
            .window_tabs
            .get_untracked()
            .iter()
            .map(|(_, t)| (*t.workspace).clone())
            .collect();
        make_window_info(
            self.common.size.get_untracked(),
            self.position.get_untracked(),
            self.common.window_maximized.get_untracked(),
            TabsInfo {
                active_tab: self.active.get_untracked(),
                workspaces,
            },
        )
    }

    pub fn active_window_tab(&self) -> Option<Rc<WindowTabData>> {
        let window_tabs = self.window_tabs.get_untracked();
        let active = self
            .active
            .get_untracked()
            .min(window_tabs.len().saturating_sub(1));
        window_tabs.get(active).map(|(_, tab)| tab.clone())
    }

    pub fn move_tab(&self, from_index: usize, to_index: usize) {
        if from_index == to_index {
            return;
        }

        let to_index = if from_index < to_index {
            to_index - 1
        } else {
            to_index
        };
        self.window_tabs.update(|tabs| {
            let tab = tabs.remove(from_index);
            tabs.insert(to_index, tab);
        });
        self.active.set(to_index);
    }
}

fn switch_workspace_after_save(
    window: WindowData,
    workspace: SparrowWorkspace,
    files: Vec<sparrow_rpc::file::PathObject>,
    request_id: u64,
) {
    if !window.workspace_switch_requests.is_current(request_id) {
        return;
    }
    let Some(current) = window.active_window_tab() else {
        return;
    };
    let alert = current.alert_data.clone();
    window
        .clone()
        .save_unsaved_files(move |result| match result {
            Ok(()) => {
                if window.workspace_switch_requests.is_current(request_id) {
                    prepare_workspace_and_replace(
                        window, workspace, files, request_id,
                    );
                }
            }
            Err(error) => {
                if !window.workspace_switch_requests.is_current(request_id) {
                    return;
                }
                let retry_window = window.clone();
                let retry_workspace = workspace.clone();
                let retry_files = files.clone();
                let active = alert.active;
                let keep_open_alert = alert.clone();
                alert.title.set("Unable to save open files".into());
                alert.msg.set(error);
                alert.buttons.set(vec![
                    AlertButton {
                        text: "Retry".into(),
                        action: Rc::new(move || {
                            active.set(false);
                            switch_workspace_after_save(
                                retry_window.clone(),
                                retry_workspace.clone(),
                                retry_files.clone(),
                                request_id,
                            );
                        }),
                    },
                    AlertButton {
                        text: "Keep Open".into(),
                        action: Rc::new(move || keep_open_alert.active.set(false)),
                    },
                ]);
                alert.active.set(true);
            }
        });
}

fn prepare_workspace_and_replace(
    window: WindowData,
    workspace: SparrowWorkspace,
    files: Vec<sparrow_rpc::file::PathObject>,
    request_id: u64,
) {
    let Some(current) = window.active_window_tab() else {
        return;
    };
    let db: Arc<SparrowDb> = use_context().unwrap();
    let extra_plugin_paths = window.common.extra_plugin_paths.clone();
    let task_title = workspace
        .display()
        .map(|name| format!("Opening {name}"))
        .unwrap_or_else(|| "Preparing workspace".into());
    let task = current.common.background_tasks.begin(task_title, None);
    let progress = current.common.background_tasks.reporter();
    let assets_root = workspace
        .path
        .clone()
        .filter(|_| !workspace.kind.is_remote());
    let worker_workspace = workspace.clone();
    let send =
        floem::ext_event::create_ext_action(window.scope, move |initialization| {
            if !window.workspace_switch_requests.is_current(request_id) {
                return;
            }
            window.replace_workspace(workspace, initialization);
            if let Some(root) = assets_root {
                std::thread::spawn(move || crate::dart::assets::start(root));
            }
            if let Some(tab) = window.active_window_tab() {
                tab.open_paths(&files);
            }
        });

    std::thread::spawn(move || {
        let _task = task;
        let initialization = crate::window_tab::WorkspaceInitialization::load(
            &worker_workspace,
            &db,
            &extra_plugin_paths,
            Some(progress),
        );
        send(initialization);
    });
}

type WindowSaveCompletion = Rc<RefCell<Option<Box<dyn FnOnce(Result<(), String>)>>>>;

fn save_window_tabs_until_clean(window: WindowData, complete: WindowSaveCompletion) {
    let tabs = window
        .window_tabs
        .with_untracked(|tabs| tabs.iter().map(|(_, tab)| tab.clone()).collect());
    let check_window = window.clone();
    save_window_tabs_pass(
        tabs,
        Box::new(move |result| match result {
            Err(error) => {
                if let Some(complete) = complete.borrow_mut().take() {
                    complete(Err(error));
                }
            }
            Ok(()) if check_window.has_unsaved_files() => {
                save_window_tabs_until_clean(check_window, complete);
            }
            Ok(()) => {
                if let Some(complete) = complete.borrow_mut().take() {
                    complete(Ok(()));
                }
            }
        }),
    );
}

fn save_window_tabs_pass(
    mut tabs: Vec<Rc<WindowTabData>>,
    complete: Box<dyn FnOnce(Result<(), String>)>,
) {
    let Some(tab) = tabs.pop() else {
        complete(Ok(()));
        return;
    };
    tab.main_split
        .save_unsaved_files(move |result| match result {
            Ok(()) => save_window_tabs_pass(tabs, complete),
            Err(error) => complete(Err(error)),
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_layout_size_uses_saved_window_dimensions() {
        let saved = Size::new(1440.0, 900.0);

        assert_eq!(initial_layout_size(saved), saved);
    }

    #[test]
    fn initial_layout_size_falls_back_for_empty_dimensions() {
        assert_eq!(initial_layout_size(Size::ZERO), Size::new(900.0, 640.0));
    }

    #[test]
    fn serialized_window_info_remembers_geometry_and_maximized_state() {
        let expected = make_window_info(
            Size::new(1440.0, 900.0),
            Point::new(24.0, 36.0),
            true,
            TabsInfo {
                active_tab: 0,
                workspaces: Vec::new(),
            },
        );

        let encoded = serde_json::to_string(&expected).unwrap();
        let restored: WindowInfo = serde_json::from_str(&encoded).unwrap();

        assert_eq!(restored.size, expected.size);
        assert_eq!(restored.pos, expected.pos);
        assert!(restored.maximised);
    }

    #[test]
    fn newer_workspace_open_request_invalidates_older_request() {
        let requests = WorkspaceSwitchRequests::default();

        let older = requests.begin();
        let newer = requests.begin();

        assert!(!requests.is_current(older));
        assert!(requests.is_current(newer));
    }
}
