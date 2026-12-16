use std::{path::Path, rc::Rc, sync::Arc, thread};

use floem::{
    IntoView, View,
    ext_event::create_ext_action,
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, SignalWith},
    views::{Decorators, dyn_stack, label, stack},
};

use crate::{
    config::{SparrowConfig, color::SparrowColor},
    settings_profiles::{self, Profile},
    widgets::{
        ButtonKind, M3Button, TextField, file_picker, m3_from_config,
        modal_focus::ModalFocus,
    },
    window_tab::WindowTabData,
};

use super::form;

fn action<T, U>(
    keyboard: &ModalFocus,
    config: ReadSignal<Arc<SparrowConfig>>,
    text: &'static str,
    kind: ButtonKind,
    disabled: T,
    on_click: U,
) -> impl View + use<T, U>
where
    T: Fn() -> bool + 'static,
    U: Fn() + 'static,
{
    keyboard.control(
        M3Button::new(move || text)
            .kind(kind)
            .colors(move || m3_from_config(config))
            .disabled(disabled)
            .into_view()
            .on_click_stop(move |_| on_click()),
    )
}

fn run_operation(
    scope: Scope,
    status: RwSignal<String>,
    revision: RwSignal<u64>,
    busy: RwSignal<bool>,
    window: Rc<WindowTabData>,
    success: &'static str,
    reload_config: bool,
    operation: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    if busy.get_untracked() {
        return;
    }
    busy.set(true);
    status.set("Working…".into());
    let send = create_ext_action(scope, move |result| {
        busy.set(false);
        match result {
            Ok(()) => {
                status.set(success.into());
                revision.update(|revision| *revision = revision.wrapping_add(1));
                if reload_config {
                    window.reload_config();
                }
            }
            Err(error) => status.set(format!("Error: {error}")),
        }
    });
    thread::spawn(move || send(operation()));
}

fn clean_or_explain(dirty: &dyn Fn() -> bool, status: RwSignal<String>) -> bool {
    if dirty() {
        status.set(
            "Apply or cancel pending Settings changes before managing profiles."
                .into(),
        );
        false
    } else {
        true
    }
}

fn export_file(
    config: ReadSignal<Arc<SparrowConfig>>,
    scope: Scope,
    status: RwSignal<String>,
    revision: RwSignal<u64>,
    busy: RwSignal<bool>,
    window: Rc<WindowTabData>,
    dirty: Rc<dyn Fn() -> bool>,
    title: &'static str,
    default_name: &'static str,
    export: impl Fn(&Path) -> Result<(), String> + Clone + Send + 'static,
) {
    if !clean_or_explain(&*dirty, status) {
        return;
    }
    let window = window.clone();
    file_picker::save_as(
        file_picker::FileDialogOptions::new()
            .title(title)
            .default_name(default_name)
            .allowed_types(vec![floem::file::FileSpec {
                name: "TOML Settings",
                extensions: &["toml"],
            }]),
        config,
        move |selected| {
            let Some(path) = selected.and_then(|mut file| file.path.pop()) else {
                return;
            };
            let export = export.clone();
            run_operation(
                scope,
                status,
                revision,
                busy,
                window.clone(),
                "Settings exported.",
                false,
                move || export(&path),
            );
        },
    );
}

