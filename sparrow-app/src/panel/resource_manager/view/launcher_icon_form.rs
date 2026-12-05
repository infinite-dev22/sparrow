//! Preview, apply, and revert for supported Flutter launcher icons.

use crate::widgets::tooltip::TooltipExt;
use crate::{
    config::color::SparrowColor,
    panel::resource_manager::launcher_icons::{
        AndroidMonochrome, LauncherIconPlan, LauncherMaskPreview, LauncherTarget,
        has_revertible_launcher_icons, preview_launcher_icon_plan_for_targets,
        revert_last_launcher_icons,
    },
    widgets::file_picker::{FileDialogOptions, open_file},
    widgets::{
        IconButtonStyle, M3Checkbox, horizontal_scroll, icon_button, sparrow_scroll,
    },
    window_tab::WindowTabData,
};
use floem::{
    View,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_rw_signal,
    },
    views::{Decorators, dyn_container, img, label, stack, stack_from_iter},
};
use std::{path::PathBuf, rc::Rc};

fn mask_previews(previews: Vec<LauncherMaskPreview>) -> impl View {
    let rows = previews.into_iter().map(|preview| {
        let samples = preview.samples.into_iter().map(|(shape, png)| {
            stack((
                img(move || png.to_vec()).style(|s| s.size(64.0, 64.0)),
                label(move || shape).style(|s| s.font_size(11.0)),
            ))
            .style(|s| s.flex_col().items_center().gap(4.0))
        });
        stack((
            label(move || format!("{} mask preview", preview.target)),
            horizontal_scroll(stack_from_iter(samples).style(|s| s.gap(8.0))),
        ))
        .style(|s| s.flex_col().width_full().gap(6.0))
    });
    stack_from_iter(rows).style(|s| s.flex_col().width_full().gap(8.0))
}

