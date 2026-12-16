//! Settings categories and ownership of persisted Sparrow options.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Page {
    Overview,
    Appearance,
    Menus,
    System,
    Profiles,
    Project,
    Files,
    Keymap,
    Editor,
    Editing,
    Formatting,
    Font,
    Tabs,
    Completion,
    InlayHints,
    Diagnostics,
    Plugins,
    VersionControl,
    Git,
    AiCommit,
    Run,
    RunConfigurations,
    Debugger,
    Languages,
    Dart,
    Flutter,
    Tools,
    Ai,
    ActionsOnSave,
    Devices,
    Logcat,
    Terminal,
}

use Page::*;

use std::collections::BTreeSet;

pub(super) const PAGES: &[(Page, &str, &str, Option<Page>)] = &[
    (
        Overview,
        "appearance-and-behavior",
        "Appearance & Behavior",
        None,
    ),
    (Appearance, "appearance", "Appearance", Some(Overview)),
    (Menus, "menus", "Menus and Toolbars", Some(Overview)),
    (System, "system", "System Settings", Some(Overview)),
    (Profiles, "profiles", "Settings Profiles", Some(System)),
    (Project, "project", "Project", Some(System)),
    (Files, "files", "Files", Some(System)),
    (Keymap, "keymap", "Keymap", None),
    (Editor, "editor", "Editor", None),
    (Editing, "editing", "Code Editing", Some(Editor)),
    (Formatting, "formatting", "Code Formatting", Some(Editor)),
    (Font, "font", "Font and Line Height", Some(Editor)),
    (Tabs, "editor-tabs", "Tabs and Breadcrumbs", Some(Editor)),
    (Completion, "completion", "Code Completion", Some(Editor)),
    (InlayHints, "inlay-hints", "Inlay Hints", Some(Editor)),
    (Diagnostics, "diagnostics", "Diagnostics", Some(Editor)),
    (Plugins, "themes", "Plugins and Themes", None),
    (VersionControl, "version-control", "Version Control", None),
    (Git, "git", "Git", Some(VersionControl)),
    (Run, "run", "Build, Execution, Deployment", None),
    (
        RunConfigurations,
        "run-configurations",
        "Run Configurations",
        Some(Run),
    ),
    (Debugger, "debugger", "Debugger", Some(Run)),
    (Languages, "languages", "Languages & Frameworks", None),
    (Dart, "dart", "Dart", Some(Languages)),
    (Flutter, "flutter", "Flutter", Some(Languages)),
    (Tools, "tools", "Tools", None),
    (Ai, "ai", "AI", Some(Tools)),
    (AiCommit, "ai-commit", "AI Commit Messages", Some(Ai)),
    (
        ActionsOnSave,
        "actions-on-save",
        "Actions on Save",
        Some(Tools),
    ),
    (Devices, "devices", "Android Devices", Some(Tools)),
    (Logcat, "logcat", "Logcat", Some(Tools)),
    (Terminal, "terminal", "Terminal", Some(Tools)),
];

