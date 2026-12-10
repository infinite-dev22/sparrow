//! Provider connection, model discovery, and repository preferences for AI.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use floem::{
    IntoView, View,
    ext_event::create_ext_action,
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith},
    style::{Style, TextOverflow},
    views::{
        Decorators, dyn_container,
        editor::{core::register::Clipboard, text::SystemClipboard},
        empty, label, stack,
    },
};
use zeroize::Zeroizing;

use crate::{
    ai_commit::{
        openrouter, providers::Provider, repository_ai_enabled,
        set_repository_ai_enabled, test_cloud_connection,
    },
    config::{SparrowConfig, color::SparrowColor},
    widgets::{ButtonKind, M3Button, m3_from_config, modal_focus::ModalFocus},
};

use super::{Edit, Pending, Type};

pub(super) fn model_discovery(
    config: ReadSignal<Arc<SparrowConfig>>,
    keyboard: ModalFocus,
    pending: RwSignal<Pending>,
    epoch: RwSignal<usize>,
) -> impl View {
    let scope = Scope::current();
    let models = scope.create_rw_signal(Vec::<String>::new());
    let busy = scope.create_rw_signal(false);
    let status = scope.create_rw_signal(String::new());
    let target = move || {
        let settings = &config.get().ai_commit;
        (Provider::configured(settings), settings.base_url.clone())
    };
    scope.create_effect(move |_| {
        let _ = target();
        models.set(Vec::new());
        status.set(String::new());
    });
    let model_setting = move || {
        let config = config.get();
        let choice = &config.ai_commit;
        let (field, saved) = if choice.provider == "ollama" {
            ("model", &choice.model)
        } else {
            ("cloud-model", &choice.cloud_model)
        };
        (("ai-commit".to_owned(), field.to_owned()), saved.clone())
    };
    let refresh = keyboard.control(
        M3Button::new(|| "Refresh models")
            .kind(ButtonKind::Outlined)
            .colors(move || m3_from_config(config))
            .disabled(move || busy.get())
            .into_view()
            .on_click_stop(move |_| {
                let (provider, local_url) = target();
                let provider = match provider {
                    Ok(provider) => provider,
                    Err(error) => {
                        status.set(error);
                        return;
                    }
                };
                busy.set(true);
                status.set("Refreshing models…".into());
                let requested = (Ok(provider.clone()), local_url.clone());
                let done = create_ext_action(
                    scope,
                    move |result: Result<Vec<String>, String>| {
                        busy.set(false);
                        if target() != requested {
                            return;
                        }
                        match result {
                            Ok(found) => {
                                status.set(if found.is_empty() {
                                    "The provider returned no models.".into()
                                } else {
                                    String::new()
                                });
                                models.set(found);
                            }
                            Err(error) => status.set(error),
                        }
                    },
                );
                thread::spawn(move || done(provider.discover_models(&local_url)));
            }),
    );
    let picker = dyn_container(
        move || models.get(),
        move |models| {
            if models.is_empty() {
                return empty().into_any();
            }
            keyboard
                .control(crate::widgets::dropdown::controlled_dropdown_with_label(
                    move || {
                        let (key, saved) = model_setting();
                        pending.with(|edits| {
                            edits.get(&key).map_or(saved, |edit| edit.raw.clone())
                        })
                    },
                    models,
                    config,
                    |model| model.clone(),
                    move |model| {
                        let (key, saved) = model_setting();
                        pending.update(|edits| {
                            if model == saved {
                                edits.remove(&key);
                            } else {
                                edits.insert(
                                    key,
                                    Edit {
                                        raw: model,
                                        kind: Type::String,
                                    },
                                );
                            }
                        });
                        epoch.update(|epoch| *epoch += 1);
                    },
                ))
                .style(|s| s.max_width_full().width(300.0))
                .into_any()
        },
    );

    stack((
        super::form::section_title("Model discovery", config),
        label(|| "Apply provider or endpoint changes before refreshing models.")
            .style(|s| s.width_full().text_overflow(TextOverflow::Wrap)),
        stack((refresh, picker)).style(|s| {
            s.width_full()
                .items_center()
                .gap(8.0)
                .flex_wrap(floem::taffy::FlexWrap::Wrap)
        }),
        status_label(config, status),
    ))
    .style(|s| s.flex_col().width_full().gap(6.0))
}

