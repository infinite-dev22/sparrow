//! Reviewed deletion for Flutter assets and their resolution variants.

use crate::config::color::SparrowColor;
use crate::panel::resource_manager::{
    AssetDeletePlan, AssetImportUndo, preview_asset_delete,
};
use crate::{
    widgets::{ButtonKind, sparrow_scroll, toggle_row},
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
pub(super) struct DeleteForm {
    open: RwSignal<bool>,
    source: RwSignal<Option<PathBuf>>,
    remove_manifest_entry: RwSignal<bool>,
    preview: RwSignal<String>,
    pending_plan: RwSignal<Option<AssetDeletePlan>>,
    previewing: RwSignal<bool>,
    deleting: RwSignal<bool>,
    generation: RwSignal<u64>,
    error: RwSignal<String>,
    pub_get_state: RwSignal<PubGetState>,
}

impl DeleteForm {
    pub(super) fn new() -> Self {
        Self {
            open: create_rw_signal(false),
            source: create_rw_signal(None),
            remove_manifest_entry: create_rw_signal(false),
            preview: create_rw_signal(String::new()),
            pending_plan: create_rw_signal(None),
            previewing: create_rw_signal(false),
            deleting: create_rw_signal(false),
            generation: create_rw_signal(0),
            error: create_rw_signal(String::new()),
            pub_get_state: create_rw_signal(PubGetState::Hidden),
        }
    }

    pub(super) fn show(self, source: &PathBuf) {
        self.source.set(Some(source.clone()));
        self.remove_manifest_entry.set(false);
        self.preview.set(String::new());
        self.pending_plan.set(None);
        self.error.set(String::new());
        self.pub_get_state.set(PubGetState::Hidden);
        self.open.set(true);
    }

    pub(super) fn view(
        self,
        window: Rc<WindowTabData>,
        root: Option<PathBuf>,
        import: super::ImportForm,
        refresh: RwSignal<u64>,
        scope: Scope,
    ) -> impl View {
        let Self {
            open,
            source,
            remove_manifest_entry,
            preview,
            pending_plan,
            previewing,
            deleting,
            generation,
            error,
            pub_get_state,
        } = self;
        let config = window.common.config;

        let preview_source = source;
        let preview_root = root.clone();
        create_effect(move |_| {
            let Some(source_path) = preview_source.get() else {
                return;
            };
            let remove_entry = remove_manifest_entry.get();
            generation.update(|value| *value = value.wrapping_add(1));
            let requested_generation = generation.get_untracked();
            previewing.set(true);
            pending_plan.set(None);
            preview.set(String::new());
            error.set("Preparing a read-only deletion preview…".into());
            let Some(root) = preview_root.clone() else {
                previewing.set(false);
                error.set("Open a local Flutter project to delete assets.".into());
                return;
            };
            let current_generation = generation;
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<AssetDeletePlan, String>| {
                    if current_generation.get_untracked() != requested_generation {
                        return;
                    }
                    previewing.set(false);
                    match result {
                        Ok(plan) => {
                            preview.set(plan.details().into());
                            pending_plan.set(Some(plan));
                            error.set(String::new());
                        }
                        Err(message) => {
                            pending_plan.set(None);
                            error.set(message);
                        }
                    }
                },
            );
            std::thread::spawn(move || {
                send(preview_asset_delete(&root, &source_path, remove_entry));
            });
        });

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

        let remove_description =
            "Remove only an exact file entry; folder declarations are preserved.";
        let remove_toggle = toggle_row(
            "Also remove exact pubspec.yaml entry",
            Some(remove_description),
            remove_manifest_entry,
            |_| {},
            config,
        )
        .style(move |s| {
            s.apply_if(
                !pending_plan.with(|plan| {
                    plan.as_ref()
                        .is_some_and(AssetDeletePlan::has_manifest_entry)
                }),
                |s| s.hide(),
            )
        });

        let close = move || {
            open.set(false);
            source.set(None);
            pending_plan.set(None);
            pub_get_state.set(PubGetState::Hidden);
            error.set(String::new());
        };
        let close_from_cancel = close.clone();
        let close_from_success = close.clone();
        let delete_window = window.clone();
        let delete_root = root.clone();
        let delete_from_button = move || {
            if deleting.get_untracked() || previewing.get_untracked() {
                return;
            }
            let Some(plan) = pending_plan.get_untracked() else {
                return;
            };
            let asset_is_dirty =
                delete_window.main_split.docs.with_untracked(|docs| {
                    plan.file_paths().any(|path| {
                        docs.get(&path).is_some_and(|doc| !doc.is_pristine())
                    })
                });
            let manifest_is_dirty = plan.changes_pubspec()
                && delete_root.as_ref().is_some_and(|root| {
                    delete_window.main_split.docs.with_untracked(|docs| {
                        docs.get(&root.join("pubspec.yaml"))
                            .is_some_and(|doc| !doc.is_pristine())
                    })
                });
            if asset_is_dirty || manifest_is_dirty {
                error.set(if asset_is_dirty {
                    "Save all modified files in the asset group before deleting it."
                        .into()
                } else {
                    "Save pubspec.yaml before removing its asset declaration.".into()
                });
                return;
            }
            let changes_pubspec = plan.changes_pubspec();
            deleting.set(true);
            error.set("Deleting asset and saving a reversible backup…".into());
            let send = floem::ext_event::create_ext_action(
                scope,
                move |result: Result<AssetImportUndo, String>| {
                    deleting.set(false);
                    match result {
                        Ok(undo) => {
                            import.record_undo(undo);
                            refresh.update(|value| *value = value.wrapping_add(1));
                            if changes_pubspec {
                                pub_get_state.set(PubGetState::Offer);
                                error.set(
                                    "Asset deleted. Run flutter pub get to refresh package resolution, or choose Not now.".into(),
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
        };

        stack((
            label(|| "Delete Flutter asset").style(|s| s.font_bold()),
            label(|| {
                "Review the files and possible Dart references below. Deletion is backed up for this Sparrow session."
            }),
            remove_toggle,
            sparrow_scroll(label(move || preview.get()))
                .style(move |s| s.width_full().max_height(240.0)),
            label(move || error.get()),
            crate::widgets::action_group((
                crate::widgets::M3Button::new(move || match pub_get_state.get() {
                        PubGetState::Offer | PubGetState::Failed => "Not now",
                        PubGetState::Complete => "Close",
                        _ => "Cancel",
                    }).kind(ButtonKind::Outlined).colors(move || crate::widgets::m3_from_config(config)).into_view()
                .disabled(move || {
                    deleting.get() || previewing.get()
                        || pub_get_state.get() == PubGetState::Running
                })
                .on_click_stop(move |_| close_from_cancel()),
                crate::widgets::M3Button::new(move || match pub_get_state.get() {
                        PubGetState::Offer => "Run flutter pub get",
                        PubGetState::Running => "Resolving dependencies…",
                        PubGetState::Complete => "Close",
                        PubGetState::Failed => "Retry flutter pub get",
                        PubGetState::Hidden => {
                            if pending_plan.get().is_some() {
                                "Delete asset"
                            } else {
                                "Preparing preview…"
                            }
                        }
                    }).kind(ButtonKind::Primary).colors(move || crate::widgets::m3_from_config(config)).into_view()
                .disabled(move || {
                    deleting.get()
                        || previewing.get()
                        || pub_get_state.get() == PubGetState::Running
                        || (pub_get_state.get() == PubGetState::Hidden
                            && pending_plan.get().is_none())
                })
                .on_click_stop(move |_| match pub_get_state.get_untracked() {
                    PubGetState::Offer | PubGetState::Failed => start_pub_get(),
                    PubGetState::Complete => close_from_success(),
                    PubGetState::Running => {}
                    PubGetState::Hidden => delete_from_button(),
                }),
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
                .z_index(50)
                .apply_if(!open.get(), |s| s.hide())
        })
    }
}
