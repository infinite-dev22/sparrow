pub mod analyzer;
pub mod assists;
pub mod bootstrap;
pub mod closing_labels;
mod copy_reference;
pub mod daemon;
pub mod hot_reload;
mod implement_members;
pub mod lsp;
pub(crate) mod override_completion;
pub mod regex;
pub mod sdk;
pub mod semantic_tokens;
pub mod signature_help;
pub mod swatches;
mod test_creation;
pub(crate) mod test_navigation;
pub mod test_runner;
pub mod test_service;
mod test_template;
pub(crate) mod type_hierarchy;
pub mod vm_service;
pub mod widget_guides;
pub mod widget_lsp;

pub use assists::{WidgetAssistTarget, generate_flutter_code_actions};
pub use bootstrap::{
    ProjectType, bootstrap_workspace, classify_project, is_dart_or_flutter_project,
    is_flutter_project, is_package_resolution_needed, run_pub_get,
};
pub use closing_labels::{ClosingLabel, extract_closing_labels_from_source};
pub use daemon::{DaemonCommand, DaemonNotification, FlutterDaemonService};
pub use hot_reload::{FlutterHotReloadData, FlutterRunState};
pub use lsp::{DartLspService, Notification as DartNotification};
pub use regex::{ClassInfo, DartAnalysis, analyze_dart_file};
pub use sdk::{
    DartSdk, FlutterSdk, find_dart_binary, find_dart_sdk, find_flutter_binary,
    find_flutter_sdk, is_dart_available, is_flutter_available,
};
pub use signature_help::{SignatureHelpData, SignatureStatus};
pub use swatches::{ColorSwatch, IconSwatch, extract_swatches};
pub use vm_service::{
    FlutterInspectorData, InspectorNode, InspectorState,
    Notification as VmServiceNotification,
};
pub use widget_guides::{WidgetGuide, extract_widget_guides};

pub(crate) fn is_dart_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("dart"))
        .unwrap_or(false)
}

pub(crate) fn is_identifier_continue(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '$')
}

pub mod assets;
pub mod project_wizard;

pub mod devtools;
pub(crate) mod performance;

pub mod run_config;
pub mod run_config_view;

pub mod library_access;

pub(crate) mod widget_snippets;
