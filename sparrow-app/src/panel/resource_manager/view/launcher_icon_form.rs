//! Preview, apply, and revert for Android and Flutter Web launcher icons.

use crate::{
    config::color::SparrowColor,
    panel::resource_manager::launcher_icons::{
        AndroidIconPlan, has_revertible_android_icons, preview_android_icon_plan,
        revert_last_android_icons,
    },
    widgets::file_picker::{FileDialogOptions, open_file},
    widgets::{IconButtonStyle, icon_button, sparrow_scroll},
    window_tab::WindowTabData,
};
use floem::{
    View,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_rw_signal,
    },
    views::{Decorators, label, stack},
};
use std::{path::PathBuf, rc::Rc};

#[derive(Clone, Copy)]
pub(super) struct AndroidIconForm {
    open: RwSignal<bool>,
    source: RwSignal<Option<PathBuf>>,
    source_label: RwSignal<String>,
    plan: RwSignal<Option<AndroidIconPlan>>,
    busy: RwSignal<bool>,
    can_revert: RwSignal<bool>,
    message: RwSignal<String>,
}

impl AndroidIconForm {
    pub(super) fn new() -> Self {
        Self {
            open: create_rw_signal(false),
            source: create_rw_signal(None),
            source_label: create_rw_signal(String::new()),
            plan: create_rw_signal(None),
            busy: create_rw_signal(false),
            can_revert: create_rw_signal(false),
            message: create_rw_signal(String::new()),
        }
    }

    pub(super) fn show(self, root: Option<PathBuf>) {
        self.source.set(None);
        self.source_label.set(String::new());
        self.plan.set(None);
        self.message.set(String::new());
        self.can_revert
            .set(root.as_deref().is_some_and(has_revertible_android_icons));
        self.open.set(true);
    }

    pub(super) fn view(
        self,
        window: Rc<WindowTabData>,
        root: Option<PathBuf>,
        refresh: RwSignal<u64>,
        scope: Scope,
    ) -> impl View {
        let Self {
            open,
            source,
            source_label,
            plan,
            busy,
            can_revert,
            message,
        } = self;
        let config = window.common.config;
        let browse = icon_button(
            || crate::config::icon::SparrowIcons::DIRECTORY,
            || "Browse PNG icon",
            config,
            IconButtonStyle::default,
        )
        .on_click_stop(move |_| {
            open_file(
                FileDialogOptions::new()
                    .title("Choose a PNG launcher icon")
                    .allowed_types(vec![floem::file::FileSpec {
                        name: "PNG image",
                        extensions: &["png"],
                    }]),
                config,
                move |info| {
                    if let Some(path) =
                        info.and_then(|info| info.path().first().cloned())
                    {
                        source_label.set(path.to_string_lossy().into_owned());
                        source.set(Some(path));
                        plan.set(None);
                        message.set(
                            "Preview the generated files before applying.".into(),
                        );
                    }
                },
            );
        })
        .disabled(move || busy.get());

        let preview_root = root.clone();
        let preview = crate::widgets::compact_button(
            move || {
                if busy.get() {
                    "Working…"
                } else if plan.with(|plan| plan.is_some()) {
                    "Apply icons"
                } else {
                    "Preview changes"
                }
            },
            crate::widgets::ButtonKind::Primary,
            config,
        )
        .disabled(move || busy.get() || source.with(|source| source.is_none()))
        .on_click_stop(move |_| {
            if busy.get_untracked() {
                return;
            }
            if let Some(icon_plan) = plan.get_untracked() {
                busy.set(true);
                message.set("Generating launcher icons…".into());
                let send = floem::ext_event::create_ext_action(scope, move |result| {
                    busy.set(false);
                    match result {
                        Ok(()) => {
                            plan.set(None);
                            can_revert.set(true);
                            message.set(
                                "Launcher icons updated. Use Revert to restore the previous files.".into(),
                            );
                            refresh.update(|generation| *generation += 1);
                        }
                        Err(error) => {
                            plan.set(None);
                            message.set(error);
                        }
                    }
                });
                std::thread::spawn(move || send(icon_plan.apply()));
                return;
            }

            let Some(root) = preview_root.clone() else {
                message.set("Open a local Flutter project with Android support first.".into());
                return;
            };
            let Some(icon) = source.get_untracked() else {
                message.set("Choose a PNG icon first.".into());
                return;
            };
            busy.set(true);
            message.set("Preparing a read-only preview…".into());
            let requested_icon = icon.clone();
            let current_source = source;
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<AndroidIconPlan, String>| {
                    busy.set(false);
                    if current_source.get_untracked().as_ref() != Some(&requested_icon) {
                        return;
                    }
                    match result {
                        Ok(preview) => {
                            message.set("Review every file and warning before applying.".into());
                            plan.set(Some(preview));
                        }
                        Err(error) => {
                            plan.set(None);
                            message.set(error);
                        }
                    }
                },
            );
            std::thread::spawn(move || {
                send(preview_android_icon_plan(&root, &icon));
            });
        });

