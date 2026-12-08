pub mod call_hierarchy_view;
pub mod data;
pub mod debug_view;
mod debug_session;
mod debug_inspector;
mod debug_console;
pub mod global_search_view;
pub mod implementation_view;
pub mod kind;
pub mod plugin_view;
pub mod position;
pub mod problem_view;
pub mod references_view;
pub mod source_control_view;
pub mod style;
pub mod terminal_view;
pub mod view;
pub mod widget_tree;
pub mod dart_outline;
pub mod flutter_inspector;
pub mod flutter_run_view;
pub mod device_manager_view;
pub mod flutter_performance_view;
pub mod flutter_test_view;

pub mod chrome;
#[cfg(outline_lcd)]
mod outline_text;
pub mod dart_analysis_view;

pub mod reference_tools;
mod logcat;

pub mod workflow_tools;

pub mod problems_view;

pub mod resource_manager;
mod resource_rename;

pub mod git_history;

pub mod mobile_preview;
