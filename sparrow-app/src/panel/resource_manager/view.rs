//! Resource browser, asset previews and editing forms.

use super::{Inventory, Kind, Resource, Variant, scan};
use crate::panel::kind::PanelKind;
use crate::widgets::{
    TextField, dropdown_with_label, m3_from_config, sparrow_scroll,
};
use crate::{
    config::{color::SparrowColor, icon::SparrowIcons},
    widgets::clickable_icon,
    widgets::motion::{MotionToken, motion_progress},
    widgets::popup_menu::{Menu, MenuItem, PopupMenuExt},
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    reactive::{
        Scope, SignalGet, SignalUpdate, SignalWith, create_effect, create_memo,
        create_rw_signal,
    },
    views::{Decorators, dyn_container, dyn_stack, empty, label, stack},
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{self, RecvTimeoutError},
    time::Duration,
};

mod asset_rename_form;
mod categories;
mod delete_form;
mod font_preview;
mod image_edit_form;
mod image_viewer;
mod import_form;
mod launcher_icon_form;
mod rename_form;
mod splash_form;
mod thumbnail;
mod thumbnail_raster;

use asset_rename_form::AssetRenameForm;
use categories::resource_categories;
use delete_form::DeleteForm;
use image_edit_form::ImageEditForm;
use import_form::ImportForm;
use launcher_icon_form::AndroidIconForm;
use rename_form::RenameForm;
use splash_form::SplashForm;
use thumbnail::resource_thumbnail;
use thumbnail_raster::ThumbnailCache;

fn local_containing_folder(root: Option<&Path>, file: &Path) -> Option<PathBuf> {
    let root = root?;
    let relative = file.strip_prefix(root).ok()?;
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return None;
    }
    file.parent().map(Path::to_path_buf)
}

fn selected_variants(inventory: &Inventory, selected: &Resource) -> Vec<Variant> {
    inventory
        .resources
        .iter()
        .find(|resource| {
            resource.kind == selected.kind
                && resource.module == selected.module
                && resource.name == selected.name
        })
        .map(|resource| resource.variants.clone())
        .unwrap_or_default()
}

fn variant_label(variant: &Variant) -> String {
    let filename = variant
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let mut text = format!("{}  {filename}", variant.qualifier);
    if variant.value.is_empty() {
        if let Some(extension) =
            variant.path.extension().and_then(|ext| ext.to_str())
        {
            text.push_str(&format!(" · {}", extension.to_ascii_uppercase()));
        }
        if let Some((_, size)) = variant.stamp {
            text.push_str(&format!(" · {size} bytes"));
        }
    }
    text
}

