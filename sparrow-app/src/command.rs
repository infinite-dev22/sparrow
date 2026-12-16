use std::{path::PathBuf, rc::Rc};

pub use floem::views::editor::command::CommandExecuted;
use floem::{
    ViewId,
    keyboard::Modifiers,
    peniko::kurbo::Vec2,
    views::editor::{command::Command, id::EditorId},
};
use indexmap::IndexMap;
use lsp_types::{CodeActionOrCommand, WorkspaceEdit};
use serde_json::Value;
use sparrow_core::command::{
    EditCommand, FocusCommand, MotionModeCommand, MoveCommand,
    MultiSelectionCommand, ScrollCommand,
};
use sparrow_rpc::{
    dap_types::{DapId, RunDebugConfig},
    plugin::{PluginId, VoltID},
    proxy::ProxyStatus,
    terminal::{TermId, TerminalProfile},
};
use strum::{EnumMessage, IntoEnumIterator};
use strum_macros::{Display, EnumIter, EnumString, IntoStaticStr};

use crate::{
    debug::RunDebugMode,
    doc::Doc,
    editor::location::EditorLocation,
    editor_tab::EditorTabChild,
    id::EditorTabId,
    main_split::{SplitDirection, SplitMoveDirection, TabCloseKind},
    widgets::alert::AlertButton,
    workspace::SparrowWorkspace,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SparrowCommand {
    pub kind: CommandKind,
    pub data: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandKind {
    Workbench(SparrowWorkbenchCommand),
    Edit(EditCommand),
    Move(MoveCommand),
    Scroll(ScrollCommand),
    Focus(FocusCommand),
    MotionMode(MotionModeCommand),
    MultiSelection(MultiSelectionCommand),
}

impl CommandKind {
    pub fn desc(&self) -> Option<&'static str> {
        match &self {
            CommandKind::Workbench(cmd) => cmd.get_message(),
            CommandKind::Edit(cmd) => cmd.get_message(),
            CommandKind::Move(cmd) => cmd.get_message(),
            CommandKind::Scroll(cmd) => cmd.get_message(),
            CommandKind::Focus(cmd) => cmd.get_message(),
            CommandKind::MotionMode(cmd) => cmd.get_message(),
            CommandKind::MultiSelection(cmd) => match cmd {
                MultiSelectionCommand::SelectNextCurrent => {
                    Some("Add Selection for Next Occurrence")
                }
                MultiSelectionCommand::SelectSkipCurrent => Some("Skip Occurrence"),
                MultiSelectionCommand::SelectUndo => Some("Unselect Occurrence"),
                MultiSelectionCommand::SelectAllCurrent => {
                    Some("Select All Occurrences")
                }
                _ => cmd.get_message(),
            },
        }
    }

    pub fn str(&self) -> &'static str {
        match &self {
            CommandKind::Workbench(cmd) => cmd.into(),
            CommandKind::Edit(cmd) => cmd.into(),
            CommandKind::Move(cmd) => cmd.into(),
            CommandKind::Scroll(cmd) => cmd.into(),
            CommandKind::Focus(cmd) => cmd.into(),
            CommandKind::MotionMode(cmd) => cmd.into(),
            CommandKind::MultiSelection(cmd) => cmd.into(),
        }
    }
}
impl From<Command> for CommandKind {
    fn from(cmd: Command) -> Self {
        use Command::*;
        match cmd {
            Edit(edit) => CommandKind::Edit(edit),
            Move(movement) => CommandKind::Move(movement),
            Scroll(scroll) => CommandKind::Scroll(scroll),
            MotionMode(motion_mode) => CommandKind::MotionMode(motion_mode),
            MultiSelection(multi_selection) => {
                CommandKind::MultiSelection(multi_selection)
            }
        }
    }
}

