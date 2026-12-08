//! Dart formatting dialog and scope chooser.

use crate::{
    config::color::SparrowColor,
    widgets::{ButtonKind, action_group},
    window_tab::WindowTabData,
};
use floem::{
    View,
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    reactive::{SignalGet, SignalUpdate},
    views::{Decorators, container, empty, label, stack},
};
use std::rc::Rc;

fn scope_option(
    text: impl Fn() -> String + 'static,
    selected: bool,
    enabled: bool,
    config: floem::reactive::ReadSignal<
        std::sync::Arc<crate::config::SparrowConfig>,
    >,
    on_select: impl Fn() + 'static,
) -> impl View {
    let activate = Rc::new(on_select);
    let dot = empty().style(move |s| {
        s.size(8.0, 8.0)
            .border_radius(4.0)
            .background(
                config
                    .get()
                    .color(SparrowColor::SPARROW_BUTTON_PRIMARY_BACKGROUND),
            )
            .apply_if(!selected, |s| s.hide())
    });
    let indicator = container(dot).style(move |s| {
        s.size(16.0, 16.0)
            .items_center()
            .justify_center()
            .border(1.0)
            .border_radius(8.0)
            .border_color(config.get().color(if enabled {
                SparrowColor::EDITOR_DIM
            } else {
                SparrowColor::SPARROW_BORDER
            }))
    });
    let text = label(text).style(move |s| {
        s.font_size(12.0).color(config.get().color(if enabled {
            SparrowColor::EDITOR_FOREGROUND
        } else {
            SparrowColor::EDITOR_DIM
        }))
    });
    let clicked = activate.clone();
    let keyed = activate;
    stack((indicator, text))
        .on_click_stop(move |_| {
            if enabled {
                clicked();
            }
        })
        .on_event(EventListener::KeyDown, move |event| {
            if let Event::KeyDown(key) = event
                && enabled
                && key.modifiers.is_empty()
                && matches!(
                    key.key.logical_key,
                    Key::Named(NamedKey::Enter | NamedKey::Space)
                )
            {
                keyed();
                return EventPropagation::Stop;
            }
            EventPropagation::Continue
        })
        .style(move |s| {
            s.height(29.0)
                .items_center()
                .gap(8.0)
                .padding_horiz(1.0)
                .cursor(if enabled {
                    floem::style::CursorStyle::Pointer
                } else {
                    floem::style::CursorStyle::Default
                })
        })
}

