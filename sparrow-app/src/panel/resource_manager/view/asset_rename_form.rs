//! Reviewed rename flow for Flutter assets and their resolution variants.

use crate::config::color::SparrowColor;
use crate::panel::resource_manager::{
    AssetImportUndo, AssetRenamePlan, preview_asset_rename,
};
use crate::{
    widgets::{ButtonKind, TextField, m3_from_config, sparrow_scroll, toggle_row},
    window_tab::WindowTabData,
};
use floem::{
    View,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    views::{Decorators, label, stack},
};
use std::{path::PathBuf, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
enum PubGetState {
    Hidden,
    Offer,
    Running,
    Complete,
    Failed,
}

#[derive(Clone, Copy)]
pub(super) struct AssetRenameForm {
    source: RwSignal<Option<PathBuf>>,
    new_stem: RwSignal<String>,
    update_references: RwSignal<bool>,
    plan: RwSignal<Option<AssetRenamePlan>>,
    busy: RwSignal<bool>,
    error: RwSignal<String>,
    pub_get_state: RwSignal<PubGetState>,
}

impl AssetRenameForm {
    pub(super) fn new() -> Self {
        let form = Self {
            source: create_rw_signal(None),
            new_stem: create_rw_signal(String::new()),
            update_references: create_rw_signal(false),
            plan: create_rw_signal(None),
            busy: create_rw_signal(false),
            error: create_rw_signal(String::new()),
            pub_get_state: create_rw_signal(PubGetState::Hidden),
        };
        create_effect(move |_| {
            form.source.get();
            form.new_stem.get();
            form.update_references.get();
            form.plan.set(None);
            form.error.set(String::new());
        });
        form
    }

    pub(super) fn show(self, source: &PathBuf) {
        self.source.set(Some(source.clone()));
        self.new_stem.set(
            source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_string(),
        );
        self.update_references.set(false);
        self.plan.set(None);
        self.error.set(String::new());
        self.pub_get_state.set(PubGetState::Hidden);
    }

    pub(super) fn view(
        self,
        window: Rc<WindowTabData>,
        import: super::ImportForm,
        refresh: RwSignal<u64>,
        scope: Scope,
    ) -> impl View {
        let Self {
            source,
            new_stem,
            update_references,
            plan,
            busy,
            error,
            pub_get_state,
        } = self;
        let config = window.common.config;
        let root = window.workspace.path.clone();

        let pub_get_root = root.clone();
        let start_pub_get = move || {
            let Some(root) = pub_get_root.clone() else {
                error.set(
                    "Open a local Flutter project to resolve its packages.".into(),
                );
                pub_get_state.set(PubGetState::Failed);
                return;
            };
            pub_get_state.set(PubGetState::Running);
            error.set("Running flutter pub get…".into());
            let send =
                floem::ext_event::create_ext_action(
                    scope,
                    move |result| match result {
                        Ok(()) => {
                            error.set(
                                "flutter pub get completed successfully.".into(),
                            );
                            pub_get_state.set(PubGetState::Complete);
                        }
                        Err(message) => {
                            error.set(message);
                            pub_get_state.set(PubGetState::Failed);
                        }
                    },
                );
            crate::dart::run_pub_get(
                &root,
                Some(Box::new(move |result| send(result))),
            );
        };

        let close = move || {
            source.set(None);
            plan.set(None);
            pub_get_state.set(PubGetState::Hidden);
            error.set(String::new());
        };
        let close_from_cancel = close.clone();
        let close_from_success = close.clone();
        let click_window = window.clone();
        let click_root = root.clone();
        let click = move || {
            match pub_get_state.get_untracked() {
                PubGetState::Offer | PubGetState::Failed => {
                    start_pub_get();
                    return;
                }
                PubGetState::Running => return,
                PubGetState::Complete => {
                    close_from_success();
                    return;
                }
                PubGetState::Hidden => {}
            }
            if busy.get_untracked() {
                return;
            }
            let Some(root) = click_root.clone() else {
                error.set(
                    "Open a local Flutter project before renaming assets.".into(),
                );
                return;
            };
            let Some(source_path) = source.get_untracked() else {
                return;
            };
            if let Some(plan) = plan.get_untracked() {
                let dirty_path = plan.changed_paths().into_iter().find(|path| {
                    click_window.main_split.docs.with_untracked(|docs| {
                        docs.get(path).is_some_and(|doc| !doc.is_pristine())
                    })
                });
                if dirty_path.is_some() {
                    error.set(
                        "Save all modified asset, Dart, and pubspec files before applying the rename.".into(),
                    );
                    return;
                }
                let changes_pubspec = plan.changes_pubspec();
                let applying_plan = plan.clone();
                busy.set(true);
                error.set(
                    "Renaming the asset and saving a reversible backup…".into(),
                );
                let completed_window = click_window.clone();
                let send = floem::ext_event::create_ext_action(
                    scope,
                    move |result: Result<AssetImportUndo, String>| {
                        busy.set(false);
                        match result {
                            Ok(undo) => {
                                update_open_documents(
                                    &completed_window,
                                    &applying_plan,
                                );
                                completed_window.file_explorer.reload();
                                refresh
                                    .update(|value| *value = value.wrapping_add(1));
                                import.record_undo(undo);
                                if changes_pubspec {
                                    pub_get_state.set(PubGetState::Offer);
                                    error.set(
                                        "Asset renamed. Run flutter pub get to refresh package resolution, or choose Not now.".into(),
                                    );
                                } else {
                                    close_from_success();
                                }
                            }
                            Err(message) => error.set(message),
                        }
                    },
                );
                std::thread::spawn(move || send(plan.apply()));
            } else {
                busy.set(true);
                error.set("Preparing a read-only rename preview…".into());
                let requested_name = new_stem.get_untracked();
                let expected_name = requested_name.clone();
                let update = update_references.get_untracked();
                let requested_source = source_path.clone();
                let plan_signal = plan;
                let send = floem::ext_event::create_ext_action(
                    scope,
                    move |result: Result<AssetRenamePlan, String>| {
                        busy.set(false);
                        if source.get_untracked().as_ref() != Some(&requested_source)
                            || new_stem.get_untracked() != expected_name
                            || update_references.get_untracked() != update
                        {
                            return;
                        }
                        match result {
                            Ok(plan) => {
                                error.set(String::new());
                                plan_signal.set(Some(plan));
                            }
                            Err(message) => {
                                plan_signal.set(None);
                                error.set(message);
                            }
                        }
                    },
                );
                std::thread::spawn(move || {
                    send(preview_asset_rename(
                        &root,
                        &source_path,
                        &requested_name,
                        update,
                    ));
                });
            }
        };

        stack((
            label(|| "Rename Flutter asset").style(|s| s.font_bold()),
            label(move || {
                source.with(|source| {
                    source.as_ref().map_or_else(
                        || "Choose an asset to rename.".into(),
                        |source| {
                            format!(
                                "{} · extension preserved",
                                source.file_name().unwrap_or_default().to_string_lossy()
                            )
                        },
                    )
                })
            }),
            TextField::new(new_stem)
                .colors(move || m3_from_config(config))
                .placeholder("New filename (without extension)")
                .disabled(move || busy.get()),
            toggle_row(
                "Update matching Dart paths",
                Some("Best-effort literal path matches only; review every proposed edit below."),
                update_references,
                move |value| {
                    if busy.get_untracked() {
                        update_references.set(!value);
                    }
                },
                config,
            ),
            sparrow_scroll(label(move || {
                plan.with(|plan| plan.as_ref().map_or_else(String::new, |plan| plan.details().into()))
            }))
            .style(move |s| s.width_full().max_height(240.0)),
            label(move || error.get()),
            crate::widgets::action_group((
                crate::widgets::M3Button::new(move || match pub_get_state.get() {
                        PubGetState::Offer | PubGetState::Failed => "Not now",
                        PubGetState::Complete => "Close",
                        _ => "Cancel",
                    }).kind(ButtonKind::Outlined).colors(move || crate::widgets::m3_from_config(config)).into_view()
                .disabled(move || busy.get() || pub_get_state.get() == PubGetState::Running)
                .on_click_stop(move |_| close_from_cancel()),
                crate::widgets::M3Button::new(move || match pub_get_state.get() {
                        PubGetState::Offer => "Run flutter pub get",
                        PubGetState::Running => "Resolving dependencies…",
                        PubGetState::Complete => "Close",
                        PubGetState::Failed => "Retry flutter pub get",
                        PubGetState::Hidden => {
                            if busy.get() {
                                "Working…"
                            } else if plan.get().is_some() {
                                "Apply rename"
                            } else {
                                "Preview rename"
                            }
                        }
                    }).kind(ButtonKind::Primary).colors(move || crate::widgets::m3_from_config(config)).into_view()
                .disabled(move || busy.get() || pub_get_state.get() == PubGetState::Running)
                .on_click_stop(move |_| click()),
            )),
        ))
        .style(move |s| {
            s.absolute()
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
                .z_index(60)
                .apply_if(source.with(|source| source.is_none()), |s| s.hide())
        })
    }
}

fn update_open_documents(window: &WindowTabData, plan: &AssetRenamePlan) {
    for (old_path, new_path) in plan.moved_paths() {
        let editors = window.main_split.editors.with_editors_untracked(|items| {
            items
                .values()
                .filter(|editor| {
                    editor
                        .doc()
                        .content
                        .with_untracked(|content| content.path() == Some(&old_path))
                })
                .cloned()
                .collect::<Vec<_>>()
        });
        if !editors.is_empty() {
            let (doc, _) = window.main_split.get_doc(new_path, None);
            for editor in editors {
                editor.update_doc(doc.clone());
            }
        }
        window.main_split.docs.update(|docs| {
            docs.remove(&old_path);
        });
    }
    for (path, text) in plan.text_updates() {
        window.main_split.docs.with_untracked(|docs| {
            if let Some(doc) = docs.get(&path)
                && doc.is_pristine()
            {
                doc.reload(lapce_xi_rope::Rope::from(text), true);
            }
        });
    }
}