pub(super) fn repository(
    config: ReadSignal<Arc<SparrowConfig>>,
    root: Option<PathBuf>,
    repository_enabled: RwSignal<bool>,
) -> impl View {
    let scope = Scope::current();
    let enabled = scope.create_rw_signal(None::<bool>);
    let busy = scope.create_rw_signal(root.is_some());
    let status = scope.create_rw_signal(String::new());
    if let Some(root) = root.clone() {
        let done = create_ext_action(scope, move |result: Result<bool, String>| {
            busy.set(false);
            match result {
                Ok(value) => {
                    enabled.set(Some(value));
                    repository_enabled.set(value);
                }
                Err(error) => status.set(error),
            }
        });
        thread::spawn(move || done(repository_ai_enabled(&root)));
    }
    let available = root.is_some();
    let toggle = M3Button::new(move || {
        if enabled.get() == Some(false) {
            "Enable AI for this repository"
        } else {
            "Disable AI for this repository"
        }
    })
    .kind(ButtonKind::Outlined)
    .colors(move || m3_from_config(config))
    .disabled(move || busy.get() || enabled.get().is_none())
    .into_view()
    .on_click_stop(move |_| {
        let (Some(root), Some(current)) = (root.clone(), enabled.get_untracked())
        else {
            return;
        };
        busy.set(true);
        let done = create_ext_action(scope, move |result: Result<bool, String>| {
            busy.set(false);
            match result {
                Ok(value) => {
                    enabled.set(Some(value));
                    repository_enabled.set(value);
                    status.set(String::new());
                }
                Err(error) => status.set(error),
            }
        });
        thread::spawn(move || {
            // Read again in case another Settings window changed the preference.
            done(repository_ai_enabled(&root).and_then(|value| {
                let next = if value == current { !current } else { value };
                set_repository_ai_enabled(&root, next).map(|_| next)
            }));
        });
    });
    stack((
        super::form::section_title("Repository preference", config),
        label(|| "This setting takes effect immediately and is stored in the repository’s local Git config.")
            .style(|s| s.width_full().text_overflow(TextOverflow::Wrap)),
        toggle.style(|s| s.align_self(floem::taffy::AlignSelf::Start)),
        status_label(config, status),
    ))
    .style(move |s| s.flex_col().width_full().gap(6.0).apply_if(!available, |s| s.hide()))
}

fn status_label(
    config: ReadSignal<Arc<SparrowConfig>>,
    status: RwSignal<String>,
) -> impl View {
    label(move || status.get()).style(move |s| {
        s.width_full()
            .min_width(0.0)
            .text_overflow(TextOverflow::Wrap)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
            .apply_if(status.with(String::is_empty), |s| s.hide())
    })
}