impl Page {
    fn spec(self) -> &'static (Page, &'static str, &'static str, Option<Page>) {
        PAGES.iter().find(|(page, ..)| *page == self).unwrap()
    }

    pub(super) fn title(self) -> &'static str {
        self.spec().2
    }
    pub(super) fn id(self) -> &'static str {
        self.spec().1
    }
    pub(super) fn parent(self) -> Option<Page> {
        self.spec().3
    }

    pub(super) fn ancestors(self) -> impl Iterator<Item = Page> {
        std::iter::successors(self.parent(), |page| page.parent())
    }

    pub(super) fn children(self) -> impl Iterator<Item = Page> {
        PAGES.iter().filter_map(move |&(child, _, _, parent)| {
            (parent == Some(self)).then_some(child)
        })
    }

    pub(super) fn search_terms(self) -> &'static str {
        match self {
            Menus => "menus and toolbars quick actions",
            Formatting => "dart code formatter page width line length wrap column",
            Keymap => "keymap keyboard shortcuts key bindings",
            VersionControl => "version control git accounts credentials tokens",
            AiCommit => {
                "ai commit messages ollama gemini openrouter pkce oauth compatible cloud API key commit subject model providers review selected changes"
            }
            Git => "git commit history repository",
            RunConfigurations => "run debug launch configurations",
            Devices => "android devices device manager running devices",
            Logcat => "logcat android device logs",
            _ => self.title(),
        }
    }

    pub(super) fn is_project_page(self) -> bool {
        matches!(
            self,
            Project | RunConfigurations | Debugger | Dart | Flutter
        )
    }

    pub(super) fn summary(self) -> Option<&'static str> {
        match self {
            Overview => {
                Some("Configure the workbench, its menus, and project behavior.")
            }
            System => {
                Some("Configure project browsing and how Sparrow saves files.")
            }
            Profiles => Some(
                "Back up, restore, and switch between IDE-level settings profiles.",
            ),
            Editor => {
                Some("Configure editing, typography, completion, and diagnostics.")
            }
            Formatting => {
                Some("Configure Dart formatter line length and formatting behavior.")
            }
            VersionControl => Some(
                "Manage remote accounts, configure the diff editor, and open repository tools.",
            ),
            AiCommit => Some(
                "Configure local Ollama or a cloud provider for commit messages and change reviews.",
            ),
            Run => Some("Set up launch configurations and debugger behavior."),
            Languages => {
                Some("Configure the Dart and Flutter SDKs used by this workspace.")
            }
            Tools => Some(
                "Configure save actions and the terminal, or open Android tools.",
            ),
            _ => None,
        }
    }
}

/// Each setting has one owner, independent of which scope is being edited.
pub(super) fn owner(kind: &str, field: &str) -> Page {
    match (kind, field) {
        ("ai-commit", _) => AiCommit,
        ("core", "dart-sdk-path") => Dart,
        ("core", "flutter-sdk-path") => Flutter,
        ("core", "color-theme" | "icon-theme" | "custom-titlebar") => Appearance,
        ("core", "file-explorer-double-click" | "always-select-opened-file") => {
            Project
        }
        ("core", "modal") => Editing,
        ("core", _) => System,
        ("ui", "quick-actions") => Menus,
        ("ui", "tab-min-width" | "tab-close-button" | "tab-separator-height") => {
            Tabs
        }
        ("ui", "open-editors-visible") => Project,
        ("ui", _) => Appearance,
        ("editor", "double-click" | "files-exclude") => Project,
        ("editor", "autosave-interval" | "normalize-line-endings") => Files,
        ("editor", "format-on-save" | "format-on-autosave") => ActionsOnSave,
        ("editor", "wrap-column") => Formatting,
        ("editor", "diff-context-lines") => Git,
        (
            "editor",
            "font-family" | "font-size" | "line-height" | "code-glance-font-size",
        ) => Font,
        ("editor", "show-tab" | "show-bread-crumbs") => Tabs,
        ("editor", field) if field.contains("inlay-hint") => InlayHints,
        ("editor", field) if field.contains("completion") => Completion,
        ("editor", field)
            if field.contains("error-lens")
                || field == "only-render-error-styling" =>
        {
            Diagnostics
        }
        ("editor", _) => Editing,
        ("terminal", _) => Terminal,
        ("debugger", _) => Debugger,
        _ => Plugins,
    }
}

pub(super) fn project_override_pages(contents: &str) -> BTreeSet<Page> {
    let Ok(settings) = contents.parse::<toml::Value>() else {
        return BTreeSet::new();
    };
    let mut pages = BTreeSet::new();
    for kind in ["core", "ai-commit", "editor", "ui", "terminal"] {
        if let Some(fields) = settings.get(kind).and_then(toml::Value::as_table) {
            pages.extend(fields.keys().map(|field| owner(kind, field)));
        }
    }
    if settings
        .get("plugins")
        .and_then(toml::Value::as_table)
        .is_some_and(|plugins| !plugins.is_empty())
    {
        pages.insert(Plugins);
    }
    pages
}