pub(super) fn view(
    keyboard: ModalFocus,
    config: ReadSignal<Arc<SparrowConfig>>,
    dirty: impl Fn() -> bool + 'static,
    window: Rc<WindowTabData>,
) -> impl View {
    let scope = Scope::current();
    let dirty = Rc::new(dirty);
    let profiles = scope.create_rw_signal(Vec::<Profile>::new());
    let name = scope.create_rw_signal(String::new());
    let status = scope.create_rw_signal(String::new());
    let revision = scope.create_rw_signal(0_u64);
    let busy = scope.create_rw_signal(false);

    scope.create_effect(move |_| {
        let _ = revision.get();
        let send = create_ext_action(scope, move |result| match result {
            Ok(items) => profiles.set(items),
            Err(error) => status.set(format!("Error: {error}")),
        });
        thread::spawn(move || send(settings_profiles::list_profiles()));
    });

    let create_keyboard = keyboard.clone();
    let create_config = config;
    let create_dirty = dirty.clone();
    let create_status = status;
    let create_revision = revision;
    let create_busy = busy;
    let create_window = window.clone();
    let create = action(
        &create_keyboard,
        create_config,
        "Save Current as Profile",
        ButtonKind::Outlined,
        move || create_busy.get(),
        move || {
            if !clean_or_explain(&*create_dirty, create_status) {
                return;
            }
            let profile_name = name.get_untracked();
            if profile_name.trim().is_empty() {
                create_status.set("Enter a profile name first.".into());
                return;
            }
            run_operation(
                scope,
                create_status,
                create_revision,
                create_busy,
                create_window.clone(),
                "Profile saved.",
                false,
                move || settings_profiles::create_profile(&profile_name),
            );
        },
    );

    let import_keyboard = keyboard.clone();
    let import_button_keyboard = keyboard.clone();
    let import_window = window.clone();
    let import_dirty = dirty.clone();
    let import_config = config;
    let import = action(
        &import_button_keyboard,
        import_config,
        "Import Settings…",
        ButtonKind::Outlined,
        move || busy.get(),
        move || {
            if !clean_or_explain(&*import_dirty, status) {
                return;
            }
            let selected_window = import_window.clone();
            import_keyboard.open_file(
                file_picker::FileDialogOptions::new()
                    .title("Import Sparrow Settings")
                    .allowed_types(vec![floem::file::FileSpec {
                        name: "TOML Settings",
                        extensions: &["toml"],
                    }]),
                import_config,
                move |selected| {
                    let Some(path) = selected.and_then(|mut file| file.path.pop())
                    else {
                        return;
                    };
                    run_operation(
                        scope,
                        status,
                        revision,
                        busy,
                        selected_window.clone(),
                        "IDE settings imported and reloaded.",
                        true,
                        move || {
                            let contents = std::fs::read_to_string(path)
                                .map_err(|error| error.to_string())?;
                            settings_profiles::import_settings(&contents)
                        },
                    );
                },
            );
        },
    );

    let export_keyboard = keyboard.clone();
    let export_dirty = dirty.clone();
    let export_config = config;
    let export_status = status;
    let export_revision = revision;
    let export_busy = busy;
    let export_window = window.clone();
    let export_settings = action(
        &export_keyboard,
        export_config,
        "Export IDE Settings…",
        ButtonKind::Outlined,
        move || export_busy.get(),
        move || {
            let export = |path: &Path| settings_profiles::export_settings_to(path);
            export_file(
                export_config,
                scope,
                export_status,
                export_revision,
                export_busy,
                export_window.clone(),
                export_dirty.clone(),
                "Export Sparrow Settings",
                "sparrow-settings.toml",
                export,
            );
        },
    );

    let profile_rows = dyn_stack(
        move || profiles.get(),
        |profile| profile.name.clone(),
        move |profile| {
            let profile_name = profile.name.clone();
            let row_keyboard = keyboard.clone();
            let row_dirty = dirty.clone();
            let row_apply_status = status;
            let row_apply_revision = revision;
            let row_apply_busy = busy;
            let row_apply_window = window.clone();
            let apply_name = profile_name.clone();
            let apply = action(
                &row_keyboard,
                config,
                "Apply",
                ButtonKind::Primary,
                move || row_apply_busy.get(),
                move || {
                    if !clean_or_explain(&*row_dirty, row_apply_status) {
                        return;
                    }
                    run_operation(
                        scope,
                        row_apply_status,
                        row_apply_revision,
                        row_apply_busy,
                        row_apply_window.clone(),
                        "Profile applied and IDE settings reloaded.",
                        true,
                        {
                            let name = apply_name.clone();
                            move || settings_profiles::apply_profile(&name)
                        },
                    );
                },
            );

            let update_name = profile_name.clone();
            let update_dirty = dirty.clone();
            let update_status = status;
            let update_revision = revision;
            let update_busy = busy;
            let update_window = window.clone();
            let update = action(
                &row_keyboard,
                config,
                "Update",
                ButtonKind::Outlined,
                move || update_busy.get(),
                move || {
                    if !clean_or_explain(&*update_dirty, update_status) {
                        return;
                    }
                    run_operation(
                        scope,
                        update_status,
                        update_revision,
                        update_busy,
                        update_window.clone(),
                        "Profile updated.",
                        false,
                        {
                            let name = update_name.clone();
                            move || settings_profiles::update_profile(&name)
                        },
                    );
                },
            );

            let export_name = profile_name.clone();
            let export_profile_dirty = dirty.clone();
            let export_profile_status = status;
            let export_profile_revision = revision;
            let export_profile_busy = busy;
            let export_profile_window = window.clone();
            let export_keyboard = row_keyboard.clone();
            let export_profile = action(
                &export_keyboard,
                config,
                "Export",
                ButtonKind::Outlined,
                move || export_profile_busy.get(),
                move || {
                    let name = export_name.clone();
                    export_file(
                        config,
                        scope,
                        export_profile_status,
                        export_profile_revision,
                        export_profile_busy,
                        export_profile_window.clone(),
                        export_profile_dirty.clone(),
                        "Export Settings Profile",
                        "sparrow-profile.toml",
                        move |path| {
                            settings_profiles::export_profile_to(&name, path)
                        },
                    );
                },
            );

            let delete_name = profile_name.clone();
            let delete_dirty = dirty.clone();
            let delete_status = status;
            let delete_revision = revision;
            let delete_busy = busy;
            let delete_window = window.clone();
            let delete = action(
                &row_keyboard,
                config,
                "Delete",
                ButtonKind::Plain,
                move || delete_busy.get(),
                move || {
                    if !clean_or_explain(&*delete_dirty, delete_status) {
                        return;
                    }
                    run_operation(
                        scope,
                        delete_status,
                        delete_revision,
                        delete_busy,
                        delete_window.clone(),
                        "Profile deleted.",
                        false,
                        {
                            let name = delete_name.clone();
                            move || settings_profiles::delete_profile(&name)
                        },
                    );
                },
            );
            stack((
                label(move || profile_name.clone())
                    .style(|s| s.flex_grow(1.0_f32).min_width(0).text_ellipsis()),
                apply,
                update,
                export_profile,
                delete,
            ))
            .style(|s| {
                s.width_full()
                    .items_center()
                    .gap(6.0)
                    .flex_wrap(floem::style::FlexWrap::Wrap)
            })
        },
    )
    .style(|s| s.flex_col().width_full().gap(6.0));

    stack((
        form::section_title("Settings Profiles", config),
        label(|| "Profiles snapshot IDE-level settings only; project overrides are left untouched."),
        label(|| "Restoring an imported file or applying a profile replaces the current IDE settings file."),
        stack((
            TextField::new(name)
                .colors(move || m3_from_config(config))
                .placeholder("Profile name")
                .into_view()
                .style(|s| s.flex_grow(1.0_f32).min_width(160.0)),
            create,
        ))
        .style(|s| s.width_full().items_center().gap(8.0)),
        stack((import, export_settings))
            .style(|s| s.width_full().items_center().gap(8.0).flex_wrap(
                floem::style::FlexWrap::Wrap,
            )),
        profile_rows,
        label(move || status.get()).style(move |s| {
            s.width_full()
                .text_overflow(floem::style::TextOverflow::Wrap)
                .apply_if(status.with(String::is_empty), |s| s.hide())
                .color(if status.with(|value| value.starts_with("Error:")) {
                    config.get().color(SparrowColor::SPARROW_ERROR)
                } else {
                    config.get().color(SparrowColor::PANEL_FOREGROUND_DIM)
                })
        }),
    ))
    .style(|s| s.flex_col().width_full().min_width(0).gap(10.0))
}
