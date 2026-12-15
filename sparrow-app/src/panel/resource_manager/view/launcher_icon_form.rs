//! Preview, apply, and revert for supported Flutter launcher icons.

use crate::widgets::tooltip::TooltipExt;
use crate::{
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    panel::resource_manager::launcher_icons::{
        AndroidAdaptiveOptions, AndroidMonochrome, LauncherContext,
        LauncherContextPreview, LauncherIconPlan, LauncherMaskPreview,
        LauncherTarget, has_revertible_launcher_icons,
        preview_launcher_icon_plan_for_targets, revert_last_launcher_icons,
    },
    widgets::file_picker::{FileDialogOptions, open_file},
    widgets::{
        IconButtonStyle, M3Checkbox, TextField, horizontal_scroll, icon_button,
        sparrow_scroll,
    },
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith,
        create_rw_signal,
    },
    views::{Decorators, dyn_container, img, label, stack, stack_from_iter, svg},
};
use std::{path::PathBuf, rc::Rc, sync::Arc};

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

fn context_previews(
    previews: Vec<LauncherContextPreview>,
    project_name: String,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let cards = previews.into_iter().map(|preview| {
        let project_name = project_name.clone();
        let icon_size = match preview.context {
            LauncherContext::HomeScreen => 40.0,
            LauncherContext::Desktop => 32.0,
            LauncherContext::BrowserTab => 16.0,
        };
        let icon = img(move || preview.artwork.to_vec())
            .style(move |s| s.size(icon_size, icon_size).flex_shrink(0.0_f32));
        let example = match preview.context {
            LauncherContext::HomeScreen => stack((
                context_reference("Files", SparrowIcons::DIRECTORY, config),
                stack((
                    icon,
                    label(move || project_name.clone()).style(|s| {
                        s.max_width(62.0).text_ellipsis().font_size(11.0)
                    }),
                ))
                .style(|s| s.flex_col().items_center().gap(4.0)),
                context_reference("Search", SparrowIcons::SEARCH, config),
            ))
            .style(|s| s.gap(10.0).items_center())
            .into_any(),
            LauncherContext::Desktop | LauncherContext::BrowserTab => stack((
                icon,
                label(move || project_name.clone())
                    .style(|s| s.flex_grow(1.0_f32).min_width(0.0).text_ellipsis()),
            ))
            .style(move |s| {
                s.width_full()
                    .items_center()
                    .gap(8.0)
                    .padding(8.0)
                    .border_radius(6.0)
                    .background(
                        config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                    )
            })
            .into_any(),
        };
        stack((
            label(move || preview.title).style(|s| {
                s.width_full().text_ellipsis().font_size(12.0).font_bold()
            }),
            example,
        ))
        .style(move |s| {
            let config = config.get();
            s.width(200.0)
                .height(100.0)
                .flex_shrink(0.0_f32)
                .flex_col()
                .gap(8.0)
                .padding(8.0)
                .border(1.0)
                .border_radius(8.0)
                .border_color(config.color(SparrowColor::SPARROW_BORDER))
                .background(config.color(SparrowColor::PANEL_BACKGROUND))
        })
    });
    stack((
        label(|| "Launcher context previews"),
        horizontal_scroll(stack_from_iter(cards).style(|s| s.gap(8.0))),
    ))
    .style(|s| s.flex_col().width_full().gap(6.0))
}

fn context_reference(
    title: &'static str,
    icon: &'static str,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    stack((
        stack((svg(move || config.get().ui_svg(icon)).style(move |s| {
            s.size(19.0, 19.0)
                .color(config.get().color(SparrowColor::EDITOR_DIM))
        }),))
        .style(move |s| {
            s.size(40.0, 40.0)
                .items_center()
                .justify_center()
                .border_radius(10.0)
                .background(
                    config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                )
        }),
        label(move || title).style(|s| s.font_size(11.0)),
    ))
    .style(|s| s.flex_col().items_center().gap(4.0))
}

