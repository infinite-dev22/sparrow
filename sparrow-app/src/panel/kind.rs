use serde::{Deserialize, Serialize};
use strum_macros::EnumIter;

use super::{data::PanelOrder, position::PanelPosition};
use crate::config::icon::SparrowIcons;

#[derive(
    Clone, Copy, PartialEq, Serialize, Deserialize, Hash, Eq, Debug, EnumIter,
)]
pub enum PanelKind {
    Terminal,
    Notifications,
    PullRequests,
    RunningDevices,
    MobilePreview,
    Problems,
    Todos,
    Logcat,
    GitHistory,
    FileExplorer,
    ResourceManager,
    SourceControl,
    Plugin,
    Search,
    Problem,
    Debug,
    CallHierarchy,
    TypeHierarchy,
    DocumentSymbol,
    References,
    Implementation,
    WidgetTree,
    DartOutline,
    FlutterInspector,
    FlutterRun,
    FlutterTest,
    DeviceManager,
    FlutterPerformance,
}

impl PanelKind {
    /// Saved layouts and old commands may still refer to the legacy symbol outline.
    pub fn canonical(self) -> Self {
        match self {
            Self::DocumentSymbol => Self::DartOutline,
            other => other,
        }
    }

    pub fn title(self) -> &'static str {
        match self.canonical() {
            Self::FileExplorer => "Project",
            Self::ResourceManager => "Resource Manager",
            Self::SourceControl => "Commit",
            Self::Plugin => "Themes",
            Self::Search => "Find",
            Self::Problem => "Dart Analysis",
            Self::Problems => "Problems",
            Self::Todos => "TODO",
            Self::Logcat => "Logcat",
            Self::GitHistory => "Git",
            Self::Terminal => "Terminal",
            Self::Debug => "Debug",
            Self::Notifications => "Notifications",
            Self::PullRequests => "Pull Requests",
            Self::RunningDevices => "Running Devices",
            Self::MobilePreview => "Flutter Preview",
            Self::CallHierarchy => "Call Hierarchy",
            Self::TypeHierarchy => "Type Hierarchy",
            Self::References => "Find Usages",
            Self::Implementation => "Implementations",
            Self::DartOutline | Self::DocumentSymbol => "Structure",
            Self::WidgetTree => "Flutter Outline",
            Self::FlutterInspector => "Flutter Inspector",
            Self::FlutterRun => "Run",
            Self::FlutterTest => "Tests",
            Self::DeviceManager => "Device Manager",
            Self::FlutterPerformance => "Flutter Performance",
        }
    }

    /// Auxiliary tools stay in More Tool Windows until opened.
    pub fn pinned(self) -> bool {
        !matches!(
            self.canonical(),
            Self::Plugin
                | Self::Search
                | Self::CallHierarchy
                | Self::TypeHierarchy
                | Self::References
                | Self::Implementation
                | Self::FlutterTest
        )
    }

    pub fn svg_name(&self) -> &'static str {
        match self.canonical() {
            PanelKind::Notifications => "notifications",
            PanelKind::PullRequests => "pull_requests",
            PanelKind::RunningDevices => "running_devices",
            PanelKind::MobilePreview => SparrowIcons::WIDGET_LAYOUT,
            PanelKind::Problems => SparrowIcons::ERROR,
            PanelKind::Todos => SparrowIcons::CHECK,
            PanelKind::Logcat => "logcat",
            PanelKind::GitHistory => SparrowIcons::SCM,
            PanelKind::Terminal => SparrowIcons::TERMINAL,
            PanelKind::FileExplorer => SparrowIcons::FILE_EXPLORER,
            PanelKind::ResourceManager => "resource_manager",
            PanelKind::SourceControl => "commit",
            PanelKind::Plugin => SparrowIcons::SETTINGS,
            PanelKind::Search => SparrowIcons::SEARCH,
            PanelKind::Problem => "dart_analysis",
            PanelKind::Debug => SparrowIcons::DEBUG,
            PanelKind::CallHierarchy | PanelKind::TypeHierarchy => {
                SparrowIcons::TYPE_HIERARCHY
            }
            PanelKind::References => SparrowIcons::REFERENCES,
            PanelKind::Implementation => SparrowIcons::IMPLEMENTATION,
            PanelKind::DartOutline | PanelKind::DocumentSymbol => "structure",
            PanelKind::WidgetTree => SparrowIcons::FLUTTER_OUTLINE,
            PanelKind::FlutterInspector => SparrowIcons::FLUTTER_INSPECTOR,
            PanelKind::FlutterRun => SparrowIcons::FLUTTER_RUN,
            PanelKind::FlutterTest => SparrowIcons::START,
            PanelKind::DeviceManager => SparrowIcons::DEVICE_MANAGER,
            PanelKind::FlutterPerformance => SparrowIcons::FLUTTER_PERFORMANCE,
        }
    }

    pub fn position(&self, order: &PanelOrder) -> Option<(usize, PanelPosition)> {
        for (pos, panels) in order.iter() {
            let index = panels.iter().position(|k| *k == self.canonical());
            if let Some(index) = index {
                return Some((index, *pos));
            }
        }
        None
    }

    pub fn default_position(&self) -> PanelPosition {
        match self.canonical() {
            PanelKind::Problems
            | PanelKind::Todos
            | PanelKind::Logcat
            | PanelKind::GitHistory => PanelPosition::BottomLeft,
            PanelKind::Notifications
            | PanelKind::RunningDevices
            | PanelKind::MobilePreview => PanelPosition::RightTop,
            PanelKind::PullRequests => PanelPosition::LeftTop,
            PanelKind::Terminal => PanelPosition::BottomLeft,
            PanelKind::FileExplorer | PanelKind::ResourceManager => {
                PanelPosition::LeftTop
            }
            PanelKind::SourceControl => PanelPosition::LeftTop,
            PanelKind::Plugin => PanelPosition::LeftTop,
            PanelKind::Search => PanelPosition::BottomLeft,
            PanelKind::Problem => PanelPosition::BottomLeft,
            PanelKind::Debug => PanelPosition::BottomLeft,
            PanelKind::CallHierarchy | PanelKind::TypeHierarchy => {
                PanelPosition::BottomLeft
            }
            PanelKind::References => PanelPosition::BottomLeft,
            PanelKind::Implementation => PanelPosition::BottomLeft,
            PanelKind::WidgetTree => PanelPosition::RightTop,
            PanelKind::DartOutline | PanelKind::DocumentSymbol => {
                PanelPosition::LeftBottom
            }
            PanelKind::FlutterInspector => PanelPosition::RightTop,
            PanelKind::FlutterRun => PanelPosition::BottomLeft,
            PanelKind::FlutterTest => PanelPosition::BottomLeft,
            PanelKind::DeviceManager => PanelPosition::RightTop,
            PanelKind::FlutterPerformance => PanelPosition::RightTop,
        }
    }
}