        let revert_root = root.clone();
        let revert = crate::widgets::compact_button(
            || "Revert last icon change",
            crate::widgets::ButtonKind::Outlined,
            config,
        )
        .disabled(move || busy.get() || !can_revert.get())
        .on_click_stop(move |_| {
            let Some(root) = revert_root.clone() else {
                return;
            };
            busy.set(true);
            message.set("Restoring the previous launcher icons…".into());
            let send = floem::ext_event::create_ext_action(scope, move |result| {
                busy.set(false);
                match result {
                    Ok(()) => {
                        can_revert.set(false);
                        message.set(
                            "The previous launcher icon files were restored.".into(),
                        );
                        refresh.update(|generation| *generation += 1);
                    }
                    Err(error) => message.set(error),
                }
            });
            std::thread::spawn(move || send(revert_last_android_icons(&root)));
        });

        stack((
            label(|| "Android and Web launcher icons")
                .style(|style| style.font_bold()),
            label(|| {
                "Generates Android legacy/adaptive icons and standard Flutter Web icons when the template references are present. Web maskable art uses the manifest background color; custom Web references are skipped. iOS/macOS/Windows/Linux, layer editing, monochrome icons, and mask preview are not supported yet."
            })
            .style(|style| style.text_ellipsis()),
            stack((
                label(move || {
                    source_label.with(|path| {
                        if path.is_empty() {
                            "Choose a square PNG; 1024×1024 recommended".into()
                        } else {
                            path.clone()
                        }
                    })
                })
                .style(|style| style.flex_grow(1.0_f32).min_width(0.0).text_ellipsis()),
                browse,
            ))
            .style(|style| style.width_full().height(32.0).items_center().gap(8.0)),
            sparrow_scroll(label(move || {
                plan.with(|plan| plan.as_ref().map(AndroidIconPlan::details).unwrap_or_default())
            }))
            .style(move |style| {
                style
                    .width_full()
                    .max_height(190.0)
                    .apply_if(plan.with(|plan| plan.is_none()), |style| style.hide())
            }),
            label(move || message.get()).style(|style| style.text_ellipsis()),
            crate::widgets::action_group((
                crate::widgets::compact_button(
                    || "Close",
                    crate::widgets::ButtonKind::Outlined,
                    config,
                )
                .disabled(move || busy.get())
                .on_click_stop(move |_| open.set(false)),
                preview,
                revert,
            )),
        ))
        .style(move |style| {
            style
                .absolute()
                .inset_left(12.0)
                .inset_right(12.0)
                .inset_top(100.0)
                .padding(16.0)
                .gap(12.0)
                .flex_col()
                .border(1.0)
                .border_radius(5.0)
                .background(config.get().color(SparrowColor::PANEL_BACKGROUND))
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
                .z_index(70)
                .apply_if(!open.get(), |style| style.hide())
        })
    }
}