pub fn panel(window: Rc<WindowTabData>) -> impl View {
    let config = window.common.config;
    let root = window
        .workspace
        .path
        .clone()
        .filter(|_| window.workspace.kind.is_local());
    let variant_root = root.clone();
    let inventory = create_rw_signal(Inventory::default());
    let refresh = create_rw_signal(0u64);
    let busy = create_rw_signal(false);
    let query = create_rw_signal(String::new());
    let module = create_rw_signal(String::new());
    let kind = create_rw_signal(Kind::Asset);
    let grid = create_rw_signal(false);
    let size = create_rw_signal(48.0f32);
    let selected = create_rw_signal(None::<Resource>);
    let thumbnails = ThumbnailCache::default();
    let rename_form = RenameForm::new();
    let asset_rename_form = AssetRenameForm::new();
    let import = ImportForm::new();
    let image_edit = ImageEditForm::new();
    let delete = DeleteForm::new();
    let android_icons = AndroidIconForm::new();
    let splash = SplashForm::new();
    let alive = Rc::new(std::cell::Cell::new(true));
    let live = alive.clone();
    let scope = Scope::current();
    let (stop_poll, stopped) = mpsc::channel::<()>();
    let poll = root.as_ref().map(|_| {
        let (send_tick, ticks) = mpsc::channel();
        std::thread::spawn(move || {
            while let Err(RecvTimeoutError::Timeout) =
                stopped.recv_timeout(Duration::from_secs(2))
            {
                if send_tick.send(()).is_err() {
                    break;
                }
            }
        });
        floem::ext_event::create_signal_from_channel(ticks)
    });
    let load_root = root.clone();
    let visible = window.panel.clone();
    create_effect(move |_| {
        refresh.get();
        if let Some(poll) = poll {
            poll.get();
        }
        visible.styles.get();
        visible.panels.get();
        if !visible.is_panel_visible(&PanelKind::ResourceManager)
            || busy.get_untracked()
        {
            return;
        }
        busy.set(true);
        let root = load_root.clone();
        let live = live.clone();
        let send =
            floem::ext_event::create_ext_action(scope, move |result: Inventory| {
                if !live.get() {
                    return;
                }
                busy.set(false);
                if inventory.with_untracked(|current| *current != result) {
                    inventory.set(result);
                }
            });
        std::thread::spawn(move || {
            send(match root {
                Some(root) => match scan(&root) {
                    Ok(resources) => Inventory {
                        resources,
                        error: String::new(),
                    },
                    Err(error) => Inventory {
                        error,
                        ..Default::default()
                    },
                },
                None => Inventory {
                    error: "Open a local Flutter project to browse resources."
                        .into(),
                    ..Default::default()
                },
            });
        });
    });
    let modules = create_memo(move |_| {
        inventory.with(|data| {
            data.resources
                .iter()
                .map(|resource| resource.module.clone())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        })
    });
    let filtered = create_memo(move |_| {
        inventory.with(|data| {
            data.resources
                .iter()
                .filter(|resource| {
                    resource.kind == kind.get()
                        && (module.with(|m| m.is_empty() || *m == resource.module))
                        && resource
                            .name
                            .to_lowercase()
                            .contains(&query.get().to_lowercase())
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let internal = window.common.internal_command;
    let file_explorer = window.file_explorer.clone();
    let reference = window.clone();
    let import_root = root.clone();
    let duplicate_root = root.clone();
    let duplicate_import = import;
    let duplicate_delete = delete;
    let icon_root = Rc::new(root.clone());
    let splash_root = Rc::new(root.clone());
    stack((
        crate::panel::chrome::header(
            window.clone(),
            PanelKind::ResourceManager,
            "Resource Manager",
            empty(),
        ),
        stack((
            clickable_icon(
                || SparrowIcons::ADD,
                || {},
                || false,
                || false,
                || "Add resource",
                config,
            )
            .ide_popout_menu(move || {
                let action_icon_root = icon_root.clone();
                let action_splash_root = splash_root.clone();
                Menu::new("")
                    .entry(MenuItem::new("Import Flutter asset…").action(
                        move || {
                            import.show(None, "", "assets/");
                        },
                    ))
                    .entry(MenuItem::new("Import Android resource…").action(
                        move || {
                            import.show(
                                None,
                                "",
                                "android/app/src/main/res/drawable/",
                            );
                        },
                    ))
                    .entry(MenuItem::new("Generate launcher icons…").action(
                        move || {
                            android_icons.show(action_icon_root.as_ref().clone())
                        },
                    ))
                    .entry(MenuItem::new("Generate splash background…").action(
                        move || splash.show(action_splash_root.as_ref().clone()),
                    ))
                    .entry(MenuItem::new("New color value…").action(move || {
                        import.show(Some(Kind::Color), "#FFFFFFFF", "accent");
                    }))
                    .entry(MenuItem::new("New string value…").action(move || {
                        import.show(Some(Kind::String), "", "label");
                    }))
            }),
            clickable_icon(
                || SparrowIcons::IMAGE_LOADING,
                move || refresh.update(|n| *n += 1),
                || false,
                move || busy.get(),
                || "Refresh resources",
                config,
            ),
            crate::widgets::M3Button::new(|| "Undo last asset change")
                .kind(crate::widgets::ButtonKind::Outlined)
                .colors(move || crate::widgets::m3_from_config(config))
                .into_view()
            .disabled(move || {
                import.is_busy() || import.last_undo.with(|undo| undo.is_none())
            })
            .on_click_stop(move |_| import.undo_last_import(refresh, scope))
            .style(move |s| {
                s.flex_shrink(0.0_f32)
                    .apply_if(import.last_undo.with(|undo| undo.is_none()), |s| {
                        s.hide()
                    })
            }),
            dyn_container(
                move || {
                    let mut choices = vec![String::new()];
                    choices.extend(modules.get());
                    choices
                },
                move |choices| {
                    dropdown_with_label(
                        module,
                        choices,
                        config,
                        |name| {
                            if name.is_empty() {
                                "All modules".into()
                            } else {
                                name.clone()
                            }
                        },
                        |_| {},
                    )
                    .style(|s| s.max_width(160.0))
                },
            ),
            TextField::new(query)
                .colors(move || m3_from_config(config))
                .placeholder("Search resources")
                .into_view()
                .style(|s| {
                    s.width(floem::unit::PxPctAuto::Auto)
                        .flex_grow(1.0_f32)
                        .min_width(120.0)
                }),
        ))
        .style(|s| {
            s.width_full()
                .min_height(34.0)
                .items_center()
                .flex_wrap(floem::style::FlexWrap::Wrap)
                .gap(6.0)
                .padding(6.0)
        }),
        resource_categories(kind, config),
        label(move || {
            format!(
                "{} ({})",
                module.with(|m| if m.is_empty() {
                    "Project resources".to_string()
                } else {
                    m.clone()
                }),
                filtered.with(|r| r.len())
            )
        })
        .style(move |s| {
            s.width_full()
                .height(38.0)
                .padding_horiz(10.0)
                .items_center()
                .border_bottom(1.0)
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
        }),
        label(move || inventory.with(|data| data.error.clone())).style(move |s| {
            s.padding(10.0)
                .width_full()
                .apply_if(inventory.with(|d| d.error.is_empty()), |s| s.hide())
        }),
        label(move || {
            if busy.get() {
                "Loading resources…"
            } else {
                "No resources match this category or search."
            }
        })
        .style(move |s| {
            s.padding(16.0)
                .width_full()
                .apply_if(!filtered.with(|r| r.is_empty()), |s| s.hide())
        }),
        sparrow_scroll(
            dyn_stack(
                move || filtered.get(),
                |r| (r.module.clone(), r.kind, r.name.clone(), r.variants.clone()),
                move |resource| {
                    let duplicate_root = duplicate_root.clone();
                    let duplicate_import = duplicate_import;
                    let duplicate_delete = duplicate_delete;
                    let asset_rename = asset_rename_form;
                    let chosen = resource.clone();
                    let menu_resource = resource.clone();
                    let explorer = file_explorer.clone();
                    let reference = reference.clone();
                    let info = resource.clone();
                    let check = (
                        resource.module.clone(),
                        resource.kind,
                        resource.name.clone(),
                    );
                    let is_selected = move || {
                        selected.with(|resource| {
                            resource.as_ref().is_some_and(|resource| {
                                resource.module == check.0
                                    && resource.kind == check.1
                                    && resource.name == check.2
                            })
                        })
                    };
                    let initially_selected = floem::reactive::untrack(&is_selected);
                    let selection = motion_progress(
                        MotionToken::Micro,
                        is_selected,
                        initially_selected,
                    );
                    stack((
                        resource_thumbnail(
                            resource.variants.first().cloned(),
                            size,
                            config,
                            thumbnails.clone(),
                        ),
                        stack((
                            label(move || info.name.clone())
                                .style(|s| s.text_ellipsis().min_width(0.0)),
                            label(move || {
                                format!(
                                    "{} · {} · {} version{}",
                                    resource.module,
                                    resource.kind.title(),
                                    resource.variants.len(),
                                    if resource.variants.len() == 1 {
                                        ""
                                    } else {
                                        "s"
                                    }
                                )
                            })
                            .style(move |s| {
                                s.font_size(11.0).color(
                                    config.get().color(SparrowColor::EDITOR_DIM),
                                )
                            }),
                        ))
                        .style(|s| s.flex_col().min_width(0.0).flex_grow(1.0_f32)),
                    ))
                    .on_click_stop(move |_| selected.set(Some(chosen.clone())))
                    .on_double_click_stop({
                        let resource = menu_resource.clone();
                        move |_| {
                            if let Some(variant) = resource.variants.first() {
                                image_viewer::open_variant(variant, config, internal);
                            }
                        }
                    })
                    .ide_context_menu(move || {
                        let variant = menu_resource.variants.first().cloned();
                        let open = variant.clone();
                        let reveal = variant.clone();
                        let containing_folder = variant.as_ref().and_then(|variant| {
                            local_containing_folder(
                                duplicate_root.as_deref(),
                                &variant.path,
                            )
                        });
                        let default_app_path = containing_folder
                            .as_ref()
                            .and_then(|_| variant.as_ref().map(|variant| variant.path.clone()));
                        let rename = variant.clone();
                        let explorer = explorer.clone();
                        let renamed = explorer.clone();
                        let reference = reference.clone();
                        let rename_window = reference.clone();
                        let rename_target = menu_resource.clone();
                        let usages = reference.clone();
                        let find_name = menu_resource.name.clone();
                        let duplicate_source = (duplicate_root.is_some()
                            && menu_resource.kind == Kind::Asset
                            && menu_resource.variants.len() == 1
                            && menu_resource.variants[0].qualifier == "Flutter asset")
                            .then(|| menu_resource.variants[0].path.clone());
                        let asset_source = if duplicate_root.is_some() && menu_resource.kind == Kind::Asset {
                            variant.as_ref().map(|variant| variant.path.clone())
                        } else {
                            None
                        };
                        let grouped = menu_resource.variants.len() > 1
                            || variant.as_ref().is_some_and(|variant| variant.qualifier != "Flutter asset");
                        let delete_item = asset_source.clone().map(|source| {
                            let delete = duplicate_delete;
                            MenuItem::new(if grouped { "Delete resolution group…" } else { "Delete asset…" }).action(move || {
                                delete.show(&source);
                            })
                        });
                        let replace_item = duplicate_source.clone().map(|target| {
                            let import = duplicate_import;
                            MenuItem::new("Replace asset…").action(move || {
                                import.show_replace(&target);
                            })
                        });
                        let edit_image_item = (duplicate_root.is_some() && menu_resource.kind == Kind::Asset)
                            .then(|| menu_resource.variants.iter().find(|variant| variant.qualifier == "Flutter asset"))
                            .flatten()
                            .filter(|variant| super::image_edit::supported_format(&variant.path).is_some())
                            .map(|variant| {
                                let path = variant.path.clone();
                                MenuItem::new("Edit image…").action(move || image_edit.show(path.clone()))
                            });
                        let duplicate_item = duplicate_source.map(|source| {
                            let root = duplicate_root.clone();
                            let import = duplicate_import;
                            MenuItem::new("Duplicate asset…").action(move || {
                                let Some(root) = &root else {
                                    return;
                                };
                                let Ok(relative) = source.strip_prefix(root) else {
                                    return;
                                };
                                let destination = relative
                                    .parent()
                                    .filter(|parent| !parent.as_os_str().is_empty())
                                    .map(|parent| {
                                        parent.to_string_lossy().replace('\\', "/")
                                    })
                                    .filter(|parent| !parent.is_empty())
                                    .unwrap_or_else(|| "assets".into());
                                let destination = format!(
                                    "{}/",
                                    destination.trim_end_matches('/')
                                );
                                import.show_duplicate(&source, &destination);
                            })
                        });
                        let duplicate_group_item = (grouped && asset_source.is_some()).then(|| {
                            let root = duplicate_root.clone();
                            let group = menu_resource.clone();
                            let import = duplicate_import;
                            MenuItem::new("Duplicate resolution group…").action(move || {
                                let Some(root) = &root else {
                                    return;
                                };
                                let Some(variant) = group.variants.first() else {
                                    return;
                                };
                                let Ok(relative) = variant.path.strip_prefix(root) else {
                                    return;
                                };
                                let Some(parent) = relative.parent() else {
                                    return;
                                };
                                let parent = if variant.qualifier == "Flutter asset" {
                                    parent
                                } else {
                                    parent.parent().unwrap_or(parent)
                                };
                                import.show_duplicate_group(
                                    &group.variants,
                                    &parent.to_string_lossy().replace('\\', "/"),
                                );
                            })
                        });
                        let rename_item =
                            if rename_target.module.starts_with("android/") {
                                let form = rename_form;
                                let target = rename_target.clone();
                                Some(MenuItem::new("Rename resource…").action(
                                    move || {
                                        form.show(target.clone());
                                    },
                                ))
                            } else if rename_target.kind == Kind::Asset {
                                asset_source.map(|source| {
                                    let form = asset_rename;
                                    MenuItem::new(if grouped { "Rename resolution group…" } else { "Rename asset…" })
                                        .action(move || form.show(&source))
                                })
                            } else {
                                rename.map(|variant| {
                                    let window = rename_window;
                                    let explorer = renamed;
                                    MenuItem::new("Rename file…").action(move || {
                                        window.show_panel(PanelKind::FileExplorer);
                                        explorer.rename_path(variant.path.clone());
                                    })
                                })
                            };
                        let value = if menu_resource.kind == Kind::Asset {
                            menu_resource.name.clone()
                        } else {
                            format!(
                                "@{}/{}",
                                menu_resource
                                    .kind
                                    .title()
                                    .to_lowercase()
                                    .replace(' ', "")
                                    .trim_end_matches('s'),
                                menu_resource.name
                            )
                        };
                        let menu = Menu::new("")
                            .entry(MenuItem::new("Open definition").action(
                                move || {
                                    if let Some(variant) = &open {
                                        image_viewer::open_variant(variant, config, internal);
                                    }
                                },
                            ))
                            .entry(MenuItem::new("Find usages").action(move || {
                                usages.global_search.set_pattern(find_name.clone());
                                usages.show_panel(PanelKind::Search);
                            }))
                            .entry(
                                MenuItem::new("Copy resource reference")
                                    .action(move || crate::menus::copy_text(&value)),
                            )
                            .entry(MenuItem::new("Reveal in Project").action(
                                move || {
                                    if let Some(variant) = &reveal {
                                        reference
                                            .show_panel(PanelKind::FileExplorer);
                                        explorer.reveal_in_file_tree(
                                            variant.path.clone(),
                                        );
                                    }
                                },
                            ));
                        let menu = if let Some(folder) = containing_folder {
                            menu.entry(
                                MenuItem::new("Open Containing Folder").action(
                                    move || {
                                        if let Err(error) = open::that(&folder) {
                                            tracing::warn!(
                                                error = %error,
                                                "Unable to open resource containing folder"
                                            );
                                        }
                                    },
                                ),
                            )
                        } else {
                            menu
                        };
                        let menu = if let Some(path) = default_app_path {
                            menu.entry(
                                MenuItem::new("Open with Default App").action(
                                    move || {
                                        if let Err(error) = open::that(&path) {
                                            tracing::warn!(
                                                error = %error,
                                                "Unable to open resource with default application"
                                            );
                                        }
                                    },
                                ),
                            )
                        } else {
                            menu
                        };
                        let menu = if let Some(item) = rename_item {
                            menu.entry(item)
                        } else {
                            menu
                        };
                        let menu = if let Some(item) = delete_item {
                            menu.entry(item)
                        } else {
                            menu
                        };
                        let menu = if let Some(item) = duplicate_item {
                            menu.entry(item)
                        } else {
                            menu
                        };
                        let menu = if let Some(item) = duplicate_group_item {
                            menu.entry(item)
                        } else {
                            menu
                        };
                        let menu = if let Some(item) = edit_image_item { menu.entry(item) } else { menu };
                        if let Some(item) = replace_item {
                            menu.entry(item)
                        } else {
                            menu
                        }
                    })
                    .style(move |s| {
                        s.padding(10.0)
                            .gap(10.0)
                            .items_center()
                            .border_bottom(1.0)
                            .border_color(
                                config.get().color(SparrowColor::SPARROW_BORDER),
                            )
                            .apply_if(grid.get(), |s| s.width(170.0).flex_col())
                            .apply_if(!grid.get(), |s| s.width_full())
                            .background(
                                config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND)
                                    .multiply_alpha(selection.get() as f32),
                            )
                    })
                },
            )
            .style(move |s| {
                let s = s.width_full();
                if grid.get() {
                    s.flex_wrap(floem::taffy::FlexWrap::Wrap)
                } else {
                    s.flex_col()
                }
            }),
        )
        .style(|s| s.flex_grow(1.0_f32).min_height(0.0).width_full()),
        sparrow_scroll(
            dyn_stack(
                move || {
                    selected.with(|selection| {
                        selection
                            .as_ref()
                            .map(|resource| {
                                inventory.with(|data| selected_variants(data, resource))
                            })
                            .unwrap_or_default()
                    })
                },
                Variant::clone,
                move |variant| {
                    let text = variant_label(&variant);
                    let replace_target = variant.path.clone();
                    let root = variant_root.clone();
                    label(move || text.clone())
                        .on_click_stop(move |_| {
                            image_viewer::open_variant(&variant, config, internal);
                        })
                        .ide_context_menu(move || {
                            let can_replace = selected.with(|resource| {
                                resource.as_ref().is_some_and(|resource| resource.kind == Kind::Asset)
                            }) && root.as_ref().is_some_and(|root| {
                                replace_target.strip_prefix(root).is_ok_and(|path| path.starts_with("assets"))
                            });
                            if can_replace {
                                let path = replace_target.clone();
                                Menu::new("").entry(MenuItem::new("Replace this variant…").action(move || {
                                    import.show_replace(&path);
                                }))
                            } else {
                                Menu::new("")
                            }
                        })
                        .style(move |s| {
                            s.height(24.0)
                                .width_full()
                                .padding_horiz(12.0)
                                .items_center()
                                .text_ellipsis()
                                .color(config.get().color(SparrowColor::EDITOR_LINK))
                        })
                },
            )
            .style(|s| s.flex_col().width_full()),
        )
        .style(|s| s.width_full().max_height(120.0)),
        stack((
            crate::widgets::tab_button(
                label(|| "List"),
                move || !grid.get(),
                move || grid.set(false),
                config,
            ),
            crate::widgets::tab_button(
                label(|| "Grid"),
                move || grid.get(),
                move || grid.set(true),
                config,
            ),
            empty().style(|s| s.flex_grow(1.0_f32)),
            crate::widgets::M3Button::new(|| "−")
                .kind(crate::widgets::ButtonKind::Outlined)
                .colors(move || crate::widgets::m3_from_config(config))
                .into_view()
            .on_click_stop(move |_| size.update(|v| *v = (*v - 8.0).max(24.0)))
            .disabled(move || size.get() <= 24.0)
            .style(|s| s.size(24.0, 24.0)),
            crate::widgets::M3Button::new(|| "+")
                .kind(crate::widgets::ButtonKind::Outlined)
                .colors(move || crate::widgets::m3_from_config(config))
                .into_view()
            .on_click_stop(move |_| size.update(|v| *v = (*v + 8.0).min(128.0)))
            .disabled(move || size.get() >= 128.0)
            .style(|s| s.size(24.0, 24.0)),
        ))
        .style(move |s| {
            s.width_full()
                .height(30.0)
                .items_center()
                .gap(4.0)
                .padding_horiz(8.0)
                .border_top(1.0)
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
        }),
        rename_form.view(window.clone(), selected, refresh, scope),
        asset_rename_form.view(window.clone(), import, refresh, scope),
        import.view(window.clone(), import_root, module, refresh, scope),
        delete.view(window.clone(), root.clone(), import, refresh, scope),
        image_edit.view(window.clone(), root.clone(), import, refresh, scope),
        android_icons.view(window.clone(), root.clone(), refresh, scope),
        splash.view(window, root, refresh, scope),
    ))
    .on_cleanup(move || {
        alive.set(false);
        let _ = stop_poll.send(());
    })
    .style(|s| s.absolute().size_full().flex_col().font_size(13.0))
}

#[cfg(test)]
mod tests {
    use super::{
        Inventory, local_containing_folder, scan, selected_variants, variant_label,
    };
    use std::path::Path;

    #[test]
    fn selected_asset_details_follow_scan_updates() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let asset = root.join("assets/swatch.png");
        let double = root.join("assets/2.0x/swatch.png");
        std::fs::create_dir_all(double.parent().unwrap()).unwrap();
        std::fs::write(
            root.join("pubspec.yaml"),
            "name: sample\nflutter:\n  assets:\n    - assets/swatch.png\n",
        )
        .unwrap();
        std::fs::write(&asset, b"one").unwrap();
        let selected = scan(root).unwrap().remove(0);

        std::fs::write(&asset, b"updated").unwrap();
        std::fs::write(&double, b"new variant").unwrap();
        let mut inventory = Inventory {
            resources: scan(root).unwrap(),
            ..Default::default()
        };
        let variants = selected_variants(&inventory, &selected);
        assert_eq!(variants.len(), 2);
        assert_eq!(
            variant_label(&variants[0]),
            "Flutter asset  swatch.png · PNG · 7 bytes"
        );
        assert_eq!(variants[1].path, double);

        std::fs::remove_file(asset).unwrap();
        std::fs::remove_file(double).unwrap();
        inventory.resources = scan(root).unwrap();
        assert!(selected_variants(&inventory, &selected).is_empty());
    }

    #[test]
    fn containing_folder_is_limited_to_local_project_paths() {
        let project = tempfile::tempdir().unwrap();
        let asset = project.path().join("assets/images/logo.png");
        assert_eq!(
            local_containing_folder(Some(project.path()), &asset),
            asset.parent().map(Path::to_path_buf)
        );

        let outside = project.path().parent().unwrap().join("outside.png");
        assert_eq!(
            local_containing_folder(Some(project.path()), &outside),
            None
        );
        let traversal = project.path().join("assets/../../outside.png");
        assert_eq!(
            local_containing_folder(Some(project.path()), &traversal),
            None
        );
        assert_eq!(local_containing_folder(None, &asset), None);
    }
}