pub fn sparrow_internal_commands() -> IndexMap<String, SparrowCommand> {
    let mut commands = IndexMap::new();

    for c in SparrowWorkbenchCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::Workbench(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    for c in EditCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::Edit(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    for c in MoveCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::Move(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    for c in ScrollCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::Scroll(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    for c in FocusCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::Focus(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    for c in MotionModeCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::MotionMode(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    for c in MultiSelectionCommand::iter() {
        let command = SparrowCommand {
            kind: CommandKind::MultiSelection(c.clone()),
            data: None,
        };
        commands.insert(c.to_string(), command);
    }

    commands
}

#[derive(
    Display,
    EnumString,
    EnumIter,
    Clone,
    PartialEq,
    Eq,
    Debug,
    EnumMessage,
    IntoStaticStr,
)]
pub enum SparrowWorkbenchCommand {
    #[strum(serialize = "enable_modal_editing")]
    #[strum(message = "Enable Modal Editing")]
    EnableModal,

    #[strum(serialize = "disable_modal_editing")]
    #[strum(message = "Disable Modal Editing")]
    DisableModal,

    #[strum(serialize = "open_folder")]
    #[strum(message = "Open Folder")]
    OpenFolder,

    #[strum(serialize = "close_folder")]
    #[strum(message = "Close Folder")]
    CloseFolder,

    #[strum(serialize = "open_file")]
    #[strum(message = "Open File")]
    OpenFile,

    #[strum(serialize = "show_call_hierarchy")]
    #[strum(message = "Show Call Hierarchy")]
    ShowCallHierarchy,

    #[strum(serialize = "show_type_hierarchy")]
    #[strum(message = "Show Type Hierarchy")]
    ShowTypeHierarchy,

    #[strum(serialize = "find_references")]
    #[strum(message = "Find References")]
    FindReferences,

    #[strum(serialize = "show_usages")]
    #[strum(message = "Show Usages")]
    ShowUsages,

    #[strum(serialize = "go_to_implementation")]
    #[strum(message = "Go to Implementation")]
    GoToImplementation,

    #[strum(serialize = "go_to_super")]
    #[strum(message = "Go to Super Declaration")]
    GoToSuper,

    #[strum(serialize = "quick_definition")]
    #[strum(message = "Quick Definition")]
    QuickDefinition,

    #[strum(serialize = "context_info")]
    #[strum(message = "Context Info")]
    ContextInfo,

    #[strum(serialize = "parameter_info")]
    #[strum(message = "Parameter Info")]
    ParameterInfo,

    #[strum(serialize = "cyclic_expand_word")]
    #[strum(message = "Cyclic Expand Word")]
    CyclicExpandWord,

    #[strum(serialize = "cyclic_expand_word_backward")]
    #[strum(message = "Cyclic Expand Word (Backward)")]
    CyclicExpandWordBackward,

    #[strum(serialize = "recent_files")]
    #[strum(message = "Recent Files")]
    RecentFiles,

    #[strum(serialize = "reopen_closed_tab")]
    #[strum(message = "Reopen Closed Tab")]
    ReopenClosedTab,

    #[strum(serialize = "recent_locations")]
    #[strum(message = "Recent Locations")]
    RecentLocations,

    #[strum(serialize = "recent_edit_locations")]
    #[strum(message = "Recent Edit Locations")]
    RecentEditLocations,

    #[strum(serialize = "move_statement_up")]
    #[strum(message = "Move Statement Up")]
    MoveStatementUp,

    #[strum(serialize = "toggle_block_comment")]
    #[strum(message = "Comment with Block Comment")]
    ToggleBlockComment,

    #[strum(serialize = "copy_reference")]
    #[strum(message = "Copy Reference")]
    CopyReference,

    #[strum(serialize = "paste_from_history")]
    #[strum(message = "Paste from History…")]
    PasteFromHistory,

    #[strum(serialize = "compare_with_clipboard")]
    #[strum(message = "Compare with Clipboard")]
    CompareWithClipboard,

    #[strum(serialize = "duplicate_line_or_selection")]
    #[strum(message = "Duplicate Line or Selection")]
    DuplicateLineOrSelection,

    #[strum(serialize = "toggle_case")]
    #[strum(message = "Toggle Case")]
    ToggleCase,

    #[strum(serialize = "sort_lines")]
    #[strum(message = "Sort Lines")]
    SortLines,

    #[strum(serialize = "reverse_lines")]
    #[strum(message = "Reverse Lines")]
    ReverseLines,

    #[strum(serialize = "move_statement_down")]
    #[strum(message = "Move Statement Down")]
    MoveStatementDown,

    #[strum(serialize = "move_element_left")]
    #[strum(message = "Move Element Left")]
    MoveElementLeft,

    #[strum(serialize = "move_element_right")]
    #[strum(message = "Move Element Right")]
    MoveElementRight,

    #[strum(serialize = "surround_with")]
    #[strum(message = "Surround With…")]
    SurroundWith,

    #[strum(serialize = "unwrap_remove")]
    #[strum(message = "Unwrap/Remove…")]
    UnwrapRemove,

    #[strum(serialize = "complete_current_statement")]
    #[strum(message = "Complete Current Statement")]
    CompleteCurrentStatement,

    #[strum(serialize = "expand_postfix_template")]
    #[strum(message = "Expand Postfix Template")]
    ExpandPostfixTemplate,

    #[strum(serialize = "previous_method")]
    #[strum(message = "Previous Method")]
    PreviousMethod,

    #[strum(serialize = "next_method")]
    #[strum(message = "Next Method")]
    NextMethod,

    #[strum(serialize = "previous_todo")]
    #[strum(message = "Previous TODO")]
    PreviousTodo,

    #[strum(serialize = "next_todo")]
    #[strum(message = "Next TODO")]
    NextTodo,

    #[strum(serialize = "implement_methods")]
    #[strum(message = "Implement Methods")]
    ImplementMethods,

    #[strum(serialize = "override_methods")]
    #[strum(message = "Override Methods")]
    OverrideMethods,

    #[strum(serialize = "generate_code")]
    #[strum(message = "Generate Code…")]
    GenerateCode,

    #[strum(serialize = "go_to_test")]
    #[strum(message = "Go to Test or Test Subject")]
    GoToTest,

    #[strum(serialize = "reveal_in_panel")]
    #[strum(message = "Reveal in Panel")]
    RevealInPanel,

    #[strum(serialize = "source_control_open_active_file_remote_url")]
    #[strum(message = "Source Control: Open Remote File Url")]
    SourceControlOpenActiveFileRemoteUrl,

    #[cfg(not(target_os = "macos"))]
    #[strum(serialize = "reveal_in_file_explorer")]
    #[strum(message = "Reveal in System File Explorer")]
    RevealInFileExplorer,

    #[cfg(target_os = "macos")]
    #[strum(serialize = "reveal_in_file_explorer")]
    #[strum(message = "Reveal in Finder")]
    RevealInFileExplorer,

    #[strum(serialize = "run_in_terminal")]
    #[strum(message = "Run in Terminal")]
    RunInTerminal,

    #[strum(serialize = "reveal_active_file_in_file_explorer")]
    #[strum(message = "Reveal Active File in File Explorer")]
    RevealActiveFileInFileExplorer,

    #[strum(serialize = "file_explorer.rename")]
    #[strum(message = "Rename File")]
    FileExplorerRename,

    #[strum(serialize = "file_explorer.trash")]
    #[strum(message = "Trash File")]
    FileExplorerTrash,

    #[strum(serialize = "open_ui_inspector")]
    #[strum(message = "Open Internal UI Inspector")]
    OpenUIInspector,

    #[strum(serialize = "show_env")]
    #[strum(message = "Show Environment")]
    ShowEnvironment,

    #[strum(serialize = "change_color_theme")]
    #[strum(message = "Change Color Theme")]
    ChangeColorTheme,

    #[strum(serialize = "change_icon_theme")]
    #[strum(message = "Change Icon Theme")]
    ChangeIconTheme,

    #[strum(serialize = "open_settings")]
    #[strum(message = "Open Settings")]
    OpenSettings,

    #[strum(serialize = "open_settings_file")]
    #[strum(message = "Open Settings File")]
    OpenSettingsFile,

    #[strum(serialize = "open_settings_directory")]
    #[strum(message = "Open Settings Directory")]
    OpenSettingsDirectory,

    #[strum(serialize = "open_theme_color_settings")]
    #[strum(message = "Open Theme Color Settings")]
    OpenThemeColorSettings,

    #[strum(serialize = "open_keyboard_shortcuts")]
    #[strum(message = "Open Keyboard Shortcuts")]
    OpenKeyboardShortcuts,

    #[strum(serialize = "open_keyboard_shortcuts_file")]
    #[strum(message = "Open Keyboard Shortcuts File")]
    OpenKeyboardShortcutsFile,

    #[strum(serialize = "open_log_file")]
    #[strum(message = "Show IDE Logs")]
    OpenLogFile,

    #[strum(serialize = "open_logs_directory")]
    #[strum(message = "Open Logs Directory")]
    OpenLogsDirectory,

    #[strum(serialize = "open_proxy_directory")]
    #[strum(message = "Open Proxy Directory")]
    OpenProxyDirectory,

    #[strum(serialize = "open_themes_directory")]
    #[strum(message = "Open Themes Directory")]
    OpenThemesDirectory,

    #[strum(serialize = "open_plugins_directory")]
    #[strum(message = "Open Local Themes Directory")]
    OpenPluginsDirectory,

    #[strum(serialize = "open_grammars_directory")]
    #[strum(message = "Open Grammars Directory")]
    OpenGrammarsDirectory,

    #[strum(serialize = "open_queries_directory")]
    #[strum(message = "Open Queries Directory")]
    OpenQueriesDirectory,

    #[strum(serialize = "zoom_in")]
    #[strum(message = "Zoom In")]
    ZoomIn,

    #[strum(serialize = "zoom_out")]
    #[strum(message = "Zoom Out")]
    ZoomOut,

    #[strum(serialize = "zoom_reset")]
    #[strum(message = "Reset Zoom")]
    ZoomReset,

    #[strum(serialize = "close_window_tab")]
    #[strum(message = "Close Current Window Tab")]
    CloseWindowTab,

    #[strum(serialize = "new_window_tab")]
    #[strum(message = "Create New Window Tab")]
    NewWindowTab,

    #[strum(serialize = "new_terminal_tab")]
    #[strum(message = "Create New Terminal Tab")]
    NewTerminalTab,

    #[strum(serialize = "close_terminal_tab")]
    #[strum(message = "Close Terminal Tab")]
    CloseTerminalTab,

    #[strum(serialize = "next_terminal_tab")]
    #[strum(message = "Next Terminal Tab")]
    NextTerminalTab,

    #[strum(serialize = "previous_terminal_tab")]
    #[strum(message = "Previous Terminal Tab")]
    PreviousTerminalTab,

    #[strum(serialize = "next_window_tab")]
    #[strum(message = "Go To Next Window Tab")]
    NextWindowTab,

    #[strum(serialize = "previous_window_tab")]
    #[strum(message = "Go To Previous Window Tab")]
    PreviousWindowTab,

    #[strum(serialize = "reload_window")]
    #[strum(message = "Reload Window")]
    ReloadWindow,

    #[strum(message = "New Window")]
    #[strum(serialize = "new_window")]
    NewWindow,

    #[strum(message = "Close Window")]
    #[strum(serialize = "close_window")]
    CloseWindow,

    #[strum(message = "New File")]
    #[strum(serialize = "new_file")]
    NewFile,

    #[strum(message = "Project: New File")]
    #[strum(serialize = "project_new_file")]
    ProjectNewFile,

    #[strum(message = "Project: New Directory")]
    #[strum(serialize = "project_new_directory")]
    ProjectNewDirectory,

    #[strum(message = "Clone Repository")]
    #[strum(serialize = "project_clone_repository")]
    CloneRepository,
    #[strum(message = "Scaffold: New Feature…")]
    #[strum(serialize = "scaffold_new_feature")]
    ScaffoldNewFeature,
    #[strum(message = "Scaffold: New From Pack…")]
    #[strum(serialize = "scaffold_from_pack")]
    ScaffoldFromPack,
    #[strum(message = "Scaffold: Manage Templates…")]
    #[strum(serialize = "scaffold_manage_templates")]
    ScaffoldManageTemplates,
    #[strum(message = "Scaffold: Export Bundled Template…")]
    #[strum(serialize = "scaffold_export_pack")]
    ScaffoldExportPack,
    #[strum(message = "Scaffold: Undo Last Scaffold…")]
    #[strum(serialize = "scaffold_undo")]
    ScaffoldUndo,
    #[strum(message = "Reformat Code…")]
    #[strum(serialize = "reformat_code_options")]
    ReformatCodeOptions,
    #[strum(message = "Replace in Editor")]
    #[strum(serialize = "replace_in_editor")]
    ReplaceInEditor,
    #[strum(message = "Search Everywhere")]
    #[strum(serialize = "search_everywhere")]
    SearchEverywhere,
    #[strum(message = "Find in Files…")]
    #[strum(serialize = "find_in_files")]
    FindInFiles,
    #[strum(message = "Replace in Files…")]
    #[strum(serialize = "replace_in_files")]
    ReplaceInFiles,
    #[strum(message = "Git Command…")]
    #[strum(serialize = "git_command")]
    GitCommand,
    #[strum(message = "Flutter Project Task")]
    #[strum(serialize = "flutter_project_task")]
    FlutterProjectTask,

    #[strum(serialize = "connect_ssh_host")]
    #[strum(message = "Connect to SSH Host")]
    ConnectSshHost,

    #[cfg(windows)]
    #[strum(serialize = "connect_wsl_host")]
    #[strum(message = "Connect to WSL Host")]
    ConnectWslHost,

    #[strum(serialize = "disconnect_remote")]
    #[strum(message = "Disconnect From Remote")]
    DisconnectRemote,

    #[strum(message = "Go To Line")]
    #[strum(serialize = "palette.line")]
    PaletteLine,

    #[strum(serialize = "palette")]
    #[strum(message = "Go to File")]
    Palette,

    #[strum(message = "Run Selected Configuration")]
    #[strum(serialize = "run_selected_configuration")]
    RunSelectedConfiguration,

    #[strum(serialize = "edit_run_configurations")]
    #[strum(message = "Edit Run/Debug Configurations")]
    EditRunConfigurations,

    #[strum(serialize = "run_current_file")]
    #[strum(message = "Run Current Dart File")]
    RunCurrentFile,

    #[strum(serialize = "debug_current_file")]
    #[strum(message = "Debug Current Dart File")]
    DebugCurrentFile,
    #[strum(message = "Profile Current Flutter File")]
    ProfileCurrentFile,

    #[strum(serialize = "optimize_imports")]
    #[strum(message = "Optimize Dart Imports")]
    OptimizeImports,

    #[strum(serialize = "rename_active_file")]
    #[strum(message = "Rename Active File")]
    RenameActiveFile,
    #[strum(message = "Move File…")]
    #[strum(serialize = "move_active_file")]
    MoveActiveFile,
    #[strum(message = "Safe Delete File…")]
    #[strum(serialize = "safe_delete_file")]
    SafeDeleteFile,
    #[strum(message = "Copy File…")]
    #[strum(serialize = "copy_active_file")]
    CopyActiveFile,
    #[strum(message = "Extract / Introduce…")]
    #[strum(serialize = "refactor_extract")]
    RefactorExtract,
    #[strum(message = "Inline…")]
    #[strum(serialize = "refactor_inline")]
    RefactorInline,

    #[strum(serialize = "toggle_breakpoint")]
    #[strum(message = "Toggle Breakpoint")]
    ToggleBreakpoint,
    #[strum(serialize = "collapse_all_regions")]
    #[strum(message = "Collapse All Regions")]
    CollapseAllRegions,
    #[strum(serialize = "expand_all_regions")]
    #[strum(message = "Expand All Regions")]
    ExpandAllRegions,
    #[strum(serialize = "run_to_cursor")]
    #[strum(message = "Run to Cursor")]
    RunToCursor,
    #[strum(serialize = "toggle_bookmark")]
    #[strum(message = "Toggle Bookmark")]
    ToggleBookmark,
    #[strum(serialize = "show_bookmarks")]
    #[strum(message = "Show Line Bookmarks")]
    ShowBookmarks,
    #[strum(serialize = "next_line_bookmark")]
    #[strum(message = "Next Line Bookmark")]
    NextLineBookmark,
    #[strum(serialize = "previous_line_bookmark")]
    #[strum(message = "Previous Line Bookmark")]
    PreviousLineBookmark,
    #[strum(serialize = "set_bookmark_1")]
    #[strum(message = "Set Numbered Bookmark 1")]
    SetBookmark1,
    #[strum(serialize = "goto_bookmark_1")]
    #[strum(message = "Go to Numbered Bookmark 1")]
    GoToBookmark1,
    #[strum(serialize = "set_bookmark_2")]
    #[strum(message = "Set Numbered Bookmark 2")]
    SetBookmark2,
    #[strum(serialize = "goto_bookmark_2")]
    #[strum(message = "Go to Numbered Bookmark 2")]
    GoToBookmark2,
    #[strum(serialize = "set_bookmark_3")]
    #[strum(message = "Set Numbered Bookmark 3")]
    SetBookmark3,
    #[strum(serialize = "goto_bookmark_3")]
    #[strum(message = "Go to Numbered Bookmark 3")]
    GoToBookmark3,
    #[strum(serialize = "set_bookmark_4")]
    #[strum(message = "Set Numbered Bookmark 4")]
    SetBookmark4,
    #[strum(serialize = "goto_bookmark_4")]
    #[strum(message = "Go to Numbered Bookmark 4")]
    GoToBookmark4,
    #[strum(serialize = "set_bookmark_5")]
    #[strum(message = "Set Numbered Bookmark 5")]
    SetBookmark5,
    #[strum(serialize = "goto_bookmark_5")]
    #[strum(message = "Go to Numbered Bookmark 5")]
    GoToBookmark5,
    #[strum(serialize = "set_bookmark_6")]
    #[strum(message = "Set Numbered Bookmark 6")]
    SetBookmark6,
    #[strum(serialize = "goto_bookmark_6")]
    #[strum(message = "Go to Numbered Bookmark 6")]
    GoToBookmark6,
    #[strum(serialize = "set_bookmark_7")]
    #[strum(message = "Set Numbered Bookmark 7")]
    SetBookmark7,
    #[strum(serialize = "goto_bookmark_7")]
    #[strum(message = "Go to Numbered Bookmark 7")]
    GoToBookmark7,
    #[strum(serialize = "set_bookmark_8")]
    #[strum(message = "Set Numbered Bookmark 8")]
    SetBookmark8,
    #[strum(serialize = "goto_bookmark_8")]
    #[strum(message = "Go to Numbered Bookmark 8")]
    GoToBookmark8,
    #[strum(serialize = "set_bookmark_9")]
    #[strum(message = "Set Numbered Bookmark 9")]
    SetBookmark9,
    #[strum(serialize = "goto_bookmark_9")]
    #[strum(message = "Go to Numbered Bookmark 9")]
    GoToBookmark9,

    #[strum(serialize = "next_change")]
    #[strum(message = "Next Change")]
    NextChange,
    #[strum(serialize = "previous_change")]
    #[strum(message = "Previous Change")]
    PreviousChange,

    #[strum(message = "Debug Selected Configuration")]
    #[strum(serialize = "debug_selected_configuration")]
    DebugSelectedConfiguration,

    #[strum(message = "Go To Symbol In File")]
    #[strum(serialize = "palette.symbol")]
    PaletteSymbol,

    #[strum(message = "Go To Class")]
    #[strum(serialize = "palette.workspace_class")]
    PaletteWorkspaceClass,

    #[strum(message = "Go To Symbol In Workspace")]
    #[strum(serialize = "palette.workspace_symbol")]
    PaletteWorkspaceSymbol,

    #[strum(message = "Command Palette")]
    #[strum(serialize = "palette.command")]
    PaletteCommand,

    #[strum(message = "Open Recent Workspace")]
    #[strum(serialize = "palette.workspace")]
    PaletteWorkspace,

    #[strum(message = "Run and Debug")]
    #[strum(serialize = "palette.run_and_debug")]
    PaletteRunAndDebug,

    #[strum(message = "Source Control: Checkout")]
    #[strum(serialize = "palette.scm_references")]
    PaletteSCMReferences,

    #[strum(message = "List Palette Types")]
    #[strum(serialize = "palette.palette_help")]
    PaletteHelp,

    #[strum(message = "List Palette Types and Files")]
    #[strum(serialize = "palette.palette_help_and_file")]
    PaletteHelpAndFile,

    #[strum(message = "Run and Debug Restart Current Running")]
    #[strum(serialize = "palette.run_and_debug_restart")]
    RunAndDebugRestart,

    #[strum(message = "Run and Debug Stop Current Running")]
    #[strum(serialize = "palette.run_and_debug_stop")]
    RunAndDebugStop,

    #[strum(serialize = "source_control.checkout_reference")]
    CheckoutReference,

    #[strum(serialize = "toggle_maximized_panel")]
    ToggleMaximizedPanel,

    #[strum(message = "Hide Active Tool Window")]
    #[strum(serialize = "hide_panel")]
    HidePanel,

    #[strum(message = "Hide/Restore All Tool Windows")]
    #[strum(serialize = "toggle_all_tool_windows")]
    ToggleAllToolWindows,

    #[strum(serialize = "show_panel")]
    ShowPanel,

    /// Toggles the panel passed in parameter.
    #[strum(serialize = "toggle_panel_focus")]
    TogglePanelFocus,

    /// Toggles the panel passed in parameter.
    #[strum(serialize = "toggle_panel_visual")]
    TogglePanelVisual,

    #[strum(message = "Toggle Left Panel")]
    #[strum(serialize = "toggle_panel_left_visual")]
    TogglePanelLeftVisual,

    #[strum(message = "Toggle Right Panel")]
    #[strum(serialize = "toggle_panel_right_visual")]
    TogglePanelRightVisual,

    #[strum(message = "Toggle Bottom Panel")]
    #[strum(serialize = "toggle_panel_bottom_visual")]
    TogglePanelBottomVisual,

    // Focus toggle commands
    #[strum(message = "Toggle Terminal Focus")]
    #[strum(serialize = "toggle_terminal_focus")]
    ToggleTerminalFocus,

    #[strum(serialize = "toggle_source_control_focus")]
    ToggleSourceControlFocus,

    #[strum(message = "Toggle Themes Focus")]
    #[strum(serialize = "toggle_plugin_focus")]
    TogglePluginFocus,

    #[strum(message = "Toggle File Explorer Focus")]
    #[strum(serialize = "toggle_file_explorer_focus")]
    ToggleFileExplorerFocus,

    #[strum(message = "Toggle Problem Focus")]
    #[strum(serialize = "toggle_problem_focus")]
    ToggleProblemFocus,

    #[strum(message = "Toggle Search Focus")]
    #[strum(serialize = "toggle_search_focus")]
    ToggleSearchFocus,

    #[strum(
        message = "Activate Run Tool Window",
        serialize = "activate_run_tool_window"
    )]
    ActivateRunToolWindow,
    #[strum(
        message = "Activate Debug Tool Window",
        serialize = "activate_debug_tool_window"
    )]
    ActivateDebugToolWindow,
    #[strum(serialize = "inspect_code")]
    #[strum(message = "Inspect Code")]
    InspectCode,
    #[strum(
        message = "Activate Problems Tool Window",
        serialize = "activate_problems_tool_window"
    )]
    ActivateProblemsToolWindow,
    #[strum(
        message = "Activate Structure Tool Window",
        serialize = "activate_structure_tool_window"
    )]
    ActivateStructureToolWindow,
    #[strum(
        message = "Activate Git Tool Window",
        serialize = "activate_git_tool_window"
    )]
    ActivateGitToolWindow,

    // Visual toggle commands
    #[strum(serialize = "toggle_terminal_visual")]
    ToggleTerminalVisual,

    #[strum(serialize = "toggle_source_control_visual")]
    ToggleSourceControlVisual,

    #[strum(serialize = "toggle_plugin_visual")]
    TogglePluginVisual,

    #[strum(serialize = "toggle_file_explorer_visual")]
    ToggleFileExplorerVisual,

    #[strum(serialize = "toggle_problem_visual")]
    ToggleProblemVisual,

    #[strum(serialize = "toggle_debug_visual")]
    ToggleDebugVisual,

    #[strum(serialize = "toggle_search_visual")]
    ToggleSearchVisual,

    #[strum(serialize = "focus_editor")]
    FocusEditor,

    #[strum(serialize = "focus_terminal")]
    FocusTerminal,

    #[strum(message = "Source Control: Init")]
    #[strum(serialize = "source_control_init")]
    SourceControlInit,

    #[strum(serialize = "source_control_commit")]
    SourceControlCommit,

    #[strum(serialize = "suggest_commit_message")]
    #[strum(message = "Suggest commit message")]
    SuggestCommitMessage,

    #[strum(message = "Source Control: Copy Remote File Url")]
    #[strum(serialize = "source_control_copy_active_file_remote_url")]
    SourceControlCopyActiveFileRemoteUrl,

    #[strum(message = "Source Control: Discard File Changes")]
    #[strum(serialize = "source_control_discard_active_file_changes")]
    SourceControlDiscardActiveFileChanges,

    #[strum(serialize = "source_control_discard_target_file_changes")]
    SourceControlDiscardTargetFileChanges,

    #[strum(message = "Source Control: Discard Workspace Changes")]
    #[strum(serialize = "source_control_discard_workspace_changes")]
    SourceControlDiscardWorkspaceChanges,

    #[strum(serialize = "export_current_theme_settings")]
    #[strum(message = "Export current settings to a theme file")]
    ExportCurrentThemeSettings,

    #[strum(serialize = "install_theme")]
    #[strum(message = "Install current theme file")]
    InstallTheme,

    #[strum(serialize = "change_file_language")]
    #[strum(message = "Change file syntax (Dart / Flutter project files)")]
    ChangeFileLanguage,

    #[strum(serialize = "change_file_line_ending")]
    #[strum(message = "Change current file line ending")]
    ChangeFileLineEnding,

    #[strum(serialize = "next_editor_tab")]
    #[strum(message = "Next Editor Tab")]
    NextEditorTab,

    #[strum(serialize = "previous_editor_tab")]
    #[strum(message = "Previous Editor Tab")]
    PreviousEditorTab,

    #[strum(serialize = "toggle_inlay_hints")]
    #[strum(message = "Toggle Inlay Hints")]
    ToggleInlayHints,

    #[strum(serialize = "restart_to_update")]
    RestartToUpdate,

    #[strum(serialize = "show_about")]
    #[strum(message = "About Sparrow")]
    ShowAbout,

    #[strum(message = "Save All Files")]
    #[strum(serialize = "save_all")]
    SaveAll,

    #[cfg(target_os = "macos")]
    #[strum(message = "Install Sparrow to PATH")]
    #[strum(serialize = "install_to_path")]
    InstallToPATH,

    #[cfg(target_os = "macos")]
    #[strum(message = "Uninstall Sparrow from PATH")]
    #[strum(serialize = "uninstall_from_path")]
    UninstallFromPATH,

    #[strum(serialize = "jump_location_backward")]
    JumpLocationBackward,

    #[strum(serialize = "jump_location_forward")]
    JumpLocationForward,

    #[strum(message = "Last Edit Location")]
    #[strum(serialize = "last_edit_location")]
    LastEditLocation,

    #[strum(serialize = "jump_location_backward_local")]
    JumpLocationBackwardLocal,

    #[strum(serialize = "jump_location_forward_local")]
    JumpLocationForwardLocal,

    #[strum(message = "Next Error in Workspace")]
    #[strum(serialize = "next_error")]
    NextError,

    #[strum(message = "Previous Error in Workspace")]
    #[strum(serialize = "previous_error")]
    PreviousError,

    #[strum(message = "Diff Files")]
    #[strum(serialize = "diff_files")]
    DiffFiles,

    #[strum(serialize = "quit")]
    #[strum(message = "Quit Editor")]
    Quit,

    #[strum(serialize = "go_to_location")]
    #[strum(message = "Go to Location")]
    GoToLocation,

    #[strum(serialize = "add_run_debug_config")]
    #[strum(message = "Add Run Debug Config")]
    AddRunDebugConfig,

    #[strum(serialize = "jump_highlight_next")]
    #[strum(message = "Find Next Usage in File")]
    JumpHighlightNext,

    #[strum(serialize = "jump_highlight_prev")]
    #[strum(message = "Find Previous Usage in File")]
    JumpHighlightPrev,

    #[strum(serialize = "dart.pub.get")]
    #[strum(message = "Pub Get")]
    DartPubGet,

    #[strum(serialize = "flutter_run")]
    #[strum(message = "Flutter: Run")]
    FlutterRun,

    #[strum(serialize = "flutter_hot_reload")]
    #[strum(message = "Flutter: Hot Reload")]
    FlutterHotReload,

    #[strum(serialize = "flutter_hot_restart")]
    #[strum(message = "Flutter: Hot Restart")]
    FlutterHotRestart,

    #[strum(serialize = "flutter_stop")]
    #[strum(message = "Flutter: Stop")]
    FlutterStop,

    #[strum(serialize = "flutter_run_test_at_cursor")]
    #[strum(message = "Run Test at Cursor")]
    FlutterRunTestAtCursor,

    #[strum(serialize = "flutter_debug_test_at_cursor")]
    #[strum(message = "Flutter: Debug Test at Cursor")]
    FlutterDebugTestAtCursor,

    #[strum(serialize = "flutter_run_test_file")]
    #[strum(message = "Run Tests for Current File")]
    FlutterRunTestFile,

    #[strum(serialize = "flutter_rerun_failed_tests")]
    #[strum(message = "Re-run Failed Tests")]
    FlutterRerunFailedTests,

    #[strum(serialize = "pub_add")]
    #[strum(message = "Flutter: Add Package")]
    PubAdd,
    #[strum(serialize = "flutter_new_project")]
    #[strum(message = "Flutter: New Project")]
    FlutterNewProject,
    #[strum(serialize = "android_studio_reference_layout")]
    #[strum(message = "Appearance: Apply Android Studio Reference Layout")]
    AndroidStudioReferenceLayout,
    #[strum(serialize = "flutter_open_devtools")]
    #[strum(message = "Flutter: Open DevTools")]
    FlutterOpenDevTools,
    #[strum(serialize = "flutter_devtools_memory")]
    #[strum(message = "Flutter: Profile Memory")]
    FlutterDevToolsMemory,
    #[strum(serialize = "flutter_devtools_network")]
    #[strum(message = "Flutter: Profile Network")]
    FlutterDevToolsNetwork,
}

