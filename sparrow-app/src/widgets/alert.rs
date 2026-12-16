use std::{
    fmt,
    rc::Rc,
    sync::{Arc, atomic::AtomicU64},
};

use floem::{
    IntoView, View,
    event::EventListener,
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, create_effect,
    },
    views::{
        Decorators, container, dyn_container, dyn_stack, empty, h_stack, label,
        stack, svg,
    },
};

use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    window_tab::CommonData,
};

#[derive(Clone)]
pub struct AlertButton {
    pub text: String,
    pub action: Rc<dyn Fn()>,
}

impl fmt::Debug for AlertButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("AlertButton");
        s.field("text", &self.text);
        s.finish()
    }
}

#[derive(Clone)]
pub struct AlertBoxData {
    pub active: RwSignal<bool>,
    pub title: RwSignal<String>,
    pub msg: RwSignal<String>,
    pub buttons: RwSignal<Vec<AlertButton>>,
    pub project_open: RwSignal<Option<ProjectOpenPrompt>>,
    pub config: ReadSignal<Arc<SparrowConfig>>,
}

#[derive(Clone)]
pub struct ProjectOpenPrompt {
    pub project_name: String,
    pub unsaved_changes: bool,
    pub dont_ask_again: RwSignal<bool>,
    pub this_window: Rc<dyn Fn(bool)>,
    pub new_window: Rc<dyn Fn(bool)>,
}

impl AlertBoxData {
    pub fn new(cx: Scope, common: Rc<CommonData>) -> Self {
        Self {
            active: cx.create_rw_signal(false),
            title: cx.create_rw_signal("".to_string()),
            msg: cx.create_rw_signal("".to_string()),
            buttons: cx.create_rw_signal(Vec::new()),
            project_open: cx.create_rw_signal(None),
            config: common.config,
        }
    }
}

pub fn alert_box(alert_data: AlertBoxData) -> impl View {
    let config = alert_data.config;
    let active = alert_data.active;
    let title = alert_data.title;
    let msg = alert_data.msg;
    let buttons = alert_data.buttons;
    let project_open = alert_data.project_open;
    let button_id = AtomicU64::new(0);

    create_effect(move |_| {
        if !active.get() {
            project_open.set(None);
        }
    });

    let standard_dialog = container({
        container({
            stack((
                svg(move || config.get().ui_svg(SparrowIcons::WARNING)).style(
                    move |s| {
                        s.size(50.0, 50.0)
                            .color(config.get().color(SparrowColor::SPARROW_WARN))
                    },
                ),
                label(move || title.get()).style(move |s| {
                    s.margin_top(20.0)
                        .width_pct(100.0)
                        .font_bold()
                        .font_size((config.get().ui.font_size() + 1) as f32)
                }),
                label(move || msg.get())
                    .style(move |s| s.width_pct(100.0).margin_top(10.0)),
                dyn_stack(
                    move || buttons.get(),
                    move |_button| {
                        button_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    },
                    move |button| {
                        crate::widgets::M3Button::new(move || button.text.clone())
                            .kind(crate::widgets::ButtonKind::Outlined)
                            .colors(move || crate::widgets::m3_from_config(config))
                            .into_view()
                            .on_click_stop(move |_| (button.action)())
                            .style(move |s| {
                                s.margin_top(10.0)
                                    .width_full()
                                    .font_size(
                                        (config.get().ui.font_size() + 1) as f32,
                                    )
                                    .line_height(1.6)
                                    .border_radius(6.0)
                            })
                    },
                )
                .style(|s| s.flex_col().width_pct(100.0).margin_top(10.0)),
                crate::widgets::M3Button::new(|| "Cancel")
                    .kind(crate::widgets::ButtonKind::Outlined)
                    .colors(move || crate::widgets::m3_from_config(config))
                    .into_view()
                    .on_click_stop(move |_| active.set(false))
                    .style(move |s| {
                        s.margin_top(20.0)
                            .width_full()
                            .font_size((config.get().ui.font_size() + 1) as f32)
                            .line_height(1.5)
                            .border_radius(6.0)
                    }),
            ))
            .style(|s| s.flex_col().items_center().width_pct(100.0))
        })
        .on_event_stop(EventListener::PointerDown, |_| {})
        .style(move |s| {
            let config = config.get();
            crate::widgets::dialog_surface(
                s.padding(20.0).width(560.0).max_width_pct(90.0),
                &config,
            )
        })
    })
    .on_event_stop(EventListener::PointerDown, move |_| {})
    .style(move |s| s.apply_if(project_open.get().is_some(), |s| s.hide()));

    let open_project_dialog = dyn_container(
        move || project_open.get(),
        move |prompt| match prompt {
            Some(prompt) => {
                project_open_dialog(prompt, project_open, active, config).into_any()
            }
            None => empty().into_any(),
        },
    );

    container(
        stack((standard_dialog, open_project_dialog))
            .style(|s| s.size_pct(100.0, 100.0).items_center().justify_center()),
    )
    .on_event_stop(EventListener::PointerDown, move |_| {})
    .style(move |s| {
        s.absolute()
            .size_pct(100.0, 100.0)
            .apply_if(!active.get(), |s| s.hide())
            .background(
                config
                    .get()
                    .color(SparrowColor::SPARROW_DROPDOWN_SHADOW)
                    .multiply_alpha(0.5),
            )
    })
    .debug_name("Alert Box")
}