pub fn view(window: Rc<WindowTabData>) -> impl View {
    let state = window.formatting.clone();
    let active = state.active;
    crate::widgets::modal_focus::restore_workbench_on_close(
        active,
        window.common.clone(),
    );
    let busy = state.busy;
    let target = state.target;
    let message = state.message;
    let optimize_imports = state.optimize_imports;
    let code_cleanup = state.code_cleanup;
    let config = window.common.config;
    let focus = crate::widgets::modal_focus::ModalFocus::default();
    let initial_focus = focus.clone();
    floem::reactive::create_effect(move |_| {
        if active.get() {
            let focus = initial_focus.clone();
            floem::action::exec_after(
                std::time::Duration::from_millis(30),
                move |_| focus.focus_first(),
            );
        }
    });
    let submit_state = state.clone();
    let submit_window = window.clone();
    focus.set_submit(move || submit_state.run(submit_window.clone()));

    let scope_heading = stack((
        label(|| "Scope").style(move |s| {
            s.font_size(11.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
        }),
        empty().style(move |s| {
            s.flex_grow(1.0_f32)
                .height(1.0)
                .background(config.get().color(SparrowColor::SPARROW_BORDER))
        }),
    ))
    .style(|s| s.items_center().gap(8.0));

    let vcs_scope = focus.control_if(
        scope_option(
            || "Only changes uncommitted to VCS".into(),
            false,
            false,
            config,
            || {},
        ),
        || false,
    );
    let selected_text_scope = focus.control_if(
        scope_option(|| "Selected text".into(), false, false, config, || {}),
        || false,
    );
    let whole_scope = focus.control(scope_option(
        move || {
            if target.get().is_dir() {
                "All Dart files in this scope".into()
            } else {
                "Whole file".into()
            }
        },
        true,
        true,
        config,
        || {},
    ));
    let scope_options =
        stack((vcs_scope, selected_text_scope, whole_scope)).style(|s| s.flex_col());

    let options_heading = stack((
        label(|| "Options").style(move |s| {
            s.font_size(11.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
        }),
        empty().style(move |s| {
            s.flex_grow(1.0_f32)
                .height(1.0)
                .background(config.get().color(SparrowColor::SPARROW_BORDER))
        }),
    ))
    .style(|s| s.items_center().gap(8.0));

    let run_state = state.clone();
    let run_window = window.clone();
    let run_button = focus.control(
        crate::widgets::M3Button::new(|| "Run")
            .kind(ButtonKind::Primary)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
            .on_click_stop(move |_| run_state.run(run_window.clone()))
            .disabled(move || busy.get()),
    );
    let cancel_button = focus.control(
        crate::widgets::M3Button::new(|| "Cancel")
            .kind(ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
            .on_click_stop(move |_| active.set(false))
            .disabled(move || busy.get()),
    );
    let help = crate::widgets::tooltip_label(
        config,
        container(label(|| "?")).style(move |s| {
            s.size(23.0, 23.0)
                .items_center()
                .justify_center()
                .border(1.0)
                .border_radius(12.0)
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
                .color(config.get().color(SparrowColor::EDITOR_DIM))
        }),
        || "Formats the whole file using the Dart analyzer. The disabled scopes are not supported yet.",
    );

    let title = move || {
        let path = target.get();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled");
        if path.is_dir() {
            format!("Reformat Scope: {name}")
        } else {
            format!("Reformat File: {name}")
        }
    };
    let close = focus.control_if(
        label(|| "×")
            .on_click_stop(move |_| active.set(false))
            .style(move |s| {
                s.size(22.0, 24.0)
                    .items_center()
                    .justify_center()
                    .font_size(18.0)
                    .color(config.get().color(SparrowColor::EDITOR_FOREGROUND))
                    .cursor(floem::style::CursorStyle::Pointer)
            }),
        move || !busy.get(),
    );
    let title_bar = stack((
        empty().style(|s| s.width(22.0)),
        label(title).style(move |s| {
            s.flex_grow(1.0_f32)
                .items_center()
                .justify_center()
                .font_size(14.0)
                .font_bold()
                .color(config.get().color(SparrowColor::EDITOR_FOREGROUND))
        }),
        close,
    ))
    .style(move |s| {
        s.height(36.0)
            .padding_horiz(12.0)
            .items_center()
            .background(config.get().color(SparrowColor::PANEL_BACKGROUND))
    });

    let optimize = focus.control(
        crate::widgets::M3Checkbox::new(move || optimize_imports.get())
            .label(|| "Optimize imports")
            .config(config)
            .on_change(move |checked| optimize_imports.set(checked)),
    );
    let cleanup = focus.control(
        crate::widgets::M3Checkbox::new(move || code_cleanup.get())
            .label(|| "Code cleanup")
            .config(config)
            .on_change(move |checked| code_cleanup.set(checked)),
    );
    let no_line_breaks = crate::widgets::M3Checkbox::new(|| false)
        .label(|| "Do not keep line breaks")
        .config(config)
        .disabled(|| true)
        .into_view();
    let no_line_breaks = crate::widgets::tooltip_label(
        config,
        no_line_breaks,
        || "The Dart formatter manages line breaks automatically.",
    );
    let option_rows = stack((
        optimize.style(|s| s.height(28.0)),
        stack((cleanup, no_line_breaks))
            .style(|s| s.height(28.0).items_center().justify_between().gap(8.0)),
    ))
    .style(|s| s.flex_col());

    let status = label(move || {
        if busy.get() {
            "Formatting…".into()
        } else {
            message.get()
        }
    })
    .style(move |s| {
        s.width_full()
            .font_size(11.0)
            .color(config.get().color(SparrowColor::EDITOR_DIM))
            .apply_if(message.get().is_empty() && !busy.get(), |s| s.hide())
    });
    let footer = stack((help, action_group((run_button, cancel_button))))
        .style(|s| s.width_full().items_center().justify_between());
    let content = stack((
        scope_heading,
        scope_options,
        options_heading,
        option_rows,
        status,
        footer,
    ))
    .style(|s| {
        s.flex_col()
            .width_full()
            .flex_grow(1.0_f32)
            .padding_horiz(16.0)
            .padding_vert(12.0)
            .gap(4.0)
    });
    let body = stack((title_bar, content)).style(move |s| {
        crate::widgets::dialog_surface(
            s.flex_col()
                .width(424.0)
                .height(320.0)
                .max_width_pct(95.0)
                .font_family(config.get().ui.font_family.clone()),
            &config.get(),
        )
    });
    let dialog = container(body)
        .style(move |s| {
            s.absolute()
                .size_full()
                .items_center()
                .justify_center()
                .z_index(100)
                .apply_if(!active.get(), |s| s.hide())
        })
        .on_event_stop(EventListener::PointerDown, |_| {})
        .on_event(EventListener::KeyDown, move |event| {
            if matches!(event, Event::KeyDown(key) if key.key.logical_key == Key::Named(NamedKey::Escape))
                && !busy.get_untracked()
            {
                active.set(false);
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });
    focus.bind_root(dialog, active, config)
}
