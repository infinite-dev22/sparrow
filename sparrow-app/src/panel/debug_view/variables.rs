//! Virtualized debugger variables tree.

use std::rc::Rc;

use floem::{
    IntoView, View,
    reactive::{RwSignal, SignalGet, SignalUpdate, SignalWith, create_rw_signal},
    views::{
        Decorators, container, dyn_container, label, stack, text, virtual_stack,
    },
};

use crate::widgets::sparrow_scroll;
use crate::{
    debug::{DapVariable, ScopeOrVar},
    widgets::text_input::TextInputBuilder,
    window_tab::WindowTabData,
};

use super::super::tree_row::tree_row;

fn same_variable_edit_target(
    expected_dap_id: sparrow_rpc::dap_types::DapId,
    expected_pause_generation: u64,
    current_dap_id: sparrow_rpc::dap_types::DapId,
    current_pause_generation: u64,
) -> bool {
    expected_dap_id == current_dap_id
        && expected_pause_generation == current_pause_generation
}

pub(in crate::panel) fn variables_view(
    window_tab_data: Rc<WindowTabData>,
) -> impl View {
    let terminal = window_tab_data.terminal.clone();
    let local_terminal = window_tab_data.terminal.clone();
    let row_window = window_tab_data.clone();
    let ui_line_height = window_tab_data.common.ui_line_height;
    let config = window_tab_data.common.config;
    container(
        sparrow_scroll(
            virtual_stack(
                move || {
                    let dap = terminal.get_active_dap(true);
                    dap.map(|dap| {
                        if !dap.stopped.get() {
                            return DapVariable::default();
                        }
                        let process_stopped = terminal
                            .get_terminal(&dap.term_id)
                            .and_then(|t| {
                                t.run_debug.with(|r| r.as_ref().map(|r| r.stopped))
                            })
                            .unwrap_or(
                                terminal.debug.active_dap.get() != Some(dap.dap_id),
                            );
                        if process_stopped {
                            return DapVariable::default();
                        }
                        let mut values = dap.variables.get();
                        if terminal.common.debugger_settings.get().sort_variables {
                            crate::debug_settings::sort_variables(&mut values);
                        }
                        values
                    })
                    .unwrap_or_default()
                },
                |node| {
                    (
                        node.item.name().to_string(),
                        node.item.value().map(|v| v.to_string()),
                        node.item.reference(),
                        node.expanded,
                        node.level,
                    )
                },
                move |node| {
                    let local_terminal = local_terminal.clone();
                    let row_window = row_window.clone();
                    let level = node.level;
                    let reference = node.item.reference();
                    let name = node.item.name().to_string();
                    let ty = node.item.ty().unwrap_or("").to_string();
                    let type_exists = !ty.is_empty();
                    let has_value = node.item.value().is_some();
                    let value = node.item.value().unwrap_or("").to_string();
                    let is_variable = matches!(&node.item, ScopeOrVar::Var(_));
                    let parent = node.parent.clone();
                    let editing = create_rw_signal(false);
                    let content = dyn_container(
                        move || editing.get(),
                        move |is_editing| {
                            if is_editing {
                                let editors = row_window.main_split.editors;
                                let editor = editors.make_local(
                                    row_window.scope,
                                    row_window.common.clone(),
                                );
                                let editor_id = editor.id();
                                let edit_value = editor.clone();
                                let edit_window = row_window.clone();
                                let edit_parent = parent.clone();
                                let edit_name = name.clone();
                                let edit_target = row_window
                                    .terminal
                                    .get_active_dap(false)
                                    .map(|dap| {
                                        (
                                            dap.dap_id,
                                            dap.pause_generation.get_untracked(),
                                        )
                                    });
                                stack((
                                    TextInputBuilder::new()
                                        .value(value.clone())
                                        .build_editor(editor)
                                        .on_cleanup(move || {
                                            editors.remove(editor_id);
                                        })
                                        .style(|s| s.width(180.0).height(24.0)),
                                    label(|| "Set")
                                        .on_click_stop(move |_| {
                                            let Some(container_reference) =
                                                edit_parent.last().copied()
                                            else {
                                                return;
                                            };
                                            let Some(dap) = edit_window
                                                .terminal
                                                .get_active_dap(false)
                                            else {
                                                editing.set(false);
                                                return;
                                            };
                                            let Some((edit_dap_id, edit_generation)) =
                                                edit_target
                                            else {
                                                editing.set(false);
                                                return;
                                            };
                                            if !same_variable_edit_target(
                                                edit_dap_id,
                                                edit_generation,
                                                dap.dap_id,
                                                dap.pause_generation.get_untracked(),
                                            ) || !dap.stopped.get_untracked()
                                                || !dap.supports_set_variable.get_untracked()
                                            {
                                                editing.set(false);
                                                return;
                                            }
                                            edit_window.common.proxy.dap_advanced(
                                                dap.dap_id,
                                                sparrow_rpc::dap_types::DebugAction::SetVariable {
                                                    variables_reference: container_reference,
                                                    name: edit_name.clone(),
                                                    value: edit_value.text().to_string(),
                                                    parent: edit_parent.clone(),
                                                    pause_generation: edit_generation,
                                                },
                                            );
                                            editing.set(false);
                                        })
                                        .style(|s| s.padding_horiz(6.0).cursor(floem::style::CursorStyle::Pointer)),
                                    label(|| "Cancel")
                                        .on_click_stop(move |_| editing.set(false))
                                        .style(|s| s.padding_horiz(6.0).cursor(floem::style::CursorStyle::Pointer)),
                                ))
                                .style(|s| s.items_center().flex_grow(1.0_f32).min_width(0.0))
                                .into_any()
                            } else {
                                let display = stack((
                                    text(name.clone()),
                                    text(": ").style(move |s| {
                                        s.apply_if(!type_exists || reference == 0, |s| s.hide())
                                    }),
                                    text(ty.clone()).style(move |s| {
                                        s.color(config.get().style_color("type").unwrap())
                                            .apply_if(!type_exists || reference == 0, |s| s.hide())
                                    }),
                                    text(format!(" = {value}"))
                                        .style(move |s| s.apply_if(!has_value, |s| s.hide())),
                                ))
                                .style(|s| {
                                    s.items_center()
                                        .flex_grow(1.0_f32)
                                        .min_width(0.0)
                                        .padding_right(10.0)
                                });
                                let supports_set_variable = row_window
                                    .terminal
                                    .get_active_dap(true)
                                    .is_some_and(|dap| dap.supports_set_variable.get());
                                stack((
                                    display,
                                    label(|| "Edit")
                                        .on_click_stop(move |_| editing.set(true))
                                        .style(move |s| {
                                            s.padding_horiz(6.0)
                                                .color(config.get().color(crate::config::color::SparrowColor::EDITOR_LINK))
                                                .cursor(floem::style::CursorStyle::Pointer)
                                                .apply_if(!supports_set_variable || !is_variable, |s| s.hide())
                                        }),
                                ))
                                .style(|s| s.items_center().flex_grow(1.0_f32).min_width(0.0))
                                .into_any()
                            }
                        },
                    );
                    let toggle_terminal = local_terminal.clone();
                    let toggle_parent = node.parent.clone();
                    let toggle = Rc::new(move || {
                        if reference > 0 {
                            let dap = toggle_terminal.get_active_dap(false);
                            if let Some(dap) = dap {
                                let process_stopped = toggle_terminal
                                    .get_terminal(&dap.term_id)
                                    .and_then(|t| {
                                        t.run_debug
                                            .with(|r| r.as_ref().map(|r| r.stopped))
                                    })
                                    .unwrap_or(
                                        toggle_terminal
                                            .debug
                                            .active_dap
                                            .get_untracked()
                                            != Some(dap.dap_id),
                                    );
                                if !process_stopped {
                                    dap.toggle_expand(
                                        toggle_parent.clone(),
                                        reference,
                                    );
                                }
                            }
                        }
                    });
                    let on_toggle = toggle.clone();
                    tree_row(
                        level,
                        10.0,
                        move || ui_line_height.get() as f32,
                        move || node.expanded,
                        move || reference > 0,
                        false,
                        move || on_toggle(),
                        config,
                        RwSignal::new(false),
                        || false,
                        reference > 0,
                        content,
                        move || toggle(),
                    )
                },
            )
            .item_size_fixed(move || ui_line_height.get())
            .style(|s| s.flex_col().min_width_full()),
        )
        .style(|s| s.absolute().size_full()),
    )
    .style(|s| {
        s.width_full()
            .line_height(1.6)
            .flex_grow(1.0f32)
            .flex_basis(0)
    })
}

#[cfg(test)]
mod tests {
    use super::same_variable_edit_target;
    use sparrow_rpc::dap_types::DapId;

    #[test]
    fn variable_edit_requires_the_original_session_and_pause() {
        let dap_id = DapId(1);

        assert!(same_variable_edit_target(dap_id, 4, dap_id, 4));
        assert!(!same_variable_edit_target(dap_id, 4, DapId(2), 4));
        assert!(!same_variable_edit_target(dap_id, 4, dap_id, 5));
    }
}