#[derive(Clone, Debug)]
pub enum InternalCommand {
    GitAction {
        title: String,
        args: Vec<String>,
    },
    NewScaffold {
        base: PathBuf,
        template: crate::scaffold::Template,
    },
    ReloadConfig,
    ApplyCodeActionPreview {
        prepared: crate::code_action_preview::Prepared,
    },
    QuickFixAt {
        location: EditorLocation,
    },
    OpenFile {
        path: PathBuf,
    },
    OpenAndConfirmedFile {
        path: PathBuf,
    },
    OpenLibraryFile {
        path: PathBuf,
        read_only: bool,
    },
    OpenFileInNewTab {
        path: PathBuf,
    },
    MakeConfirmed,
    OpenFileChanges {
        path: PathBuf,
    },
    ExternalFileChangeConflict {
        path: PathBuf,
        deleted: bool,
    },
    ReloadFileExplorer,
    FinishRenamePath {
        current_path: PathBuf,
        new_path: PathBuf,
    },
    FinishNewNode {
        is_dir: bool,
        path: PathBuf,
    },
    FinishDuplicate {
        source: PathBuf,
        path: PathBuf,
    },
    GoToLocation {
        location: EditorLocation,
    },
    GoToTypeDefinition {
        editor_id: EditorId,
    },
    DebugJumpToLocation {
        location: EditorLocation,
    },
    JumpToLocation {
        location: EditorLocation,
    },
    PaletteReferences {
        references: Vec<EditorLocation>,
    },
    SaveJumpLocation {
        path: PathBuf,
        offset: usize,
        scroll_offset: Vec2,
    },
    Split {
        direction: SplitDirection,
        editor_tab_id: EditorTabId,
    },
    SplitAndMove {
        editor_tab_id: EditorTabId,
        index: usize,
        direction: SplitMoveDirection,
    },
    SplitMove {
        direction: SplitMoveDirection,
        editor_tab_id: EditorTabId,
    },
    SplitExchange {
        editor_tab_id: EditorTabId,
    },
    NewTerminal {
        profile: Option<TerminalProfile>,
    },
    SplitTerminal {
        term_id: TermId,
    },
    SplitTerminalPrevious {
        term_id: TermId,
    },
    SplitTerminalNext {
        term_id: TermId,
    },
    SplitTerminalExchange {
        term_id: TermId,
    },
    EditorTabClose {
        editor_tab_id: EditorTabId,
    },
    EditorTabChildClose {
        editor_tab_id: EditorTabId,
        child: EditorTabChild,
    },
    EditorTabCloseByKind {
        editor_tab_id: EditorTabId,
        child: EditorTabChild,
        kind: TabCloseKind,
    },
    RequestCodeActions {
        offset: usize,
        mouse_click: bool,
        kind: Option<String>,
    },
    ShowCodeActions {
        offset: usize,
        mouse_click: bool,
        plugin_id: PluginId,
        code_actions: im::Vector<CodeActionOrCommand>,
    },
    RunCodeAction {
        plugin_id: PluginId,
        action: CodeActionOrCommand,
    },
    ApplyWorkspaceEdit {
        edit: WorkspaceEdit,
    },
    RunAndDebug {
        mode: RunDebugMode,
        config: RunDebugConfig,
    },
    RunAndDebugSaved {
        mode: RunDebugMode,
        config: RunDebugConfig,
    },
    RunProjectTask {
        program: String,
        args: Vec<String>,
        name: String,
        cwd: Option<PathBuf>,
    },
    RequestSymbolRename {
        token: u64,
        preview: bool,
    },
    PreparedRename {
        path: PathBuf,
        revision: u64,
        offset: usize,
        response: Result<Option<lsp_types::PrepareRenameResponse>, String>,
    },
    Search {
        pattern: Option<String>,
    },
    FindEditorReceiveChar {
        s: String,
    },
    ReplaceEditorReceiveChar {
        s: String,
    },
    FindEditorCommand {
        command: SparrowCommand,
        count: Option<usize>,
        mods: Modifiers,
    },
    ReplaceEditorCommand {
        command: SparrowCommand,
        count: Option<usize>,
        mods: Modifiers,
    },
    FocusEditorTab {
        editor_tab_id: EditorTabId,
    },