fn project_open_dialog(
    prompt: ProjectOpenPrompt,
    project_open: RwSignal<Option<ProjectOpenPrompt>>,
    active: RwSignal<bool>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let name = prompt.project_name.clone();
    let description = label(|| {
        "Projects can either be opened in a new window, or replace the project in the current window."
    })
    .style(move |s| {
        s.width_full()
            .font_size(12.0)
            .color(config.get().color(SparrowColor::EDITOR_DIM))
    });
    let title = label(|| "Open Project").style(|s| s.font_size(14.0).font_bold());
    let question_icon = container(label(|| "?").style(|s| {
        s.font_size(15.0)
            .font_bold()
            .color(floem::peniko::Color::WHITE)
    }))
    .style(move |s| {
        s.size(24.0, 24.0)
            .items_center()
            .justify_center()
            .border_radius(12.0)
            .background(
                config
                    .get()
                    .color(SparrowColor::SPARROW_BUTTON_PRIMARY_BACKGROUND),
            )
    });
    let heading = h_stack((
        question_icon,
        stack((title, description))
            .style(|s| s.flex_col().flex_grow(1.0_f32).gap(4.0)),
    ))
    .style(|s| s.width_full().items_start().gap(14.0));

    let question = label(move || format!("How would you like to open {name}?"))
        .style(move |s| {
            s.margin_top(14.0)
                .font_size(12.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
        });
    let unsaved_changes = prompt.unsaved_changes;
    let unsaved_note =
        label(|| "Open files will be saved before switching.").style(move |s| {
            s.margin_top(4.0)
                .font_size(11.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
                .apply_if(!unsaved_changes, |s| s.hide())
        });

    let dont_ask_again = prompt.dont_ask_again;
    let checkbox = crate::widgets::M3Checkbox::new(move || dont_ask_again.get())
        .label(|| "Don't ask again")
        .config(config)
        .on_change(move |checked| dont_ask_again.set(checked))
        .into_view()
        .style(|s| s.margin_top(8.0));

    let this_window = prompt.this_window.clone();
    let this_dont_ask_again = prompt.dont_ask_again;
    let this_project_open = project_open;
    let this_active = active;
    let this_button = crate::widgets::M3Button::new(|| "This Window")
        .kind(crate::widgets::ButtonKind::Primary)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| {
            let remember = this_dont_ask_again.get();
            this_project_open.set(None);
            this_active.set(false);
            this_window(remember);
        })
        .style(|s| s.width(124.0));

    let new_window = prompt.new_window.clone();
    let new_dont_ask_again = prompt.dont_ask_again;
    let new_project_open = project_open;
    let new_active = active;
    let new_button = crate::widgets::M3Button::new(|| "New Window")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| {
            let remember = new_dont_ask_again.get();
            new_project_open.set(None);
            new_active.set(false);
            new_window(remember);
        })
        .style(|s| s.width(124.0));

    let cancel_project_open = project_open;
    let cancel_active = active;
    let cancel_button = crate::widgets::M3Button::new(|| "Cancel")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| {
            cancel_project_open.set(None);
            cancel_active.set(false);
        })
        .style(|s| s.width(80.0));

    let actions = h_stack((this_button, new_button, cancel_button)).style(|s| {
        s.width_full()
            .margin_top(16.0)
            .items_center()
            .justify_end()
            .gap(10.0)
    });

    container(
        stack((heading, question, unsaved_note, checkbox, actions))
            .style(|s| s.flex_col().width_full()),
    )
    .on_event_stop(EventListener::PointerDown, |_| {})
    .style(move |s| {
        let current = config.get();
        crate::widgets::dialog_surface(
            s.padding(18.0)
                .width(440.0)
                .max_width_pct(95.0)
                .border_radius(8.0),
            &current,
        )
    })
}