#[derive(Clone, Copy)]
pub(super) struct AndroidIconForm {
    open: RwSignal<bool>,
    source: RwSignal<Option<PathBuf>>,
    source_label: RwSignal<String>,
    plan: RwSignal<Option<LauncherIconPlan>>,
    busy: RwSignal<bool>,
    can_revert: RwSignal<bool>,
    message: RwSignal<String>,
    remove_ios_alpha: RwSignal<bool>,
    themed_icon: RwSignal<bool>,
    monochrome_source: RwSignal<Option<PathBuf>>,
    targets: RwSignal<Vec<LauncherTarget>>,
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
            remove_ios_alpha: create_rw_signal(true),
            themed_icon: create_rw_signal(false),
            monochrome_source: create_rw_signal(None),
            targets: create_rw_signal(Vec::new()),
        }
    }

    pub(super) fn show(self, root: Option<PathBuf>) {
        self.source.set(None);
        self.source_label.set(String::new());
        self.plan.set(None);
        self.message.set(String::new());
        self.remove_ios_alpha.set(true);
        self.themed_icon.set(false);
        self.monochrome_source.set(None);
        self.targets.set(LauncherTarget::ALL.into_iter().filter(|target| {
            root.as_deref().is_some_and(|root| target.present(root))
        }).collect());
        self.can_revert
            .set(root.as_deref().is_some_and(has_revertible_launcher_icons));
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
            remove_ios_alpha,
            themed_icon,
            monochrome_source,
            targets,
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
        let ios_alpha_setting = remove_ios_alpha;
        let preview = crate::widgets::M3Button::new(move || {
                if busy.get() {
                    "Working…"
                } else if plan.with(|plan| plan.is_some()) {
                    "Apply icons"
                } else {
                    "Preview changes"
                }
            }).kind(crate::widgets::ButtonKind::Primary).colors(move || crate::widgets::m3_from_config(config)).into_view()
        .disabled(move || busy.get() || source.with(|source| source.is_none()) || targets.with(Vec::is_empty))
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
                message.set("Open a local Flutter project with a supported platform first.".into());
                return;
            };
            let Some(icon) = source.get_untracked() else {
                message.set("Choose a PNG icon first.".into());
                return;
            };
            busy.set(true);
            message.set("Preparing a read-only preview…".into());
            let requested_icon = icon.clone();
            let remove_ios_alpha = ios_alpha_setting.get_untracked();
            let current_source = source;
            let requested_targets = targets.get_untracked();
            let plan_targets = requested_targets.clone();
            let requested_themed = themed_icon.get_untracked();
            let requested_monochrome = monochrome_source.get_untracked();
            let plan_monochrome = requested_monochrome.clone();
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<LauncherIconPlan, String>| {
                    busy.set(false);
                    if current_source.get_untracked().as_ref() != Some(&requested_icon)
                        || targets.get_untracked() != requested_targets
                        || ios_alpha_setting.get_untracked() != remove_ios_alpha
                        || themed_icon.get_untracked() != requested_themed
                        || monochrome_source.get_untracked() != requested_monochrome
                    {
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
                let monochrome = match (requested_themed, plan_monochrome.as_deref()) {
                    (true, Some(path)) => AndroidMonochrome::Custom(path),
                    (true, None) => AndroidMonochrome::Derived,
                    (false, _) => AndroidMonochrome::Off,
                };
                send(preview_launcher_icon_plan_for_targets(
                    &root,
                    &icon,
                    remove_ios_alpha,
                    &plan_targets,
                    monochrome,
                ));
            });
        });

        let revert_root = root.clone();
        let revert = crate::widgets::M3Button::new(|| "Revert last icon change")
            .kind(crate::widgets::ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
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
            std::thread::spawn(move || send(revert_last_launcher_icons(&root)));
        });

        let themed = crate::widgets::toggle_row(
            "Generate Android themed icon",
            Some("Use the source PNG’s transparency to derive a silhouette, or choose a separate PNG."),
            themed_icon,
            move |_| {
                plan.set(None);
                message.set("Preview the generated files before applying.".into());
            },
            config,
        )
        .disabled(move || busy.get());
        let browse_monochrome = crate::widgets::M3Button::new(|| "Choose PNG…")
            .kind(crate::widgets::ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
            .disabled(move || busy.get())
            .on_click_stop(move |_| {
                open_file(
                    FileDialogOptions::new()
                        .title("Choose a monochrome PNG")
                        .allowed_types(vec![floem::file::FileSpec {
                            name: "PNG image",
                            extensions: &["png"],
                        }]),
                    config,
                    move |info| {
                        if let Some(path) =
                            info.and_then(|info| info.path().first().cloned())
                        {
                            monochrome_source.set(Some(path));
                            plan.set(None);
                            message.set(
                                "Preview the generated files before applying."
                                    .into(),
                            );
                        }
                    },
                );
            });
        let reset_monochrome = crate::widgets::M3Button::new(|| "Use source")
            .kind(crate::widgets::ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
            .disabled(move || busy.get() || monochrome_source.with(Option::is_none))
            .on_click_stop(move |_| {
                monochrome_source.set(None);
                plan.set(None);
                message.set("Preview the generated files before applying.".into());
            });
        let themed_icon_options = stack((
            themed,
            stack((
                label(move || {
                    monochrome_source.with(|path| {
                        path.as_deref()
                            .and_then(|path| path.file_name())
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Derived from source".into())
                    })
                })
                .style(|s| s.flex_grow(1.0_f32).min_width(0.0).text_ellipsis()),
                browse_monochrome,
                reset_monochrome,
            ))
            .style(move |s| {
                s.gap(8.0)
                    .items_center()
                    .apply_if(!themed_icon.get(), |s| s.hide())
            }),
        ))
        .style(move |s| {
            s.flex_col().gap(6.0).apply_if(
                !targets.with(|targets| targets.contains(&LauncherTarget::Android)),
                |s| s.hide(),
            )
        });

        let alpha_plan = plan;
        let alpha_message = message;
        let remove_ios_alpha = crate::widgets::toggle_row(
            "Remove iOS transparency",
            Some("Flatten generated iOS icons onto white; enabled by default for App Store submission."),
            remove_ios_alpha,
            move |_| {
                alpha_plan.set(None);
                alpha_message.set("Preview the generated files before applying.".into());
            },
            config,
        )
        .disabled(move || busy.get())
        .style(move |s| s.apply_if(!targets.with(|targets| targets.contains(&LauncherTarget::Ios)), |s| s.hide()));
        let target_root = root.clone();
        let target_picker = stack_from_iter(LauncherTarget::ALL.into_iter().map(move |target| {
            let present = target_root.as_deref().is_some_and(|root| target.present(root));
            M3Checkbox::new(move || targets.with(|targets| targets.contains(&target)))
                .config(config)
                .colors(move || crate::widgets::m3_from_config(config))
                .label(move || target.label())
                .on_change(move |enabled| {
                    targets.update(|targets| {
                        targets.retain(|candidate| *candidate != target);
                        if enabled && present {
                            targets.push(target);
                        }
                    });
                    plan.set(None);
                    message.set("Preview the generated files before applying.".into());
                })
                .disabled(move || !present || busy.get())
        }))
        .style(|s| s.gap(8.0).flex_wrap(floem::taffy::FlexWrap::Wrap));

        let body = sparrow_scroll(
            stack((
                label(|| {
                    "Linux icon output is export-only; hicolor installation and .desktop wiring are manual."
                })
                .style(|style| style.text_ellipsis())
                .tooltip(|| {
                    label(|| {
                        "Generates Android/Web icons, Windows ICOs, Apple AppIcon catalogs, and Linux hicolor (48/256 px) exports. Linux installation and desktop-entry integration are manual; custom targets are skipped. The selected platforms are previewed before files are written. iOS 18 variants and separate adaptive foreground and background editing remain unsupported."
                    })
                    .style(|style| style.max_width(700.0))
                }),
                target_picker,
                themed_icon_options,
                remove_ios_alpha,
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
                stack((
                    dyn_container(
                        move || {
                            plan.with(|plan| {
                                plan.as_ref()
                                    .map(|plan| plan.mask_previews.clone())
                                    .unwrap_or_default()
                            })
                        },
                        mask_previews,
                    ),
                    label(move || {
                        plan.with(|plan| {
                            plan.as_ref()
                                .map(LauncherIconPlan::details)
                                .unwrap_or_default()
                        })
                    }),
                ))
                .style(move |s| {
                    s.width_full().flex_col().gap(8.0)
                        .apply_if(plan.with(Option::is_none), |s| s.hide())
                }),
            ))
            .style(|s| s.width_full().min_width(0.0).flex_col().gap(12.0)),
        )
        .style(|s| s.width_full().min_height(0.0).flex_grow(1.0_f32));

        stack((
            label(|| "Cross-platform launcher icons")
                .style(|s| s.font_bold().flex_shrink(0.0_f32)),
            body,
            label(move || message.get())
                .style(|s| s.text_ellipsis().flex_shrink(0.0_f32)),
            crate::widgets::action_group((
                crate::widgets::M3Button::new(|| "Close")
                    .kind(crate::widgets::ButtonKind::Outlined)
                    .colors(move || crate::widgets::m3_from_config(config))
                    .into_view()
                .disabled(move || busy.get())
                .on_click_stop(move |_| open.set(false)),
                preview,
                revert,
            ))
            .style(|s| s.flex_shrink(0.0_f32)),
        ))
        .style(move |style| {
            style
                .absolute()
                .inset_left(12.0)
                .inset_right(12.0)
                .inset_top(100.0)
                .inset_bottom(12.0)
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
