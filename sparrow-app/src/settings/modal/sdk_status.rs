use std::{path::PathBuf, rc::Rc, sync::Arc, thread};

use floem::{
    View,
    ext_event::create_ext_action,
    reactive::{ReadSignal, Scope, SignalGet, SignalUpdate, SignalWith},
    views::{Decorators, label, stack},
};

use crate::config::SparrowConfig;

use super::catalog::Page;
use super::form;

#[derive(Clone)]
struct SdkStatus {
    summary: String,
    path: String,
}

fn discover(page: Page, workspace: Option<&PathBuf>) -> SdkStatus {
    match page {
        Page::Dart => {
            match crate::dart::sdk::find_dart_sdk(workspace.map(PathBuf::as_path)) {
                Some(sdk) => SdkStatus {
                    summary: format!(
                        "Dart {} ({})",
                        sdk.version.as_deref().unwrap_or("version unavailable"),
                        if sdk.is_from_flutter {
                            "bundled with Flutter"
                        } else {
                            "standalone SDK"
                        }
                    ),
                    path: sdk.dart_bin.display().to_string(),
                },
                None => SdkStatus {
                    summary: "No Dart SDK was detected.".into(),
                    path: String::new(),
                },
            }
        }
        Page::Flutter => {
            match crate::dart::sdk::find_flutter_sdk(workspace.map(PathBuf::as_path))
            {
                Some(sdk) => SdkStatus {
                    summary: format!(
                        "Flutter {} ({})",
                        sdk.version.as_deref().unwrap_or("version unavailable"),
                        sdk.channel.as_deref().unwrap_or("channel unknown")
                    ),
                    path: sdk.root.display().to_string(),
                },
                None => SdkStatus {
                    summary: "No Flutter SDK was detected.".into(),
                    path: String::new(),
                },
            }
        }
        _ => unreachable!("SDK status is only used on Dart and Flutter pages"),
    }
}

pub(super) fn view(
    page: Page,
    config: ReadSignal<Arc<SparrowConfig>>,
    visible_page: impl Fn() -> Page + 'static,
    workspace: Option<PathBuf>,
) -> impl View {
    let scope = Scope::current();
    let visible_page = Rc::new(visible_page);
    let summary =
        scope.create_rw_signal("SDK status has not been checked.".to_string());
    let path = scope.create_rw_signal(String::new());

    let detection_page = visible_page.clone();
    scope.create_effect(move |_| {
        let _ = config.get();
        if detection_page() != page {
            return;
        }
        summary.set("Checking SDK…".into());
        path.set(String::new());
        let send = create_ext_action(scope, move |result: SdkStatus| {
            summary.set(result.summary);
            path.set(result.path);
        });
        let workspace = workspace.clone();
        thread::spawn(move || send(discover(page, workspace.as_ref())));
    });

    let current_page = visible_page.clone();
    stack((
        form::section_title("Detected SDK", config),
        label(move || summary.get()).style(|s| s.width_full().min_width(0)),
        label(move || path.get()).style(move |s| {
            s.width_full()
                .min_width(0)
                .text_ellipsis()
                .apply_if(path.with(String::is_empty), |s| s.hide())
        }),
    ))
    .style(move |s| {
        s.flex_col()
            .width_full()
            .min_width(0)
            .gap(4.0)
            .apply_if(current_page() != page, |s| s.hide())
    })
}
