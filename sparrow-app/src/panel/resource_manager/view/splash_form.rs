//! Preview, apply, and revert for Flutter splash backgrounds.

use crate::{
    config::color::SparrowColor,
    panel::resource_manager::splash_screens::{
        SplashPlan, has_revertible_splash, load_splash_settings,
        preview_splash_plan, revert_last_splash,
    },
    widgets::{TextField, m3_from_config, sparrow_scroll},
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    views::{
        Decorators,
        editor::{core::register::Clipboard, text::SystemClipboard},
        label, stack,
    },
};
use std::{path::PathBuf, rc::Rc};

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

#[derive(Clone, Copy)]
pub(super) struct SplashForm {
    open: RwSignal<bool>,
    light_background: RwSignal<String>,
    dark_background: RwSignal<String>,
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
            plan: create_rw_signal(None),
            busy: create_rw_signal(false),
            can_revert: create_rw_signal(false),
            message: create_rw_signal(String::new()),
        }
    }

    pub(super) fn show(self, root: Option<PathBuf>) {
        self.plan.set(None);
        let message = match root.as_deref() {
            Some(root) => match load_splash_settings(root) {
                Ok(Some(settings)) => {
                    self.light_background.set(settings.light_background);
                    self.dark_background.set(settings.dark_background);
                    "Restored the saved splash colors. Preview before applying."
                        .into()
                }
                Ok(None) => {
                    self.light_background.set("#FFFFFF".into());
                    self.dark_background.set(String::new());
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
            watched_plan.set(None);
        });

        let preview_root = root.clone();
        let project_is_open = preview_root.is_some();
        let preview = crate::widgets::compact_button(
            move || {
                if busy.get() {
                    "Working…"
                } else if plan.with(|plan| plan.is_some()) {
                    "Apply splash"
                } else {
                    "Preview changes"
                }
            },
            crate::widgets::ButtonKind::Primary,
            config,
        )
        .disabled(move || busy.get() || !project_is_open)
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
                                "Splash backgrounds updated. Use Revert to restore the previous files.".into(),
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
            busy.set(true);
            message.set("Preparing a read-only splash preview…".into());
            let requested_light = light.clone();
            let requested_dark = dark.clone();
            let current_light = light_background;
            let current_dark = dark_background;
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<SplashPlan, String>| {
                    busy.set(false);
                    if current_light.get_untracked() != requested_light
                        || current_dark.get_untracked() != requested_dark
                    {
                        message.set(
                            "Color values changed while preparing the preview; review them and preview again."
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
                send(preview_splash_plan(&root, &light, &dark));
            });
        });

        let revert_root = root.clone();
        let revert = crate::widgets::compact_button(
            || "Revert last splash change",
            crate::widgets::ButtonKind::Outlined,
            config,
        )
        .disabled(move || busy.get() || !can_revert.get())
        .on_click_stop(move |_| {
            let Some(root) = revert_root.clone() else {
                return;
            };
            busy.set(true);
            message.set("Restoring previous splash files…".into());
            let send = floem::ext_event::create_ext_action(scope, move |result| {
                busy.set(false);
                match result {
                    Ok(()) => {
                        can_revert.set(false);
                        plan.set(None);
                        message
                            .set("The previous splash files were restored.".into());
                        refresh.update(|generation| *generation += 1);
                    }
                    Err(error) => message.set(error),
                }
            });
            std::thread::spawn(move || send(revert_last_splash(&root)));
        });

        let copy_background = crate::widgets::compact_button(
            || "Copy Dart color line",
            crate::widgets::ButtonKind::Outlined,
            config,
        )
        .disabled(move || dart_background_snippet(&light_background.get()).is_none())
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

        let copy_androidx = crate::widgets::compact_button(
            || "Copy AndroidX example",
            crate::widgets::ButtonKind::Outlined,
            config,
        )
        .on_click_stop(move |_| {
            SystemClipboard::new().put_string(ANDROIDX_KEEP_ON_SCREEN_SNIPPET);
            message.set(
                "Copied an illustrative AndroidX example; add its dependency and replace the readiness placeholder. No project files changed."
                    .into(),
            );
        });

        stack((
            label(|| "Flutter splash backgrounds")
                .style(|style| style.font_bold()),
            label(|| {
                "Requires the verified Android template; also sets the light background for a standard iOS LaunchScreen when present. iOS-only projects, iOS dark colors, Web, desktop, artwork, and flavor/scheme-specific outputs are not supported yet. Preview lists detected platform folders."
            })
            .style(|style| style.text_ellipsis()),
            label(|| "App hand-off examples (copy only; Sparrow does not edit app code)")
                .style(|style| style.font_bold()),
            stack((
                label(move || {
                    dart_background_snippet(&light_background.get()).unwrap_or_else(|| {
                        "Enter a valid light color to preview the Dart property.".into()
                    })
                })
                .style(|style| style.flex_grow(1.0_f32).text_ellipsis()),
                copy_background,
            ))
            .style(|style| style.width_full().items_center().gap(8.0)),
            stack((
                label(|| {
                    "AndroidX example: keep the splash only while real startup work remains."
                })
                .style(|style| style.flex_grow(1.0_f32).text_ellipsis()),
                copy_androidx,
            ))
            .style(|style| style.width_full().items_center().gap(8.0)),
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
                label(|| "Dark #RRGGBB (Android only, optional)")
                    .style(|style| style.width(130.0).items_center()),
                TextField::new(dark_background)
                    .colors(move || m3_from_config(config))
                    .placeholder("Same as light")
                    .into_view()
                    .style(|style| style.flex_grow(1.0_f32).min_width(0.0)),
            ))
            .style(|style| style.width_full().height(36.0).items_center().gap(8.0)),
            sparrow_scroll(label(move || {
                plan.with(|plan| {
                    plan.as_ref()
                        .map(SplashPlan::details)
                        .unwrap_or_default()
                })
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
