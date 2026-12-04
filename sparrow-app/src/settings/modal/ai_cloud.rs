//! API key setup for cloud commit-message providers.

use std::{sync::Arc, thread};

use floem::{
    View,
    ext_event::create_ext_action,
    reactive::{ReadSignal, Scope, SignalGet, SignalUpdate},
    style::{Style, TextOverflow},
    views::{
        Decorators,
        editor::{core::register::Clipboard, text::SystemClipboard},
        label, stack,
    },
};
use zeroize::Zeroizing;

use crate::{
    ai_commit::{providers::Provider, test_cloud_connection},
    config::{SparrowConfig, color::SparrowColor},
    widgets::{ButtonKind, M3Button, m3_from_config},
};

pub(super) fn view(config: ReadSignal<Arc<SparrowConfig>>) -> impl View {
    let scope = Scope::current();
    let status = scope.create_rw_signal(String::new());
    let busy = scope.create_rw_signal(false);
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
    let run = move |action: Box<dyn FnOnce() -> Result<&'static str, String> + Send>| {
        busy.set(true);
        status.set("Working…".into());
        let done = create_ext_action(scope, move |result: Result<&'static str, String>| {
            busy.set(false);
            status.set(result.map_or_else(|error| error, str::to_owned));
        });
        thread::spawn(move || done(action()));
    };
    let save = button("Paste and save API key", ButtonKind::Primary)
        .on_click_stop(move |_| {
            let Some(target) = endpoint() else { return };
            let Some(key) = SystemClipboard::new().get_string().map(Zeroizing::new) else {
                status.set("Copy an API key first.".into());
                return;
            };
            run(Box::new(move || {
                target.save_key(key.trim())?;
                Ok("API key saved in the OS credential store.")
            }));
        });
    let test = button("Test connection", ButtonKind::Outlined)
        .on_click_stop(move |_| {
            let settings = config.get_untracked();
            let Ok(provider) = Provider::configured(&settings.ai_commit) else { return };
            let Some(target) = provider.cloud_endpoint() else { return };
            let model = settings.ai_commit.cloud_model.clone();
            if model.trim().is_empty() || !provider.accepts_model(&model) {
                status.set("Use Refresh models in Commit to choose a model first.".into());
                return;
            }
            run(Box::new(move || {
                test_cloud_connection(&target, &model)?;
                Ok("The provider returned a completion.")
            }));
        });
    let remove = button("Remove saved key", ButtonKind::Plain)
        .on_click_stop(move |_| {
            let Some(target) = endpoint() else { return };
            run(Box::new(move || {
                target.remove_key()?;
                Ok("Removed the saved key from Sparrow.")
            }));
        });

    stack((
        label(|| "API key connection").style(|s| s.font_bold()),
        label(move || endpoint().map_or_else(
            || "Apply a provider and a valid HTTPS endpoint.".into(),
            |target| target.label().to_owned(),
        ))
        .style(|s| s.text_ellipsis().width_full().min_width(0.0)),
        label(|| "Sparrow stores the pasted key in the OS credential store. Testing sends a short prompt and may use provider credits.")
            .style(|s| s.width_full().min_width(0.0).text_overflow(TextOverflow::Wrap)),
        stack((save, test, remove)).style(|s: Style| {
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
            .apply_if(!matches!(settings.ai_commit.provider.as_str(), "gemini" | "compatible"), |s| s.hide())
    })
}
