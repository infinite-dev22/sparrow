//! New Dart and Flutter project form.

use super::{PLATFORMS, ProjectType};
use crate::widgets::{
    ButtonKind, M3Button, M3Checkbox, M3RadioGroup, TextField,
    dialog_surface, m3_from_config,
};
use crate::{config::color::SparrowColor, window_tab::WindowTabData};
use floem::{
    IntoView, View,
    reactive::{SignalGet, SignalUpdate, SignalWith},
    views::{Decorators, container, dyn_stack, label, stack},
};
use std::rc::Rc;

pub fn view(window: Rc<WindowTabData>) -> impl View {
    let wizard = window.flutter_project.clone();
    let active = wizard.active;
    let busy = wizard.busy;
    let project_type = wizard.project_type;
    let organization = wizard.organization;
    let platforms = wizard.platforms;
    let empty = wizard.empty;
    let step = wizard.step;
    let message = wizard.message;
    let config = window.common.config;
    let name = TextField::new(wizard.name)
        .colors(move || m3_from_config(config))
        .into_view();
    let name_id = name.id();
    floem::reactive::create_effect(move |_| {
        if active.get() && step.get() == 1 {
            floem::action::exec_after(std::time::Duration::from_millis(30), move |_| {
                if active.get_untracked() && step.get_untracked() == 1 {
                    name_id.request_focus();
                }
            });
        }
    });
    let app_type = move || project_type.get() == ProjectType::App;
    let project_type_step = stack((
        label(|| "Step 1 of 2 · Choose a project type")
            .style(|s| s.font_size(15.0).font_bold()),
        M3RadioGroup::new(project_type, ProjectType::ALL)
            .vertical()
            .colors(move || m3_from_config(config))
            .into_view(),
        label(move || {
            if app_type() {
                "A runnable Flutter application with platform folders and a starter screen."
            } else {
                "A reusable Dart library package with a public API and package tests."
            }
        })
        .style(|s| s.max_width(600.0)),
    ))
    .style(move |s| {
        s.flex_col()
            .gap(10.0)
            .apply_if(step.get() != 0, |s| s.hide())
    });

    let platform_checks = dyn_stack(
        || PLATFORMS.to_vec(),
        |platform| *platform,
        move |platform| {
            M3Checkbox::new(move || {
                platforms.with(|items| items.iter().any(|item| item == platform))
            })
            .label(move || platform)
            .config(config)
            .colors(move || m3_from_config(config))
            .on_change(move |checked| {
                platforms.update(|items| {
                    if checked {
                        if !items.iter().any(|item| item == platform) {
                            items.push(platform.into());
                        }
                    } else {
                        items.retain(|item| item != platform);
                    }
                });
            })
            .into_view()
        },
    )
    .style(|s| s.flex_col().gap(2.0));

    let project_details_step = stack((
        label(|| "Step 2 of 2 · Configure project")
            .style(|s| s.font_size(15.0).font_bold()),
        label(|| "Project name"),
        name,
        label(|| "Parent directory"),
        TextField::new(wizard.parent).colors(move || m3_from_config(config)),
        stack((
            label(|| "Organization"),
            TextField::new(organization)
                .placeholder("com.example")
                .colors(move || m3_from_config(config)),
        ))
        .style(move |s| {
            s.flex_col()
                .gap(5.0)
                .apply_if(!app_type(), |s| s.hide())
        }),
        stack((
            label(|| "Target platforms"),
            platform_checks,
            M3Checkbox::new(move || empty.get())
                .label(|| "Start with an empty app skeleton")
                .config(config)
                .colors(move || m3_from_config(config))
                .on_change(move |checked| empty.set(checked))
                .into_view(),
        ))
        .style(move |s| {
            s.flex_col()
                .gap(5.0)
                .apply_if(!app_type(), |s| s.hide())
        }),
        label(move || message.get())
            .style(|s| s.max_width(600.0).selectable(true)),
    ))
    .style(move |s| {
        s.flex_col()
            .gap(8.0)
            .apply_if(step.get() != 1, |s| s.hide())
    });

    let cancel = M3Button::new(|| "Cancel")
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .disabled(move || busy.get())
        .into_view()
        .on_click_stop(move |_| active.set(false));
    let back = M3Button::new(|| "Back")
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .disabled(move || busy.get())
        .into_view()
        .on_click_stop(move |_| {
            message.set(String::new());
            step.set(0);
        })
        .style(move |s| s.apply_if(step.get() != 1, |s| s.hide()));
    let next = M3Button::new(|| "Next")
        .kind(ButtonKind::Primary)
        .colors(move || m3_from_config(config))
        .disabled(move || busy.get())
        .into_view()
        .on_click_stop(move |_| {
            message.set(String::new());
            step.set(1);
        })
        .style(move |s| s.apply_if(step.get() != 0, |s| s.hide()));
    let create = M3Button::new(|| "Create")
        .kind(ButtonKind::Primary)
        .colors(move || m3_from_config(config))
        .disabled(move || busy.get())
        .into_view()
        .on_click_stop(move |_| wizard.create(window.clone()))
        .style(move |s| s.apply_if(step.get() != 1, |s| s.hide()));

    container(
        container(
            stack((
                label(|| "New Flutter project")
                    .style(|s| s.font_size(20.0).font_bold()),
                project_type_step,
                project_details_step,
                stack((cancel, back, next, create))
                    .style(|s| s.flex_row().gap(8.0).justify_end()),
            ))
            .style(|s| s.flex_col().gap(16.0)),
        )
        .style(move |s| {
            dialog_surface(
                s.width(680.0)
                    .max_width_pct(92.0)
                    .max_height_pct(90.0)
                    .padding(24.0),
                &config.get(),
            )
        }),
    )
    .on_event_stop(floem::event::EventListener::PointerDown, |_| {})
    .style(move |s| {
        s.absolute()
            .z_index(200)
            .size_full()
            .items_center()
            .justify_center()
            .background(config.get().color(SparrowColor::SPARROW_DROPDOWN_SHADOW))
            .apply_if(!active.get(), |s| s.hide())
    })
}
