use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use floem::{
    IntoView, View,
    ext_event::create_ext_action,
    reactive::{
        ReadSignal, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    views::{Decorators, VirtualVector, empty, label, stack, virtual_stack},
};
use lapce_xi_rope::Rope;
use sparrow_core::{language::SparrowLanguage, syntax::Syntax};

use super::kind::PanelKind;
use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    editor::location::{EditorLocation, EditorPosition},
    widgets::{IconButtonStyle, icon_button, selectable_row_style, sparrow_scroll},
    window_tab::WindowTabData,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct TodoEntry {
    path: PathBuf,
    offset: usize,
    line: usize,
    marker: &'static str,
    text: String,
}

struct TodoRows(Vec<TodoEntry>);

impl VirtualVector<TodoEntry> for TodoRows {
    fn total_len(&self) -> usize {
        self.0.len()
    }

    fn slice(
        &mut self,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = TodoEntry> {
        self.0[range].iter().cloned()
    }
}

pub fn todo_panel(window: Rc<WindowTabData>) -> impl View {
    let config = window.common.config;
    let root = window.workspace.path.clone();
    let rows = create_rw_signal(Vec::<TodoEntry>::new());
    let error = create_rw_signal(String::new());
    let scanning = create_rw_signal(false);
    let refresh = create_rw_signal(0_u64);
    let request = create_rw_signal(0_u64);
    let owner = window.scope;

    create_effect({
        let root = root.clone();
        move |_| {
            refresh.get();
            request.update(|request| *request += 1);
            let current_request = request.get_untracked();
            rows.set(Vec::new());
            error.set(String::new());
            scanning.set(true);

            let send = create_ext_action(owner, move |result| {
                if request.get_untracked() == current_request {
                    scanning.set(false);
                    match result {
                        Ok(found) => rows.set(found),
                        Err(message) => error.set(message),
                    }
                }
            });
            let root = root.clone();
            std::thread::spawn(move || {
                let result = root.map_or_else(
                    || Err("Open a project to find TODO items.".to_owned()),
                    |root| scan_project_todos(&root),
                );
                send(result);
            });
        }
    });

    let refresh_button = icon_button(
        || SparrowIcons::LOGCAT_REFRESH,
        || "Refresh TODO items",
        config,
        || IconButtonStyle::default(),
    )
    .on_click_stop(move |_| refresh.update(|value| *value += 1))
    .into_any();
    let header = super::chrome::header_with_actions(
        window.clone(),
        PanelKind::Todos,
        "TODO",
        empty(),
        Some(refresh_button),
    );

    let summary = label(move || {
        if scanning.get() {
            "Scanning project for TODO items…".to_owned()
        } else if !error.get().is_empty() {
            error.get()
        } else {
            let count = rows.with(Vec::len);
            format!("{count} TODO item{}", if count == 1 { "" } else { "s" })
        }
    })
    .style(move |s| {
        s.padding_horiz(10.0)
            .padding_vert(6.0)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            .font_size(12.0)
    });

    let root_for_rows = root;
    let row_window = window.clone();
    let list = sparrow_scroll(
        virtual_stack(
            move || TodoRows(rows.get()),
            |entry| (entry.path.clone(), entry.offset),
            move |entry| {
                todo_row(entry, root_for_rows.clone(), row_window.clone(), config)
            },
        )
        .item_size_fixed(|| 28.0)
        .style(|s| s.flex_col().min_width_full()),
    )
    .style(|s| s.width_full().flex_grow(1.0_f32).min_height(0.0));

    stack((header, summary, list))
        .style(|s| s.size_pct(100.0, 100.0).flex_col())
        .debug_name("TODO Tool Window")
}

fn todo_row(
    entry: TodoEntry,
    root: Option<PathBuf>,
    window: Rc<WindowTabData>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let path = root
        .as_deref()
        .and_then(|root| entry.path.strip_prefix(root).ok())
        .unwrap_or(&entry.path)
        .display()
        .to_string();
    let line = entry.line;
    let marker = entry.marker;
    let text = entry.text;
    let location = EditorLocation {
        path: entry.path,
        position: Some(EditorPosition::Offset(entry.offset)),
        scroll_offset: None,
        ignore_unconfirmed: false,
        same_editor_tab: false,
    };

    stack((
        label(move || marker).style(move |s| {
            s.color(config.get().color(SparrowColor::SPARROW_ICON_ACTIVE))
                .font_weight(floem::text::Weight(600))
        }),
        label(move || format!("{path}:{line}")).style(move |s| {
            s.max_width_pct(45.0)
                .text_ellipsis()
                .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
        }),
        label(move || text.clone()).style(|s| s.flex_grow(1.0_f32).text_ellipsis()),
    ))
    .on_click_stop(move |_| {
        window.main_split.jump_to_location(location.clone(), None);
    })
    .style(move |s| {
        selectable_row_style(
            s.height(28.0)
                .width_full()
                .padding_horiz(8.0)
                .items_center()
                .gap(8.0),
            &config.get(),
            false,
        )
    })
}

fn scan_project_todos(root: &Path) -> Result<Vec<TodoEntry>, String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    crate::project_search::walk(&root, &mut files)?;
    files.retain(|path| crate::dart::is_dart_path(path));
    files.sort();

    let mut todos = Vec::new();
    for path in files {
        if std::fs::metadata(&path)
            .map(|metadata| metadata.len() > 2_000_000)
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        if source.contains('\0') {
            continue;
        }
        todos.extend(todos_in_source(path, &source));
    }
    Ok(todos)
}

fn todos_in_source(path: PathBuf, source: &str) -> Vec<TodoEntry> {
    let mut syntax = Syntax::from_language(SparrowLanguage::Dart);
    syntax.parse(1, Rope::from(source), None);
    let positions = syntax.dart_todo_positions();
    let mut line_starts = vec![0];
    line_starts.extend(source.match_indices('\n').map(|(index, _)| index + 1));

    positions
        .into_iter()
        .map(|offset| {
            let line_index =
                line_starts.partition_point(|start| *start <= offset) - 1;
            let line_start = line_starts[line_index];
            let line_end = source[offset..]
                .find('\n')
                .map_or(source.len(), |index| offset + index);
            let marker = if source[offset..]
                .get(..4)
                .is_some_and(|marker| marker.eq_ignore_ascii_case("todo"))
            {
                "TODO"
            } else {
                "FIXME"
            };
            TodoEntry {
                path: path.clone(),
                offset,
                line: line_index + 1,
                marker,
                text: source[line_start..line_end].trim().to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_entries_keep_file_line_and_comment_text() {
        let source = "void main() {\n  // TODO: first task\n  final value = 'FIXME';\n  /* FIXME: second task */\n}";
        let entries = todos_in_source(PathBuf::from("lib/main.dart"), source);

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].line, 2);
        assert_eq!(entries[0].marker, "TODO");
        assert_eq!(entries[0].text, "// TODO: first task");
        assert_eq!(entries[1].line, 4);
        assert_eq!(entries[1].marker, "FIXME");
        assert_eq!(entries[1].text, "/* FIXME: second task */");
    }
}
