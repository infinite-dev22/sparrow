//! Dedicated Flutter Widget Previewer workbench.

use std::rc::Rc;

use floem::{
    View,
    ext_event::create_ext_action,
    file::FileSpec,
    reactive::{
        SignalGet, SignalTrack, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    style::{Style, TextOverflow},
    views::{Decorators, empty, label, stack},
};

use crate::{
    config::color::SparrowColor,
    panel::kind::PanelKind,
    widgets::{
        ButtonKind, M3Button,
        file_picker::{FileDialogOptions, save_as},
        m3_from_config,
        motion::{MotionToken, motion_progress, surface_border},
        sparrow_scroll,
    },
    window_tab::WindowTabData,
};

use super::{files::save_screenshot, screen, session::Session};

fn compact(s: Style) -> Style {
    s.height(28.0).padding_horiz(10.0).flex_shrink(0.0_f32)
}

pub fn panel(window: Rc<WindowTabData>) -> impl View {
    let config = window.common.config;
    let session = Session::new();
    let running = session.running;
    let frame = session.frame;
    let status = session.status;
    let output = session.output;
    let viewport = session.viewport;
    let ready = floem::reactive::create_memo(move |_| frame.with(Option::is_some));
    let readiness =
        motion_progress(MotionToken::Standard, move || ready.get(), false);
    let panel = window.panel.clone();
    let visibility = session.clone();
    create_effect(move |_| {
        panel.styles.track();
        if !panel.is_panel_visible(&PanelKind::MobilePreview)
            && visibility.running.get_untracked()
        {
            visibility.stop();
        }
    });

    let root = window
        .workspace
        .path
        .clone()
        .filter(|_| window.workspace.kind.is_local());
    let preview = session.clone();
    let start = M3Button::new(|| "Start previews")
        .kind(ButtonKind::Primary)
        .colors(move || m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| {
            let Some(root) = root
                .as_ref()
                .filter(|root| crate::dart::bootstrap::is_flutter_project(root))
            else {
                status.set(
                    "Open a local Flutter project to preview its widgets.".into(),
                );
                return;
            };
            let Some(flutter) = crate::dart::sdk::find_flutter_binary(Some(root))
            else {
                status.set("Configure a Flutter SDK to start previews.".into());
                return;
            };
            preview.start(flutter, root.clone());
        })
        .style(compact)
        .style(move |s| s.apply_if(running.get(), |s| s.hide()));

    let stop = session.clone();
    let stop_button = M3Button::new(|| "Stop")
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| stop.stop())
        .style(compact)
        .style(move |s| s.apply_if(!running.get(), |s| s.hide()));

    let screenshot_frame = session.frame;
    let screenshot_scope = window.scope;
    let screenshot_status = create_rw_signal(String::new());
    let screenshot_button = crate::widgets::M3Button::new(|| "Save screenshot…")
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .disabled(move || screenshot_frame.with(Option::is_none))
        .into_view()
        .on_click_stop(move |_| {
            let Some(frame) = screenshot_frame.get_untracked() else {
                return;
            };
            save_as(
                FileDialogOptions::new()
                    .title("Save Flutter preview screenshot")
                    .default_name("flutter-preview.png")
                    .allowed_types(vec![FileSpec {
                        name: "PNG image",
                        extensions: &["png"],
                    }]),
                config,
                move |file| {
                    let Some(path) = file.and_then(|mut file| file.path.pop())
                    else {
                        return;
                    };
                    screenshot_status.set("Saving screenshot…".into());
                    let ready = create_ext_action(screenshot_scope, move |result| {
                        screenshot_status.set(match result {
                            Ok(()) => "Screenshot saved.".into(),
                            Err(error) => {
                                format!("Could not save screenshot. {error}")
                            }
                        });
                    });
                    let frame = frame.clone();
                    std::thread::spawn(move || {
                        ready(save_screenshot(&frame.image, &path))
                    });
                },
            );
        })
        .style(compact)
        .style(move |s| s.apply_if(frame.with(Option::is_none), |s| s.hide()));

    let output_open = create_rw_signal(false);
    let show_output = M3Button::new(move || {
        if output_open.get() {
            "Hide output"
        } else {
            "Flutter output"
        }
    })
    .kind(ButtonKind::Plain)
    .colors(move || m3_from_config(config))
    .into_view()
    .on_click_stop(move |_| output_open.update(|open| *open = !*open))
    .style(compact)
    .style(move |s| s.apply_if(output.with(Vec::is_empty), |s| s.hide()));

    let canvas = stack((
        stack((
            label(move || {
                if running.get() {
                    "Preparing previews"
                } else {
                    "Preview Flutter widgets"
                }
            })
            .style(|s| s.font_bold().text_align(floem::text::Align::Center)),
            label(move || {
                if running.get() {
                    "Flutter is building the widget previewer."
                } else {
                    "Add @Preview to a widget and start previews to see it here."
                }
            })
            .style(move |s| {
                s.width_full()
                    .min_width(0)
                    .text_overflow(TextOverflow::Wrap)
                    .text_align(floem::text::Align::Center)
                    .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            }),
        ))
        .style(move |s| {
            s.flex_col()
                .items_center()
                .gap(8.0)
                .padding(16.0)
                .max_width(340.0)
                .min_width(0)
                .apply_if(frame.with(Option::is_some), |s| s.hide())
        }),
        screen::surface(session.clone()),
        empty().style(move |s| {
            let accent = surface_border(
                floem::peniko::Color::TRANSPARENT,
                config.get().color(SparrowColor::EDITOR_LINK),
                readiness.get(),
            );
            s.absolute()
                .size_full()
                .border(1.0)
                .border_radius(6.0)
                .border_color(accent)
                .pointer_events_none()
                .apply_if(!ready.get() || readiness.get() == 1.0, |s| s.hide())
        }),
    ))
    .on_resize(move |rect| {
        let size = (
            rect.width().round().clamp(1.0, 1800.0) as u32,
            rect.height().round().clamp(1.0, 1800.0) as u32,
        );
        if size != viewport.get_untracked() {
            viewport.set(size);
        }
    })
    .style(move |s| {
        s.width_full()
            .flex_basis(0)
            .flex_grow(1.0_f32)
            .min_height(0.0)
            .items_center()
            .justify_center()
            .border_radius(6.0)
            .background(config.get().color(SparrowColor::EDITOR_BACKGROUND))
    });

    stack((
        crate::panel::chrome::header(
            window,
            PanelKind::MobilePreview,
            "Flutter Preview",
            empty(),
        ),
        stack((
            stack((start, stop_button, screenshot_button, show_output)).style(|s| {
                s.width_full()
                    .items_center()
                    .gap(6.0)
                    .flex_wrap(floem::taffy::FlexWrap::Wrap)
            }),
            canvas,
            label(move || {
                let message = screenshot_status.get();
                if message.is_empty() {
                    status.get()
                } else {
                    message
                }
            })
            .style(move |s| {
                s.width_full()
                    .min_width(0)
                    .font_size(11.0)
                    .text_overflow(TextOverflow::Wrap)
                    .selectable(true)
                    .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
                    .apply_if(
                        status.with(String::is_empty)
                            && screenshot_status.with(String::is_empty),
                        |s| s.hide(),
                    )
            }),
            sparrow_scroll(
                label(move || output.with(|lines| lines.join("\n"))).style(|s| {
                    s.font_size(11.0)
                        .selectable(true)
                        .width_full()
                        .min_width(0)
                        .text_overflow(TextOverflow::Wrap)
                }),
            )
            .style(move |s| {
                s.height_pct(24.0).min_height(0.0).width_full().apply_if(
                    !output_open.get() || output.with(Vec::is_empty),
                    |s| s.hide(),
                )
            }),
        ))
        .style(|s| {
            s.flex_col()
                .gap(8.0)
                .padding(8.0)
                .width_full()
                .min_height(0.0)
                .flex_basis(0)
                .flex_grow(1.0_f32)
        }),
    ))
    .style(|s| s.absolute().size_full().flex_col())
    .on_cleanup(move || session.shutdown())
}
