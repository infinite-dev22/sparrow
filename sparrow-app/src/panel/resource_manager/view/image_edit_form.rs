//! Review an image transformation before writing the output.

use super::ImportForm;
use crate::{
    config::color::SparrowColor,
    panel::resource_manager::image_edit::{Edit, ImagePlan, preview},
    widgets::{
        ButtonKind, TextField, action_group, dropdown_with_label,
        m3_from_config, sparrow_scroll,
    },
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    views::{Decorators, dyn_container, empty, img, label, stack},
};
use std::{path::PathBuf, rc::Rc, sync::Arc};

#[derive(Clone, Copy)]
pub(super) struct ImageEditForm {
    source: RwSignal<Option<PathBuf>>,
    busy: RwSignal<bool>,
    edit: RwSignal<Edit>,
    arguments: RwSignal<String>,
    plan: RwSignal<Option<Arc<ImagePlan>>>,
    message: RwSignal<String>,
    offer_pub_get: RwSignal<bool>,
}

impl ImageEditForm {
    pub(super) fn new() -> Self {
        let form = Self {
            source: create_rw_signal(None),
            busy: create_rw_signal(false),
            edit: create_rw_signal(Edit::Resize),
            arguments: create_rw_signal(String::new()),
            plan: create_rw_signal(None),
            message: create_rw_signal(String::new()),
            offer_pub_get: create_rw_signal(false),
        };
        create_effect(move |_| {
            form.edit.get();
            form.arguments.get();
            form.plan.set(None);
            form.message.set(String::new());
        });
        form
    }

    pub(super) fn show(self, source: PathBuf) {
        if self.busy.get_untracked() {
            return;
        }
        self.edit.set(Edit::Resize);
        self.arguments.set(String::new());
        self.plan.set(None);
        self.message.set(String::new());
        self.offer_pub_get.set(false);
        self.source.set(Some(source));
    }

    pub(super) fn view(
        self,
        window: Rc<WindowTabData>,
        root: Option<PathBuf>,
        import: ImportForm,
        refresh: RwSignal<u64>,
        scope: Scope,
    ) -> impl View {
        let Self {
            source,
            busy,
            edit,
            arguments,
            plan,
            message,
            offer_pub_get,
        } = self;
        let config = window.common.config;
        let pub_root = root.clone();
        let start_preview = move || {
            let (Some(root), Some(path)) = (root.clone(), source.get_untracked())
            else {
                return;
            };
            let operation = edit.get_untracked();
            let args = arguments.get_untracked();
            plan.set(None);
            busy.set(true);
            message.set("Preparing preview…".into());
            let send = floem::ext_event::create_ext_action(scope, move |result| {
                busy.set(false);
                match result {
                    Ok(image) => {
                        plan.set(Some(Arc::new(image)));
                        message.set(String::new());
                    }
                    Err(error) => message.set(error),
                }
            });
            std::thread::spawn(move || {
                send(preview(&root, &path, operation, &args))
            });
        };
        let close = move || {
            source.set(None);
            plan.set(None);
            offer_pub_get.set(false);
        };

        stack((
            label(|| "Edit Flutter asset image").style(|s| s.font_bold()),
            label(move || source.with(|path| path.as_ref().and_then(|p| p.file_name())
                .map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()))
                .style(|s| s.text_ellipsis()),
            dropdown_with_label(edit, Edit::ALL, config, |operation| operation.label().into(), move |_| {
                arguments.set(String::new());
            }).disabled(move || busy.get() || offer_pub_get.get()),
            label(move || edit.get().hint()).style(move |s| {
                s.apply_if(edit.get().hint().is_empty() || offer_pub_get.get(), |s| s.hide())
            }),
            TextField::new(arguments).colors(move || m3_from_config(config))
                .disabled(move || busy.get() || offer_pub_get.get())
                .placeholder("Comma-separated pixel values")
                .style(move |s| s.apply_if(edit.get().hint().is_empty() || offer_pub_get.get(), |s| s.hide())),
            dyn_container(move || plan.get(), |image| {
                let Some(image) = image else { return empty().into_any(); };
                let (thumbnail, width, height) = image.thumbnail();
                let details = image.details().to_string();
                stack((
                    img(move || thumbnail.clone()).style(move |s| s.size(width as f64, height as f64)),
                    sparrow_scroll(label(move || details.clone())).style(|s| s.width_full().max_height(128.0)),
                )).style(|s| s.flex_col().width_full()).into_any()
            }),
            label(move || message.get()).style(|s| s.width_full()),
            action_group((
                crate::widgets::M3Button::new(move || if offer_pub_get.get() { "Done" } else { "Cancel" })
                    .kind(ButtonKind::Outlined)
                    .colors(move || crate::widgets::m3_from_config(config))
                    .into_view()
                    .disabled(move || busy.get()).on_click_stop(move |_| {
                        if !busy.get_untracked() { close(); }
                    }),
                crate::widgets::M3Button::new(move || {
                    if offer_pub_get.get() { "Run Pub Get" }
                    else if plan.with(Option::is_some) { "Apply" }
                    else { "Preview" }
                }).kind(ButtonKind::Primary).colors(move || crate::widgets::m3_from_config(config)).into_view()
                    .disabled(move || busy.get() || import.is_busy())
                    .on_click_stop(move |_| {
                        if busy.get_untracked() || import.is_busy() { return; }
                        if offer_pub_get.get_untracked() {
                            let Some(root) = &pub_root else { return; };
                            busy.set(true);
                            message.set("Running flutter pub get…".into());
                            let send = floem::ext_event::create_ext_action(scope, move |result| {
                                busy.set(false);
                                match result {
                                    Ok(()) => {
                                        offer_pub_get.set(false);
                                        source.set(None);
                                    }
                                    Err(error) => message.set(error),
                                }
                            });
                            crate::dart::run_pub_get(root, Some(Box::new(send)));
                            return;
                        }
                        let Some(current) = plan.get_untracked() else { start_preview(); return; };
                        let dirty = window.main_split.docs.with_untracked(|docs| {
                            current.affected_paths().any(|path| {
                                docs.get(&path).is_some_and(|doc| !doc.is_pristine())
                            })
                        });
                        if dirty {
                            message.set("Save open files affected by this edit before applying.".into());
                            return;
                        }
                        plan.set(None);
                        let manifest_changed = current.changes_pubspec();
                        busy.set(true);
                        message.set("Applying image edit…".into());
                        let file_explorer = window.file_explorer.clone();
                        let send = floem::ext_event::create_ext_action(scope, move |result| {
                            busy.set(false);
                            match result {
                                Ok(undo) => {
                                    import.record_undo(undo);
                                    file_explorer.reload();
                                    refresh.update(|n| *n += 1);
                                    offer_pub_get.set(manifest_changed);
                                    if manifest_changed {
                                        message.set("Image saved and registered. Resolve Flutter assets now?".into());
                                    } else {
                                        source.set(None);
                                    }
                                }
                                Err(error) => message.set(error),
                            }
                        });
                        std::thread::spawn(move || send(current.apply()));
                    }),
            )),
        )).style(move |s| {
            s.absolute().inset_left(12.0).inset_right(12.0).inset_top(72.0)
                .padding(12.0).gap(8.0).flex_col().border(1.0).border_radius(5.0)
                .background(config.get().color(SparrowColor::PANEL_BACKGROUND))
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
                .z_index(60).apply_if(source.with(Option::is_none), |s| s.hide())
        })
    }
}
