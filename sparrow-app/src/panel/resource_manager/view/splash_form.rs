//! Preview, apply, and revert for Flutter splash backgrounds.

use crate::{
    config::color::SparrowColor,
    panel::resource_manager::splash_screens::{
        SplashPlan, SplashTarget, WebSplashLayout, WebSplashPlacement,
        has_revertible_splash, load_splash_settings,
        preview_splash_plan_for_targets, revert_last_splash,
    },
    widgets::file_picker::{FileDialogOptions, open_file},
    widgets::{
        IconButtonStyle, M3Checkbox, M3RadioGroup, TextField, dropdown_with_label,
        horizontal_scroll, icon_button, m3_from_config, sparrow_scroll,
    },
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    style::{Style, TextOverflow},
    views::{
        Decorators, dyn_container,
        editor::{core::register::Clipboard, text::SystemClipboard},
        img, label, stack, stack_from_iter,
    },
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

const ANDROIDX_KEEP_ON_SCREEN_SNIPPET: &str = concat!(
    "// Inside Activity.onCreate; call installSplashScreen before super.onCreate\n",
    "val splashScreen = installSplashScreen()\n",
    "super.onCreate(savedInstanceState)\n",
    "splashScreen.setKeepOnScreenCondition { !isAppReady } // Replace isAppReady with real startup state",
);

fn dart_background_snippet(background: &str) -> Option<String> {
    let rgb = background.trim().strip_prefix('#')?;
    if rgb.len() != 6 || !rgb.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    Some(format!(
        "backgroundColor: const Color(0xFF{}),",
        rgb.to_ascii_uppercase()
    ))
}

fn selected_targets(
    root: &Path,
    saved: Option<&[SplashTarget]>,
) -> Vec<SplashTarget> {
    SplashTarget::ALL
        .into_iter()
        .filter(|target| {
            target.present(root) && saved.is_none_or(|saved| saved.contains(target))
        })
        .collect()
}

fn help_text(style: Style) -> Style {
    style
        .width_full()
        .min_width(0.0)
        .text_overflow(TextOverflow::Wrap)
}

#[derive(Clone, Copy)]
pub(super) struct SplashForm {
    open: RwSignal<bool>,
    light_background: RwSignal<String>,
    dark_background: RwSignal<String>,
    use_launcher_icon: RwSignal<bool>,
    targets: RwSignal<Vec<SplashTarget>>,
    ios_image: RwSignal<Option<PathBuf>>,
    ios_image_label: RwSignal<String>,
    web_placement: RwSignal<WebSplashPlacement>,
    web_scale: RwSignal<u8>,
    plan: RwSignal<Option<SplashPlan>>,
    busy: RwSignal<bool>,
    can_revert: RwSignal<bool>,
    message: RwSignal<String>,
}

impl SplashForm {
    pub(super) fn new() -> Self {
        Self {
            open: create_rw_signal(false),
            light_background: create_rw_signal("#FFFFFF".into()),
            dark_background: create_rw_signal(String::new()),
            use_launcher_icon: create_rw_signal(false),
            targets: create_rw_signal(Vec::new()),
            ios_image: create_rw_signal(None),
            ios_image_label: create_rw_signal(
                "No custom splash image selected.".into(),
            ),
            web_placement: create_rw_signal(WebSplashLayout::default().placement),
            web_scale: create_rw_signal(WebSplashLayout::default().scale_percent),
            plan: create_rw_signal(None),
            busy: create_rw_signal(false),
            can_revert: create_rw_signal(false),
            message: create_rw_signal(String::new()),
        }
    }

    pub(super) fn show(self, root: Option<PathBuf>) {
        self.plan.set(None);
        self.targets.set(Vec::new());
        self.ios_image.set(None);
        self.ios_image_label
            .set("No custom splash image selected.".into());
        self.web_placement.set(WebSplashLayout::default().placement);
        self.web_scale.set(WebSplashLayout::default().scale_percent);
        let message = match root.as_deref() {
            Some(root) => match load_splash_settings(root) {
                Ok(Some(settings)) => {
                    self.targets
                        .set(selected_targets(root, settings.targets.as_deref()));
                    let image_path = settings.ios_image_path.map(PathBuf::from);
                    self.ios_image_label.set(
                        image_path
                            .as_ref()
                            .map(|path| path.to_string_lossy().into_owned())
                            .unwrap_or_else(|| {
                                "No custom splash image selected.".into()
                            }),
                    );
                    self.ios_image.set(image_path);
                    self.light_background.set(settings.light_background);
                    self.dark_background.set(settings.dark_background);
                    self.use_launcher_icon.set(settings.use_launcher_icon);
                    self.web_placement.set(settings.web_layout.placement);
                    self.web_scale.set(settings.web_layout.scale_percent);
                    "Restored saved splash settings. Preview before applying.".into()
                }
                Ok(None) => {
                    self.targets.set(selected_targets(root, None));
                    self.light_background.set("#FFFFFF".into());
                    self.dark_background.set(String::new());
                    self.use_launcher_icon.set(false);
                    self.ios_image.set(None);
                    self.ios_image_label
                        .set("No custom splash image selected.".into());
                    "Set a light color and optionally a dark color, then preview every generated file."
                        .into()
                }
                Err(error) => error,
            },
            None => "Open a local Flutter project to generate a splash background."
                .into(),
        };
        self.message.set(message);
        self.can_revert
            .set(root.as_deref().is_some_and(has_revertible_splash));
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
            light_background,
            dark_background,
            use_launcher_icon,
            targets,
            ios_image,
            ios_image_label,
            web_placement,
            web_scale,
            plan,
            busy,
            can_revert,
            message,
        } = self;
        let config = window.common.config;

        let watched_plan = plan;
        create_effect(move |_| {
            light_background.get();
            dark_background.get();
            use_launcher_icon.get();
            targets.with(|_| {});
            ios_image.get();
            web_placement.get();
            web_scale.get();
            watched_plan.set(None);
        });

        let preview_root = root.clone();
        let project_is_open = preview_root.is_some();
        let has_android =
            move || targets.with(|targets| targets.contains(&SplashTarget::Android));
        let has_ios =
            move || targets.with(|targets| targets.contains(&SplashTarget::Ios));
        let has_web =
            move || targets.with(|targets| targets.contains(&SplashTarget::Web));
        let target_picker =
            stack_from_iter(SplashTarget::ALL.into_iter().map(|target| {
                let present =
                    root.as_deref().is_some_and(|root| target.present(root));
                M3Checkbox::new(move || {
                    targets.with(|targets| targets.contains(&target))
                })
                .config(config)
                .colors(move || m3_from_config(config))
                .label(move || {
                    if present {
                        target.label().to_owned()
                    } else {
                        format!("{} (missing)", target.label())
                    }
                })
                .on_change(move |enabled| {
                    targets.update(|targets| {
                        targets.retain(|candidate| *candidate != target);
                        if enabled && present {
                            targets.push(target);
                        }
                    });
                    message.set(
                        if targets.with_untracked(Vec::is_empty) {
                            "Select at least one platform to preview splash files."
                        } else {
                            "Preview the selected platforms before applying."
                        }
                        .into(),
                    );
                })
                .disabled(move || !present || busy.get())
            }))
            .style(|s| s.gap(8.0).flex_wrap(floem::taffy::FlexWrap::Wrap));
        let browse_splash_image = icon_button(
            || crate::config::icon::SparrowIcons::DIRECTORY,
            || "Browse splash PNG",
            config,
            IconButtonStyle::default,
        )
        .on_click_stop(move |_| {
            open_file(
                FileDialogOptions::new()
                    .title("Choose a splash PNG image")
                    .allowed_types(vec![floem::file::FileSpec {
                        name: "PNG image",
                        extensions: &["png"],
                    }]),
                config,
                move |info| {
                    if let Some(path) =
                        info.and_then(|info| info.path().first().cloned())
                    {
                        ios_image_label.set(path.to_string_lossy().into_owned());
                        ios_image.set(Some(path));
                        plan.set(None);
                        message.set(
                            "Preview the selected image and every generated file before applying."
                                .into(),
                        );
                    }
                },
            );
        })
        .disabled(move || busy.get());
        let clear_splash_image =
            crate::widgets::M3Button::new(|| "Clear splash image")
                .kind(crate::widgets::ButtonKind::Outlined)
                .colors(move || crate::widgets::m3_from_config(config))
                .disabled(move || {
                    busy.get() || ios_image.with(|path| path.is_none())
                })
                .into_view()
                .on_click_stop(move |_| {
                    ios_image.set(None);
                    ios_image_label.set("No custom splash image selected.".into());
                    plan.set(None);
                    message.set(
                "Preview to clear the managed splash image; Apply to confirm."
                    .into(),
            );
                });
        let preview = crate::widgets::M3Button::new(move || {
                if busy.get() {
                    "Working…"
                } else if plan.with(|plan| plan.is_some()) {
                    "Apply splash"
                } else {
                    "Preview changes"
                }
            })
        .kind(crate::widgets::ButtonKind::Primary)
        .colors(move || crate::widgets::m3_from_config(config))
        .disabled(move || busy.get() || !project_is_open || targets.with(Vec::is_empty))
        .into_view()
        .on_click_stop(move |_| {
            if busy.get_untracked() {
                return;
            }
            if let Some(splash_plan) = plan.get_untracked() {
                busy.set(true);
                message.set("Applying the reviewed splash changes…".into());
                let send = floem::ext_event::create_ext_action(scope, move |result| {
                    busy.set(false);
                    match result {
                        Ok(()) => {
                            plan.set(None);
                            can_revert.set(true);
                            message.set(
                                "Splash files updated. Use Revert to restore the previous files.".into(),
                            );
                            refresh.update(|generation| *generation += 1);
                        }
                        Err(error) => {
                            plan.set(None);
                            message.set(error);
                        }
                    }
                });
                std::thread::spawn(move || send(splash_plan.apply()));
                return;
            }

            let Some(root) = preview_root.clone() else {
                message.set("Open a local Flutter project first.".into());
                return;
            };
            let light = light_background.get_untracked();
            let dark = dark_background.get_untracked();
            let launcher_icon = use_launcher_icon.get_untracked();
            let image = ios_image.get_untracked();
            let selected = targets.get_untracked();
            let web_layout = WebSplashLayout {
                placement: web_placement.get_untracked(),
                scale_percent: web_scale.get_untracked(),
            };
            busy.set(true);
            message.set("Preparing a read-only splash preview…".into());
            let requested_light = light.clone();
            let requested_dark = dark.clone();
            let requested_launcher_icon = launcher_icon;
            let requested_image = image.clone();
            let requested_targets = selected.clone();
            let current_light = light_background;
            let current_dark = dark_background;
            let current_launcher_icon = use_launcher_icon;
            let current_image = ios_image;
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<SplashPlan, String>| {
                    busy.set(false);
                    if current_light.get_untracked() != requested_light
                        || current_dark.get_untracked() != requested_dark
                        || current_launcher_icon.get_untracked()
                            != requested_launcher_icon
                        || current_image.get_untracked() != requested_image
                        || targets.get_untracked() != requested_targets
                        || web_placement.get_untracked() != web_layout.placement
                        || web_scale.get_untracked() != web_layout.scale_percent
                    {
                        message.set(
                            "Splash settings changed while preparing the preview; review them and preview again."
                                .into(),
                        );
                        return;
                    }
                    match result {
                        Ok(preview) => {
                            message.set(
                                "Review proposed files and limitations before applying.".into(),
                            );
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
                send(preview_splash_plan_for_targets(
                    &root,
                    &light,
                    &dark,
                    launcher_icon,
                    image.as_deref(),
                    &selected,
                    web_layout,
                ));
            });
        });

        let revert_root = root.clone();
        let revert = crate::widgets::M3Button::new(|| "Revert last splash change")
            .kind(crate::widgets::ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .disabled(move || busy.get() || !can_revert.get())
            .into_view()
            .on_click_stop(move |_| {
                let Some(root) = revert_root.clone() else {
                    return;
                };
                let settings_root = root.clone();
                busy.set(true);
                message.set("Restoring previous splash files…".into());
                let send =
                    floem::ext_event::create_ext_action(scope, move |result| {
                        busy.set(false);
                        match result {
                            Ok(()) => {
                                can_revert.set(false);
                                plan.set(None);
                                match load_splash_settings(&settings_root) {
                                    Ok(Some(settings)) => {
                                        targets.set(selected_targets(
                                            &settings_root,
                                            settings.targets.as_deref(),
                                        ));
                                        light_background
                                            .set(settings.light_background);
                                        dark_background
                                            .set(settings.dark_background);
                                        use_launcher_icon
                                            .set(settings.use_launcher_icon);
                                        web_placement
                                            .set(settings.web_layout.placement);
                                        web_scale
                                            .set(settings.web_layout.scale_percent);
                                        let image_path = settings
                                            .ios_image_path
                                            .map(PathBuf::from);
                                        ios_image_label.set(
                                    image_path
                                        .as_ref()
                                        .map(|path| {
                                            path.to_string_lossy().into_owned()
                                        })
                                        .unwrap_or_else(|| {
                                            "No custom splash image selected.".into()
                                        }),
                                );
                                        ios_image.set(image_path);
                                    }
                                    Ok(None) => {
                                        targets.set(selected_targets(
                                            &settings_root,
                                            None,
                                        ));
                                        light_background.set("#FFFFFF".into());
                                        dark_background.set(String::new());
                                        use_launcher_icon.set(false);
                                        web_placement.set(
                                            WebSplashLayout::default().placement,
                                        );
                                        web_scale.set(
                                            WebSplashLayout::default().scale_percent,
                                        );
                                        ios_image.set(None);
                                        ios_image_label.set(
                                            "No custom splash image selected."
                                                .into(),
                                        );
                                    }
                                    Err(_) => {}
                                }
                                message.set(
                                    "The previous splash files were restored."
                                        .into(),
                                );
                                refresh.update(|generation| *generation += 1);
                            }
                            Err(error) => message.set(error),
                        }
                    });
                std::thread::spawn(move || send(revert_last_splash(&root)));
            });

        let copy_background = crate::widgets::M3Button::new(|| "Copy Dart color line")
            .kind(crate::widgets::ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .disabled(move || dart_background_snippet(&light_background.get()).is_none())
            .into_view()
        .on_click_stop(move |_| {
            if let Some(snippet) =
                dart_background_snippet(&light_background.get_untracked())
            {
                SystemClipboard::new().put_string(&snippet);
                message.set(
                    "Copied a Dart Scaffold background property; no project files changed."
                        .into(),
                );
            }
        });

        let copy_androidx = crate::widgets::M3Button::new(|| "Copy AndroidX example")
            .kind(crate::widgets::ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
        .on_click_stop(move |_| {
            SystemClipboard::new().put_string(ANDROIDX_KEEP_ON_SCREEN_SNIPPET);
            message.set(
                "Copied an illustrative AndroidX example; add its dependency and replace the readiness placeholder. No project files changed."
                    .into(),
            );
        });

        let body = sparrow_scroll(
            stack((
                label(|| {
                    "Choose platforms to update. Windows, macOS, and Linux templates have no standard splash screen."
                })
                .style(help_text),
                target_picker,
                label(|| {
                    "iOS: keep launch screens static, resemble the first screen, and avoid text; image slots are 1x/2x/3x and aspect-fit."
                })
                .style(move |style| help_text(style).apply_if(!has_ios(), |s| s.hide())),
                label(|| {
                    "Web: an optional PNG appears in the loading overlay and is removed on the first Flutter frame."
                })
                .style(move |style| help_text(style).apply_if(!has_web(), |s| s.hide())),
                stack((
                    label(move || ios_image_label.get())
                        .style(|style| style.flex_grow(1.0_f32).min_width(0.0).text_ellipsis()),
                    browse_splash_image,
                    clear_splash_image,
                ))
                .style(move |style| style.width_full().items_center().gap(8.0).apply_if(!has_ios() && !has_web(), |s| s.hide())),
                stack((
                    label(|| "Web artwork placement").style(help_text),
                    M3RadioGroup::new(web_placement, WebSplashPlacement::ALL)
                        .colors(move || m3_from_config(config))
                        .disabled(move || busy.get())
                        .into_view(),
                    stack((
                        label(|| "Web artwork scale"),
                        dropdown_with_label(
                            web_scale,
                            WebSplashLayout::SCALES,
                            config,
                            |scale| format!("{scale}%"),
                            |_| {},
                        ).disabled(move || busy.get()),
                    )).style(|s| s.items_center().gap(8.0)),
                    label(|| {
                        "The image and loader are placed together. Scaling keeps the image’s proportions and fits it inside the page."
                    }).style(help_text),
                ))
                .style(move |s| {
                    s.width_full().flex_col().gap(6.0).apply_if(
                        !has_web() || ios_image.with(Option::is_none),
                        |s| s.hide(),
                    )
                }),
                label(|| "App hand-off examples (copy only; Sparrow does not edit app code)")
                    .style(|style| help_text(style).font_bold()),
                stack((
                    label(move || {
                        dart_background_snippet(&light_background.get()).unwrap_or_else(|| {
                            "Enter a valid light color to preview the Dart property.".into()
                        })
                    })
                    .style(help_text),
                    copy_background,
                ))
                .style(|s| s.width_full().flex_col().items_start().gap(6.0)),
                stack((
                    label(|| {
                        "AndroidX example: keep the splash only while real startup work remains."
                    })
                    .style(help_text),
                    copy_androidx,
                ))
                .style(move |s| s.width_full().flex_col().items_start().gap(6.0).apply_if(!has_android(), |s| s.hide())),
                crate::widgets::toggle_row(
                    "Use project launcher icon",
                    Some("Center it on Android 11 and earlier; Android 12+ already uses the launcher icon."),
                    use_launcher_icon,
                    |_| {},
                    config,
                )
                .disabled(move || busy.get())
                .style(move |s| s.apply_if(!has_android(), |s| s.hide())),
                stack((
                    label(|| "Light #RRGGBB")
                        .style(|style| style.width(130.0).items_center()),
                    TextField::new(light_background)
                        .colors(move || m3_from_config(config))
                        .placeholder("#FFFFFF")
                        .into_view()
                        .style(|style| style.flex_grow(1.0_f32).min_width(0.0)),
                ))
                .style(|style| style.width_full().height(36.0).items_center().gap(8.0)),
                stack((
                    label(|| "Dark #RRGGBB")
                        .style(|style| style.width(130.0).items_center()),
                    TextField::new(dark_background)
                        .colors(move || m3_from_config(config))
                        .placeholder("Same as light")
                        .into_view()
                        .style(|style| style.flex_grow(1.0_f32).min_width(0.0)),
                ))
                .style(move |style| style.width_full().height(36.0).items_center().gap(8.0).apply_if(!has_android() && !has_web(), |s| s.hide())),
                stack((
                        label(|| "Static splash preview. Android shows the background color.")
                            .style(help_text),
                        dyn_container(
                            move || {
                                plan.with(|plan| {
                                    plan.as_ref().map(|plan| plan.previews.clone()).unwrap_or_default()
                                })
                            },
                            move |previews| {
                                let cards = previews.into_iter().map(|preview| {
                                    let size = preview.size;
                                    stack((
                                        img(move || preview.png.to_vec()).style(move |s| {
                                            s.size(f64::from(size.0), f64::from(size.1))
                                                .border(1.0)
                                                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
                                        }),
                                        label(move || preview.label),
                                    ))
                                    .style(|s| s.flex_col().items_center().gap(4.0))
                                });
                                horizontal_scroll(stack_from_iter(cards).style(|s| s.gap(12.0)))
                            },
                        ),
                        label(move || {
                            plan.with(|plan| plan.as_ref().map(SplashPlan::details).unwrap_or_default())
                        }).style(help_text),
                ))
                .style(move |s| {
                    s.width_full().flex_col().gap(8.0)
                        .apply_if(plan.with(Option::is_none), |s| s.hide())
                }),
            ))
            .style(|s| s.width_full().min_width(0.0).flex_col().gap(12.0)),
        )
        .style(|s| s.width_full().flex_grow(1.0_f32).min_height(0.0));

        stack((
            label(|| "Flutter splash backgrounds")
                .style(|s| s.font_bold().flex_shrink(0.0_f32)),
            body,
            label(move || message.get())
                .style(|s| s.text_ellipsis().flex_shrink(0.0_f32)),
            crate::widgets::action_group((
                crate::widgets::M3Button::new(|| "Close")
                    .kind(crate::widgets::ButtonKind::Outlined)
                    .colors(move || crate::widgets::m3_from_config(config))
                    .disabled(move || busy.get())
                    .into_view()
                    .on_click_stop(move |_| open.set(false)),
                preview,
                revert,
            ))
            .style(|s| {
                s.flex_wrap(floem::taffy::FlexWrap::Wrap)
                    .flex_shrink(0.0_f32)
            }),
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

#[cfg(test)]
mod tests {
    use super::{ANDROIDX_KEEP_ON_SCREEN_SNIPPET, dart_background_snippet};

    #[test]
    fn dart_background_snippet_uses_current_valid_light_color() {
        assert_eq!(
            dart_background_snippet(" #a1B2c3 ").as_deref(),
            Some("backgroundColor: const Color(0xFFA1B2C3),")
        );
    }

    #[test]
    fn dart_background_snippet_rejects_invalid_colors() {
        for color in ["", "#12345", "#1234567", "#GG2233", "123456"] {
            assert!(dart_background_snippet(color).is_none(), "{color}");
        }
    }

    #[test]
    fn androidx_snippet_uses_documented_lifecycle_hook_and_calls_out_placeholder() {
        assert!(ANDROIDX_KEEP_ON_SCREEN_SNIPPET.contains("installSplashScreen()"));
        assert!(
            ANDROIDX_KEEP_ON_SCREEN_SNIPPET
                .contains("super.onCreate(savedInstanceState)")
        );
        assert!(
            ANDROIDX_KEEP_ON_SCREEN_SNIPPET
                .contains("setKeepOnScreenCondition { !isAppReady }")
        );
        assert!(ANDROIDX_KEEP_ON_SCREEN_SNIPPET.contains("Replace isAppReady"));
    }
}
