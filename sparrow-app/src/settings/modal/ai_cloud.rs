//! Explicit setup and credential actions for cloud commit-message providers.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use floem::{
    View,
    ext_event::create_ext_action,
    reactive::{ReadSignal, Scope, SignalGet, SignalUpdate},
    views::{
        Decorators,
        editor::{core::register::Clipboard, text::SystemClipboard},
        label, stack,
    },
};
use zeroize::Zeroizing;

use crate::{
    ai_commit::{
        openrouter::{self, Authorization},
        providers::Provider,
        test_cloud_connection,
    },
    config::{SparrowConfig, color::SparrowColor},
    widgets::{ButtonKind, M3Button, m3_from_config},
};

pub(super) fn view(config: ReadSignal<Arc<SparrowConfig>>) -> impl View {
    let scope = Scope::current();
    let status = scope.create_rw_signal(String::new());
    let busy = scope.create_rw_signal(false);
    let waiting_for_code = scope.create_rw_signal(false);
    let authorization = Rc::new(RefCell::new(None::<Authorization>));
    let cancellation = Rc::new(RefCell::new(None::<Arc<AtomicBool>>));
    let cloud = move || Provider::configured(&config.get().ai_commit).ok();
    let openrouter_selected = move || cloud().is_some_and(|provider| provider.uses_openrouter());
    let button = move |caption: &'static str| {
        M3Button::new(move || caption)
            .kind(ButtonKind::Outlined)
            .colors(move || m3_from_config(config))
            .into_view()
    };

    let browser_cancel = cancellation.clone();
    let sign_in = button("Sign in to OpenRouter")
        .disabled(move || busy.get() || waiting_for_code.get())
        .on_click_stop(move |_| {
            if !openrouter_selected() || busy.get_untracked() {
                return;
            }
            let cancelled = Arc::new(AtomicBool::new(false));
            *browser_cancel.borrow_mut() = Some(cancelled.clone());
            busy.set(true);
            status.set("Complete authorization in your browser.".into());
            let browser_cancel = browser_cancel.clone();
            let done = create_ext_action(scope, move |result| {
                browser_cancel.borrow_mut().take();
                busy.set(false);
                finish(
                    status,
                    result,
                    "OpenRouter key saved in the OS credential store.",
                );
            });
            thread::spawn(move || {
                done(openrouter::sign_in_with_loopback(&cancelled))
            });
        });
    let manual_auth = authorization.clone();
    let manual_cancel = cancellation.clone();
    let use_code = button("Enter browser code")
        .disabled(move || busy.get() || waiting_for_code.get())
        .on_click_stop(move |_| {
            if !openrouter_selected() || busy.get_untracked() {
                return;
            }
            let cancelled = Arc::new(AtomicBool::new(false));
            *manual_cancel.borrow_mut() = Some(cancelled.clone());
            busy.set(true);
            let manual_auth = manual_auth.clone();
            let manual_cancel = manual_cancel.clone();
            let is_cancelled = cancelled.clone();
            let done = create_ext_action(scope, move |result: Result<Authorization, String>| {
                manual_cancel.borrow_mut().take();
                busy.set(false);
                if is_cancelled.load(Ordering::Acquire) {
                    status.set("OpenRouter sign-in cancelled.".into());
                    return;
                }
                match result {
                    Ok(request) => {
                        *manual_auth.borrow_mut() = Some(request);
                        waiting_for_code.set(true);
                        status.set("Authorize in your browser, then paste the displayed code here.".into());
                    }
                    Err(error) => status.set(error),
                }
            });
            thread::spawn(move || {
                done(Authorization::new().and_then(|request| {
                    if cancelled.load(Ordering::Acquire) {
                        return Err("OpenRouter sign-in cancelled.".into());
                    }
                    open::that_detached(request.browser_url(None).as_str())
                        .map_err(|_| "Could not open your default browser. You can paste an API key instead.".to_owned())?;
                    Ok(request)
                }));
            });
        });

    let save_authorization = authorization.clone();
    let save_cancellation = cancellation.clone();
    let save = M3Button::new(move || {
        if waiting_for_code.get() {
            "Paste and exchange code"
        } else {
            "Paste and save API key"
        }
    })
    .kind(ButtonKind::Primary)
    .colors(move || m3_from_config(config))
    .into_view()
    .disabled(move || busy.get())
    .on_click_stop(move |_| {
        if busy.get_untracked() {
            return;
        }
        let Some(endpoint) = cloud().and_then(|provider| provider.cloud_endpoint())
        else {
            return;
        };
        if waiting_for_code.get_untracked() && !openrouter_selected() {
            status.set(
                "Return to OpenRouter settings to finish entering the code.".into(),
            );
            return;
        }
        let Some(value) = SystemClipboard::new().get_string().map(Zeroizing::new)
        else {
            status.set("Copy the API key or browser code, then try again.".into());
            return;
        };
        if value.trim().is_empty() {
            status.set("The clipboard has no API key or browser code.".into());
            return;
        }
        let request = save_authorization.borrow_mut().take();
        waiting_for_code.set(false);
        let cancelled = Arc::new(AtomicBool::new(false));
        *save_cancellation.borrow_mut() = Some(cancelled.clone());
        busy.set(true);
        status.set("Saving the credential…".into());
        let save_cancellation = save_cancellation.clone();
        let done = create_ext_action(scope, move |result| {
            save_cancellation.borrow_mut().take();
            busy.set(false);
            finish(
                status,
                result,
                "Key saved for this endpoint in the OS credential store.",
            );
        });
        thread::spawn(move || {
            done(if let Some(request) = request {
                request.exchange(Zeroizing::new(value.trim().to_owned()), &cancelled)
            } else {
                endpoint.save_key(value.trim())
            });
        });
    });

    let remove = button("Remove saved key")
        .disabled(move || busy.get() || waiting_for_code.get())
        .on_click_stop(move |_| {
            let Some(endpoint) =
                cloud().and_then(|provider| provider.cloud_endpoint())
            else {
                return;
            };
            busy.set(true);
            let done = create_ext_action(scope, move |result| {
                busy.set(false);
                finish(
                    status,
                    result,
                    "Key removed from Sparrow. Revoke it at the provider if needed.",
                );
            });
            thread::spawn(move || done(endpoint.remove_key()));
        });
    let test = button("Test connection")
        .disabled(move || busy.get() || waiting_for_code.get())
        .on_click_stop(move |_| {
            let settings = config.get_untracked();
            let Ok(provider) = Provider::configured(&settings.ai_commit) else {
                return;
            };
            let Some(endpoint) = provider.cloud_endpoint() else {
                return;
            };
            let model = settings.ai_commit.cloud_model.clone();
            if !provider.accepts_model(&model) {
                status.set("Choose a model for the selected family. Use Refresh models in Commit to find matching IDs.".into());
                return;
            }
            busy.set(true);
            status.set("Sending a connection check without project content…".into());
            let done = create_ext_action(scope, move |result| {
                busy.set(false);
                finish(status, result, "The provider returned a completion.");
            });
            thread::spawn(move || done(test_cloud_connection(&endpoint, &model)));
        });
    let cancel_auth = authorization.clone();
    let cancel_cancellation = cancellation.clone();
    let cancel = button("Cancel sign-in")
        .on_click_stop(move |_| {
            if let Some(cancelled) = cancel_cancellation.borrow().as_ref() {
                cancelled.store(true, Ordering::Release);
            }
            cancel_auth.borrow_mut().take();
            waiting_for_code.set(false);
            status.set("OpenRouter sign-in cancelled.".into());
        })
        .style(move |s| {
            s.apply_if(
                !openrouter_selected() || (!busy.get() && !waiting_for_code.get()),
                |s| s.hide(),
            )
        });
    let terms = button("OpenRouter terms").on_click_stop(move |_| {
        if open::that_detached("https://openrouter.ai/terms").is_err() {
            status.set("Could not open your default browser.".into());
        }
    });

    stack((
        label(|| "Cloud provider credentials").style(|s| s.font_bold()),
        label(move || cloud().and_then(|provider| provider.cloud_endpoint())
            .map(|endpoint| format!("Saved endpoint {}", endpoint.label()))
            .unwrap_or_else(|| "Apply a cloud provider and API base URL to configure its credentials.".into()))
            .style(|s| s.text_ellipsis().width_full()),
        label(|| "Cloud generation sends the reviewed diff only after you approve it in Commit. A connection check sends a short test prompt and can use provider credits.")
            .style(|s| s.width_full()),
        label(|| "Sign in to your OpenRouter account to use these models. One key works across all five families.")
            .style(move |s| s.width_full().apply_if(!openrouter_selected(), |s| s.hide())),
        stack((sign_in, use_code, terms)).style(move |s| {
            s.gap(8.0).flex_wrap(floem::taffy::FlexWrap::Wrap)
                .apply_if(!openrouter_selected(), |s| s.hide())
        }),
        label(|| "Paste reads the clipboard when clicked. The key or authorization code is never displayed."),
        stack((save, test, remove, cancel))
            .style(|s| s.gap(8.0).flex_wrap(floem::taffy::FlexWrap::Wrap)),
        label(move || status.get()).style(move |s| {
            s.width_full().color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
        }),
    ))
    .style(move |s| {
        s.flex_col().gap(8.0).width_full().apply_if(cloud() == Some(Provider::Ollama), |s| s.hide())
    })
    .on_cleanup(move || {
        if let Some(cancelled) = cancellation.borrow().as_ref() {
            cancelled.store(true, Ordering::Release);
        }
        authorization.borrow_mut().take();
    })
}

fn finish(
    status: floem::reactive::RwSignal<String>,
    result: Result<(), String>,
    success: &str,
) {
    status.set(result.map_or_else(|error| error, |_| success.to_owned()));
}