pub(super) fn view(config: ReadSignal<Arc<SparrowConfig>>) -> impl View {
    let scope = Scope::current();
    let status = scope.create_rw_signal(String::new());
    let busy = scope.create_rw_signal(false);
    let manual_session = scope.create_rw_signal(None::<openrouter::ManualSession>);
    let auto_cancel = scope.create_rw_signal(None::<Arc<AtomicBool>>);
    let is_openrouter = move || config.get().ai_commit.provider == "openrouter";
    let endpoint = move || {
        Provider::configured(&config.get().ai_commit)
            .ok()
            .and_then(|provider| provider.cloud_endpoint())
    };
    let button = move |caption: &'static str, kind| {
        M3Button::new(move || caption)
            .kind(kind)
            .colors(move || m3_from_config(config))
            .disabled(move || busy.get() || endpoint().is_none())
            .into_view()
            .style(|s| s.height(28.0).padding_horiz(10.0).flex_shrink(0.0_f32))
    };
    let run = move |action: Box<
        dyn FnOnce() -> Result<&'static str, String> + Send,
    >| {
        busy.set(true);
        status.set("Working…".into());
        let done =
            create_ext_action(scope, move |result: Result<&'static str, String>| {
                busy.set(false);
                status.set(result.map_or_else(|error| error, str::to_owned));
            });
        thread::spawn(move || done(action()));
    };
    let save = button("Paste and save API key", ButtonKind::Primary)
        .on_click_stop(move |_| {
            let Some(target) = endpoint() else { return };
            let Some(key) = SystemClipboard::new().get_string().map(Zeroizing::new)
            else {
                status.set("Copy an API key first.".into());
                return;
            };
            run(Box::new(move || {
                target.save_key(key.trim())?;
                Ok("API key saved in the OS credential store.")
            }));
        })
        .style(move |s| s.apply_if(is_openrouter(), |s| s.hide()));
    let connect = button("Connect OpenRouter", ButtonKind::Primary)
        .on_click_stop(move |_| {
            let Some(target) = endpoint() else { return };
            let cancelled = Arc::new(AtomicBool::new(false));
            auto_cancel.set(Some(cancelled.clone()));
            busy.set(true);
            status.set("Waiting for OpenRouter authorization in the browser…".into());
            let done = create_ext_action(
                scope,
                move |result: Result<&'static str, String>| {
                    busy.set(false);
                    auto_cancel.set(None);
                    status.set(result.map_or_else(|error| error, str::to_owned));
                },
            );
            thread::spawn(move || {
                let result = openrouter::connect_with_callback(&target, cancelled)
                    .map(|()| "OpenRouter connected; its key is stored in the OS credential store.");
                done(result);
            });
        })
        .style(move |s| s.apply_if(!is_openrouter(), |s| s.hide()));
    let cancel = M3Button::new(|| "Cancel authorization")
        .kind(ButtonKind::Plain)
        .colors(move || m3_from_config(config))
        .disabled(move || auto_cancel.get().is_none())
        .into_view()
        .style(move |s| {
            s.height(28.0)
                .padding_horiz(10.0)
                .flex_shrink(0.0_f32)
                .apply_if(!is_openrouter() || auto_cancel.get().is_none(), |s| {
                    s.hide()
                })
        })
        .on_click_stop(move |_| {
            if let Some(cancelled) = auto_cancel.get_untracked() {
                cancelled.store(true, Ordering::Relaxed);
                status.set("Cancelling OpenRouter authorization…".into());
            }
        });
    let manual = button("Use copy-code flow", ButtonKind::Outlined)
        .on_click_stop(move |_| {
            let Ok((session, url)) = openrouter::manual_authorization() else {
                status.set("Unable to prepare OpenRouter authorization.".into());
                return;
            };
            if open::that(url.as_str()).is_err() {
                status.set("Unable to open OpenRouter in the default browser.".into());
                return;
            }
            manual_session.set(Some(session));
            status.set(
                "Complete authorization, copy the displayed code, then exchange it here.".into(),
            );
        })
        .style(move |s| s.apply_if(!is_openrouter(), |s| s.hide()));
    let exchange = M3Button::new(|| "Exchange copied code")
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .disabled(move || {
            busy.get() || !is_openrouter() || manual_session.get().is_none()
        })
        .into_view()
        .style(|s| s.height(28.0).padding_horiz(10.0).flex_shrink(0.0_f32))
        .on_click_stop(move |_| {
            let Some(code) = SystemClipboard::new().get_string().map(Zeroizing::new)
            else {
                status.set("Copy the OpenRouter authorization code first.".into());
                return;
            };
            let Some(session) = manual_session.get_untracked() else {
                status.set("Start a new OpenRouter copy-code flow first.".into());
                return;
            };
            let Some(target) = endpoint() else { return };
            manual_session.set(None);
            run(Box::new(move || {
                openrouter::exchange_manual_code(&target, &session, &code)?;
                Ok("OpenRouter connected; its key is stored in the OS credential store.")
            }));
        });
    let test =
        button("Test connection", ButtonKind::Outlined).on_click_stop(move |_| {
            let settings = config.get_untracked();
            let Ok(provider) = Provider::configured(&settings.ai_commit) else {
                return;
            };
            let Some(target) = provider.cloud_endpoint() else {
                return;
            };
            let model = settings.ai_commit.cloud_model.clone();
            if model.trim().is_empty() || !provider.accepts_model(&model) {
                status.set(
                    "Choose and apply a model before testing the connection.".into(),
                );
                return;
            }
            run(Box::new(move || {
                test_cloud_connection(&target, &model)?;
                Ok("The provider returned a completion.")
            }));
        });
    let remove =
        button("Remove saved key", ButtonKind::Plain).on_click_stop(move |_| {
            let Some(target) = endpoint() else { return };
            run(Box::new(move || {
                target.remove_key()?;
                Ok("Removed the saved key from Sparrow.")
            }));
        });

    stack((
        label(move || {
            if is_openrouter() {
                "OpenRouter connection"
            } else {
                "API key connection"
            }
        })
        .style(|s| s.font_bold()),
        label(move || endpoint().map_or_else(
            || "Apply a provider and a valid HTTPS endpoint.".into(),
            |target| target.label().to_owned(),
        ))
        .style(|s| s.text_ellipsis().width_full().min_width(0.0)),
        label(move || {
            if is_openrouter() {
                "Connect with PKCE in your browser. The exchanged key is stored in the OS credential store; testing may use provider credits."
            } else {
                "Sparrow stores the pasted key in the OS credential store. Testing sends a short prompt and may use provider credits."
            }
        })
            .style(|s| s.width_full().min_width(0.0).text_overflow(TextOverflow::Wrap)),
        stack((connect, cancel, manual, exchange, save, test, remove)).style(|s: Style| {
            s.width_full().min_width(0.0).gap(6.0).items_center()
                .flex_wrap(floem::taffy::FlexWrap::Wrap)
        }),
        label(move || status.get()).style(move |s| {
            s.width_full().min_width(0.0).text_overflow(TextOverflow::Wrap)
                .apply_if(status.get().is_empty(), |s| s.hide())
                .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
        }),
    ))
    .style(move |s| {
        let settings = config.get();
        s.flex_col().gap(8.0).width_full().min_width(0.0).padding(10.0)
            .border(1.0).border_radius(6.0)
            .border_color(settings.color(SparrowColor::SPARROW_BORDER))
            .apply_if(!matches!(settings.ai_commit.provider.as_str(), "gemini" | "openrouter" | "compatible"), |s| s.hide())
    })
}
