pub mod call_hierarchy_view;
pub mod dart_outline;
pub mod data;
mod debug_console;
mod debug_inspector;
mod debug_session;
pub mod debug_view;
pub mod device_manager_view;
pub mod flutter_inspector;
pub mod flutter_performance_view;
pub mod flutter_run_view;
pub mod flutter_test_view;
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
pub mod todo_view;
pub(crate) mod tree_row;
pub(crate) mod type_hierarchy_view;
pub mod view;
pub mod widget_tree;

pub mod chrome;
pub mod dart_analysis_view;
#[cfg(outline_lcd)]
mod outline_text;

mod logcat;
pub mod reference_tools;

pub mod workflow_tools;

pub mod problems_view;

pub mod resource_manager;
mod resource_rename;

pub mod git_history;

pub mod mobile_preview;