    SetColorTheme {
        name: String,
        /// Whether to save the theme to the config file
        save: bool,
    },
    SetIconTheme {
        name: String,
        /// Whether to save the theme to the config file
        save: bool,
    },
    SetModal {
        modal: bool,
    },
    UpdateLogLevel {
        level: tracing_subscriber::filter::LevelFilter,
    },
    OpenWebUri {
        uri: String,
    },
    ShowAlert {
        title: String,
        msg: String,
        buttons: Vec<AlertButton>,
    },
    HideAlert,
    SaveScratchDoc {
        doc: Rc<Doc>,
    },
    SaveScratchDoc2 {
        doc: Rc<Doc>,
    },
    UpdateProxyStatus {
        status: ProxyStatus,
    },
    DapFrameScopes {
        dap_id: DapId,
        frame_id: usize,
    },
    OpenVoltView {
        volt_id: VoltID,
    },
    ResetBlinkCursor,
    OpenDiffFiles {
        left_path: PathBuf,
        right_path: PathBuf,
    },
    ExecuteProcess {
        program: String,
        arguments: Vec<String>,
    },
    ExpandCallHierarchy {
        item_id: ViewId,
    },
    FlutterRunTestAtCursor {
        term_id: TermId,
    },
    FlutterRunTest {
        path: PathBuf,
        name: String,
        debug: bool,
    },
    FlutterStartTests {
        targets: Vec<(PathBuf, String)>,
        debug: bool,
        exact: bool,
    },
    FlutterRerunTests {
        failed_only: bool,
    },
}

#[derive(Clone)]
pub enum WindowCommand {
    OpenPaths(Vec<sparrow_rpc::file::PathObject>),
    SetWorkspace {
        workspace: SparrowWorkspace,
    },
    CloseWorkspaceTab {
        index: Option<usize>,
    },
    NewWorkspaceTab {
        workspace: SparrowWorkspace,
        end: bool,
    },
    OpenProjectTab {
        workspace: SparrowWorkspace,
    },
    NextWorkspaceTab,
    PreviousWorkspaceTab,
    CloseWindow,
}