pub(super) fn is_project_scoped(
    page: Page,
    project_override_pages: &BTreeSet<Page>,
) -> bool {
    page.is_project_page() || project_override_pages.contains(&page)
}

pub(super) fn section(page: Page, field: &str) -> &'static str {
    match page {
        Formatting => "Dart Formatter",
        Appearance => match field {
            "color-theme" | "icon-theme" => "Themes",
            "scale" | "font-family" | "font-size" | "icon-size" | "scroll-width" => {
                "Scale and Typography"
            }
            "hover-font-family"
            | "hover-font-size"
            | "trim-search-results-whitespace"
            | "palette-width" => "Search and Popups",
            _ => "Workbench",
        },
        Editing => match field {
            "smart-tab" | "tab-width" | "atomic-soft-tabs" | "show-indent-guide" => {
                "Indentation"
            }
            "modal"
            | "modal-mode-relative-line-numbers"
            | "multicursor-case-sensitive"
            | "multicursor-whole-words" => "Editing Behavior",
            _ => "Display",
        },
        Terminal if field.starts_with("font-") || field == "line-height" => {
            "Typography"
        }
        Terminal => "Profiles",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Appearance, Dart, Debugger, Flutter, Font, Formatting, Languages, Plugins,
        Project, Run, RunConfigurations, is_project_scoped, owner,
        project_override_pages, section,
    };
    use crate::config::ui::UIConfig;
    use std::collections::BTreeSet;

    #[test]
    fn follow_opened_file_is_an_opt_in_project_setting() {
        use crate::config::core::CoreConfig;
        assert_eq!(owner("core", "always-select-opened-file"), Project);
        assert!(!CoreConfig::default().always_select_opened_file);
    }

    #[test]
    fn reduce_motion_setting_is_exposed_under_appearance_workbench() {
        let field_index = UIConfig::FIELDS
            .iter()
            .position(|field| *field == "reduce_motion")
            .expect("reduce_motion should be included in the settings catalog");

        assert_eq!(owner("ui", "reduce-motion"), Appearance);
        assert_eq!(section(Appearance, "reduce-motion"), "Workbench");
        assert!(UIConfig::DESCS[field_index].contains("startup splash"));
    }

    #[test]
    fn dart_formatter_width_is_owned_by_the_formatting_page() {
        assert_eq!(owner("editor", "wrap-column"), Formatting);
        assert_eq!(section(Formatting, "wrap-column"), "Dart Formatter");
    }

    #[test]
    fn project_pages_follow_owned_configuration_and_existing_overrides() {
        let project_overrides = project_override_pages(
            "[editor]\nfont-size = 13\n[plugins.example]\nenabled = true\n",
        );
        assert!(is_project_scoped(Font, &project_overrides));
        assert!(is_project_scoped(Plugins, &project_overrides));
        assert!(is_project_scoped(Project, &BTreeSet::new()));
        assert!(is_project_scoped(Dart, &BTreeSet::new()));
        assert!(is_project_scoped(Flutter, &BTreeSet::new()));
        assert!(is_project_scoped(Debugger, &BTreeSet::new()));
        assert!(is_project_scoped(RunConfigurations, &BTreeSet::new()));
        assert!(!is_project_scoped(Run, &BTreeSet::new()));
        assert!(!is_project_scoped(Languages, &BTreeSet::new()));
        assert!(!is_project_scoped(Appearance, &project_overrides));
    }

    #[test]
    fn malformed_project_settings_do_not_mark_pages_project_scoped() {
        assert!(project_override_pages("[editor\nfont-size = 13").is_empty());
    }
}