fn adaptive_png_picker(
    title: &'static str,
    default: &'static str,
    path: RwSignal<Option<PathBuf>>,
    busy: RwSignal<bool>,
    change: impl Fn() + Copy + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let choose = crate::widgets::M3Button::new(|| "Choose PNG…")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .disabled(move || busy.get())
        .on_click_stop(move |_| {
            open_file(
                FileDialogOptions::new().title(title).allowed_types(vec![
                    floem::file::FileSpec {
                        name: "PNG image",
                        extensions: &["png"],
                    },
                ]),
                config,
                move |info| {
                    if let Some(selected) =
                        info.and_then(|info| info.path().first().cloned())
                    {
                        path.set(Some(selected));
                        change();
                    }
                },
            );
        });
    let reset = crate::widgets::M3Button::new(|| "Reset")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .disabled(move || busy.get() || path.with(Option::is_none))
        .on_click_stop(move |_| {
            path.set(None);
            change();
        });
    stack((
        label(move || {
            path.with(|path| {
                path.as_deref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| default.into())
            })
        })
        .style(|s| s.flex_grow(1.0_f32).min_width(0.0).text_ellipsis()),
        choose,
        reset,
    ))
    .style(|s| s.gap(8.0).items_center())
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
    customize_adaptive: RwSignal<bool>,
    adaptive_foreground: RwSignal<Option<PathBuf>>,
    adaptive_background: RwSignal<Option<PathBuf>>,
    adaptive_color: RwSignal<String>,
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
            customize_adaptive: create_rw_signal(false),
            adaptive_foreground: create_rw_signal(None),
            adaptive_background: create_rw_signal(None),
            adaptive_color: create_rw_signal(String::new()),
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
        self.customize_adaptive.set(false);
        self.adaptive_foreground.set(None);
        self.adaptive_background.set(None);
        self.adaptive_color.set(String::new());
        self.targets.set(
            LauncherTarget::ALL
                .into_iter()
                .filter(|target| {
                    root.as_deref().is_some_and(|root| target.present(root))
                })
                .collect(),
        );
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
            customize_adaptive,
            adaptive_foreground,
            adaptive_background,
            adaptive_color,
            targets,
        } = self;
        let config = window.common.config;
        let project_name = root
            .as_deref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "App".into());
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

        let current_adaptive = move || {
            customize_adaptive.get_untracked().then(|| {
                (
                    adaptive_foreground.get_untracked(),
                    adaptive_background.get_untracked(),
                    adaptive_color.get_untracked(),
                )
            })
        };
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
            let requested_adaptive = current_adaptive();
            let plan_adaptive = requested_adaptive.clone();
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<LauncherIconPlan, String>| {
                    busy.set(false);
                    if current_source.get_untracked().as_ref() != Some(&requested_icon)
                        || targets.get_untracked() != requested_targets
                        || ios_alpha_setting.get_untracked() != remove_ios_alpha
                        || themed_icon.get_untracked() != requested_themed
                        || monochrome_source.get_untracked() != requested_monochrome
                        || current_adaptive() != requested_adaptive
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
                let mut adaptive = AndroidAdaptiveOptions { monochrome, ..Default::default() };
                if let Some((foreground, background, color)) = plan_adaptive.as_ref() {
                    adaptive.foreground = foreground.as_deref();
                    adaptive.background = background.as_deref();
                    adaptive.background_color = color;
                }
                send(preview_launcher_icon_plan_for_targets(
                    &root,
                    &icon,
                    remove_ios_alpha,
                    &plan_targets,
                    adaptive,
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
                let send =
                    floem::ext_event::create_ext_action(scope, move |result| {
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

        let invalidate = move || {
            plan.set(None);
            message.set("Preview the generated files before applying.".into());
        };
        let themed = crate::widgets::toggle_row(
            "Generate Android themed icon",
            Some("Derive a silhouette from the adaptive foreground, or choose a separate PNG."),
            themed_icon,
            move |_| invalidate(),
            config,
        )
        .disabled(move || busy.get());
        let monochrome_picker = adaptive_png_picker(
            "Choose a monochrome PNG",
            "Derived from foreground",
            monochrome_source,
            busy,
            invalidate,
            config,
        )
        .style(move |s| s.apply_if(!themed_icon.get(), |s| s.hide()));
        let customize = crate::widgets::toggle_row(
            "Customize Android adaptive layers",
            Some("Choose separate PNG files or a solid background color. Legacy icons use the primary PNG."),
            customize_adaptive,
            move |_| invalidate(),
            config,
        )
        .disabled(move || busy.get());
        let adaptive_pickers = stack((
            label(|| "Adaptive foreground"),
            adaptive_png_picker(
                "Choose an adaptive foreground PNG",
                "Use primary PNG",
                adaptive_foreground,
                busy,
                invalidate,
                config,
            ),
            label(|| "Adaptive background"),
            adaptive_png_picker(
                "Choose an adaptive background PNG",
                "Use solid color",
                adaptive_background,
                busy,
                invalidate,
                config,
            ),
            TextField::new(adaptive_color)
                .label("Background color")
                .placeholder("#FFFFFF")
                .colors(move || crate::widgets::m3_from_config(config))
                .disabled(move || busy.get())
                .on_change(move |_| invalidate())
                .into_view(),
        ))
        .style(move |s| {
            s.flex_col()
                .gap(6.0)
                .apply_if(!customize_adaptive.get(), |s| s.hide())
        });
        let adaptive_icon_options =
            stack((themed, monochrome_picker, customize, adaptive_pickers)).style(
                move |s| {
                    s.flex_col().gap(6.0).apply_if(
                        !targets.with(|targets| {
                            targets.contains(&LauncherTarget::Android)
                        }),
                        |s| s.hide(),
                    )
                },
            );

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
        let target_picker =
            stack_from_iter(LauncherTarget::ALL.into_iter().map(move |target| {
                let present = target_root
                    .as_deref()
                    .is_some_and(|root| target.present(root));
                M3Checkbox::new(move || {
                    targets.with(|targets| targets.contains(&target))
                })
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
                    message
                        .set("Preview the generated files before applying.".into());
                })
                .disabled(move || !present || busy.get())
            }))
            .style(|s| s.gap(8.0).flex_wrap(floem::taffy::FlexWrap::Wrap));

        let body = sparrow_scroll(
            stack((
                label(|| "Linux exports stage icons and a desktop entry for manual installation.")
                .style(move |style| {
                    style.text_ellipsis().apply_if(
                        !targets.with(|targets| targets.contains(&LauncherTarget::Linux)),
                        |style| style.hide(),
                    )
                })
                .tooltip(|| {
                    label(|| {
                        "Linux icons use the hicolor theme. A desktop entry is staged when the Flutter runner declares a safe application ID and executable name. Install the exported files separately."
                    })
                    .style(|style| style.max_width(700.0))
                }),
                target_picker,
                adaptive_icon_options,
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
                                    .map(|plan| plan.context_previews.clone())
                                    .unwrap_or_default()
                            })
                        },
                        move |previews| context_previews(previews, project_name.clone(), config),
                    ),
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
