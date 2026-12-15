//! Debugger breakpoint list and gutter navigation.

use std::{path::PathBuf, rc::Rc};

use floem::{
    IntoView, View,
    event::EventListener,
    reactive::{
        SignalGet, SignalUpdate, SignalWith, create_effect, create_rw_signal,
    },
    views::{Decorators, container, dyn_container, dyn_stack, label, stack, text},
};

use crate::widgets::sparrow_scroll;
use crate::{
    command::InternalCommand,
    config::{color::SparrowColor, icon::SparrowIcons},
    editor::location::{EditorLocation, EditorPosition},
    widgets::clickable_icon,
    widgets::text_input::TextInputBuilder,
    window_tab::WindowTabData,
};

#[derive(Clone, Copy)]
enum BreakpointOption {
    Condition,
    HitCondition,
    LogMessage,
}

fn breakpoint_option_input(
    window: Rc<WindowTabData>,
    path: PathBuf,
    line: usize,
    label: &'static str,
    value: Option<String>,
    option: BreakpointOption,
) -> impl View {
    let editor = window
        .main_split
        .editors
        .make_local(window.scope, window.common.clone());
    let editor_id = editor.id();
    let editors = window.main_split.editors;
    let doc = editor.doc_signal();
    let breakpoints = window.terminal.debug.breakpoints;
    create_effect(move |_| {
        let value = doc.get().buffer.with(|buffer| buffer.to_string());
        let value = (!value.is_empty()).then_some(value);
        breakpoints.update(|all| {
            if let Some(breakpoint) =
                all.get_mut(&path).and_then(|items| items.get_mut(&line))
            {
                match option {
                    BreakpointOption::Condition => breakpoint.condition = value,
                    BreakpointOption::HitCondition => {
                        breakpoint.hit_condition = value
                    }
                    BreakpointOption::LogMessage => breakpoint.log_message = value,
                }
            }
        });
    });
    let config = window.common.config;
    stack((
        text(label).style(move |s| {
            s.font_size(11.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
        }),
        container(
            TextInputBuilder::new()
                .value(value.unwrap_or_default())
                .build_editor(editor)
                .on_cleanup(move || {
                    editors.remove(editor_id);
                })
                .style(|s| s.width_pct(100.0)),
        )
        .style(move |s| {
            s.height(26.0)
                .width_pct(100.0)
                .padding_horiz(5.0)
                .items_center()
                .border(1.0)
                .border_radius(4.0)
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
                .background(config.get().color(SparrowColor::EDITOR_BACKGROUND))
        }),
    ))
    .style(|s| {
        s.flex_col()
            .width_pct(100.0)
            .padding_horiz(10.0)
            .padding_vert(3.0)
    })
}

pub(in crate::panel) fn breakpoints_view(
    window_tab_data: Rc<WindowTabData>,
) -> impl View {
    let breakpoints = window_tab_data.terminal.debug.breakpoints;
    let config = window_tab_data.common.config;
    let workspace = window_tab_data.common.workspace.clone();
    let available_width = create_rw_signal(0.0);
    let internal_command = window_tab_data.common.internal_command;
    container(
        sparrow_scroll(
            dyn_stack(
                move || {
                    breakpoints
                        .get()
                        .into_iter()
                        .flat_map(|(path, breakpoints)| {
                            breakpoints.into_values().map(move |b| (path.clone(), b))
                        })
                },
                move |(path, breakpoint)| {
                    (path.clone(), breakpoint.line, breakpoint.active)
                },
                move |(path, breakpoint)| {
                    let line = breakpoint.line;
                    let full_path = path.clone();
                    let full_path_for_jump = path.clone();
                    let full_path_for_close = path.clone();
                    let path = if let Some(workspace_path) = workspace.path.as_ref()
                    {
                        path.strip_prefix(workspace_path)
                            .unwrap_or(&full_path)
                            .to_path_buf()
                    } else {
                        path
                    };

                    let file_name =
                        path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    let folder =
                        path.parent().and_then(|s| s.to_str()).unwrap_or("");
                    let folder_empty = folder.is_empty();
                    let editing = create_rw_signal(false);
                    let option_window = window_tab_data.clone();
                    let option_path = full_path.clone();
                    let condition = breakpoint.condition.clone();
                    let hit_condition = breakpoint.hit_condition.clone();
                    let log_message = breakpoint.log_message.clone();

                    let row = stack((
                        clickable_icon(
                            move || SparrowIcons::CLOSE,
                            move || {
                                breakpoints.update(|breakpoints| {
                                    if let Some(breakpoints) =
                                        breakpoints.get_mut(&full_path_for_close)
                                    {
                                        breakpoints.remove(&line);
                                    }
                                });
                            },
                            || false,
                            || false,
                            || "Remove",
                            config,
                        )
                        .on_event_stop(EventListener::PointerDown, |_| {}),
                        crate::widgets::M3Checkbox::new(move || breakpoint.active)
                            .config(config)
                            .colors(move || crate::widgets::m3_from_config(config))
                            .on_change(move |active| {
                                breakpoints.update(|breakpoints| {
                                    if let Some(breakpoints) =
                                        breakpoints.get_mut(&full_path)
                                        && let Some(breakpoint) =
                                            breakpoints.get_mut(&line)
                                    {
                                        breakpoint.active = active;
                                    }
                                });
                            })
                            .into_view()
                            .style(|s| s.margin_right(6.0)),
                        text(format!("{file_name}:{}", breakpoint.line + 1)).style(
                            move |s| {
                                let size = config.get().ui.icon_size() as f32;
                                s.text_ellipsis().max_width(
                                    available_width.get() as f32
                                        - 20.0
                                        - size
                                        - 6.0
                                        - size
                                        - 8.0,
                                )
                            },
                        ),
                        text(folder).style(move |s| {
                            s.text_ellipsis()
                                .flex_grow(1.0f32)
                                .flex_basis(0.0)
                                .color(config.get().color(SparrowColor::EDITOR_DIM))
                                .min_width(0.0)
                                .margin_left(6.0)
                                .apply_if(folder_empty, |s| s.hide())
                        }),
                        label(move || {
                            if editing.get() { "Done" } else { "Edit…" }.to_string()
                        })
                        .on_click_stop(move |_| {
                            editing.update(|value| *value = !*value)
                        })
                        .style(move |s| {
                            s.padding_horiz(8.0)
                                .color(config.get().color(SparrowColor::EDITOR_LINK))
                                .cursor(floem::style::CursorStyle::Pointer)
                        }),
                    ))
                    .style(move |s| {
                        s.items_center().padding_horiz(10.0).width_pct(100.0).hover(
                            |s| {
                                s.background(
                                    config.get().color(
                                        SparrowColor::PANEL_HOVERED_BACKGROUND,
                                    ),
                                )
                            },
                        )
                    })
                    .on_click_stop(move |_| {
                        internal_command.send(
                            InternalCommand::DebugJumpToLocation {
                                location: EditorLocation {
                                    path: full_path_for_jump.clone(),
                                    position: Some(EditorPosition::Line(line)),
                                    scroll_offset: None,
                                    ignore_unconfirmed: false,
                                    same_editor_tab: false,
                                },
                            },
                        );
                    });
                    stack((
                        row,
                        dyn_container(
                            move || editing.get(),
                            move |show| {
                                if show {
                                    stack((
                                        breakpoint_option_input(
                                            option_window.clone(),
                                            option_path.clone(),
                                            line,
                                            "Condition",
                                            condition.clone(),
                                            BreakpointOption::Condition,
                                        ),
                                        breakpoint_option_input(
                                            option_window.clone(),
                                            option_path.clone(),
                                            line,
                                            "Hit condition",
                                            hit_condition.clone(),
                                            BreakpointOption::HitCondition,
                                        ),
                                        breakpoint_option_input(
                                            option_window.clone(),
                                            option_path.clone(),
                                            line,
                                            "Log message",
                                            log_message.clone(),
                                            BreakpointOption::LogMessage,
                                        ),
                                    ))
                                    .style(|s| s.flex_col().width_pct(100.0))
                                    .into_any()
                                } else {
                                    floem::views::empty().into_any()
                                }
                            },
                        ),
                    ))
                    .style(|s| s.flex_col().width_pct(100.0))
                },
            )
            .style(|s| s.flex_col().line_height(1.6).width_pct(100.0)),
        )
        .on_resize(move |rect| {
            let width = rect.width();
            if available_width.get_untracked() != width {
                available_width.set(width);
            }
        })
        .style(|s| s.absolute().size_pct(100.0, 100.0)),
    )
    .style(|s| s.size_pct(100.0, 100.0))
}
