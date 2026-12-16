use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::mpsc::{Sender, channel},
};

use floem::{
    IntoView, View,
    ext_event::create_ext_action,
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_rw_signal,
    },
    views::{Decorators, dyn_container, label, stack, svg},
};
use serde::{Deserialize, Serialize};

use crate::{
    config::color::SparrowColor,
    widgets::{
        ButtonKind, TextField,
        file_picker::{self, FileDialogOptions},
        m3_from_config,
        popup_menu::{Menu, MenuItem},
    },
};

type Config = crate::widgets::file_picker::Config;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Appearance {
    group: Option<String>,
    icon: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Preferences {
    groups: BTreeSet<String>,
    projects: BTreeMap<String, Appearance>,
}

#[derive(Clone)]
pub(super) struct Projects {
    preferences: RwSignal<Preferences>,
    preference_revision: Rc<Cell<u64>>,
    save_tx: Sender<Preferences>,
    scope: Scope,
    editing_group: RwSignal<Option<String>>,
    group_name: RwSignal<String>,
}

impl Projects {
    pub(super) fn new(scope: Scope) -> Self {
        let file = sparrow_core::directory::Directory::config_directory()
            .map(|directory| directory.join("recent-project-appearance.json"));
        let preferences = create_rw_signal(Preferences::default());
        let preference_revision = Rc::new(Cell::new(0));
        let loaded_revision = preference_revision.clone();
        let loaded_preferences = preferences;
        let send_loaded = create_ext_action(scope, move |loaded| {
            if loaded_revision.get() == 0 {
                loaded_preferences.set(loaded);
            }
        });
        let (save_tx, save_rx) = channel();
        let worker_file = file.clone();
        std::thread::spawn(move || {
            let loaded = worker_file
                .as_ref()
                .and_then(|file| std::fs::read(file).ok())
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            send_loaded(loaded);

            for next in save_rx {
                let Some(path) = worker_file.as_ref() else {
                    continue;
                };
                let save = serde_json::to_vec_pretty(&next)
                    .map_err(std::io::Error::other)
                    .and_then(|bytes| {
                        let temporary = path.with_extension("tmp");
                        std::fs::write(&temporary, bytes)?;
                        std::fs::rename(temporary, path)
                    });
                if let Err(error) = save {
                    tracing::error!(%error, "Could not save recent project appearance");
                }
            }
        });
        Self {
            preferences,
            preference_revision,
            save_tx,
            scope,
            editing_group: create_rw_signal(None),
            group_name: create_rw_signal(String::new()),
        }
    }

    fn change(&self, change: impl FnOnce(&mut Preferences)) {
        let mut next = self.preferences.get_untracked();
        change(&mut next);
        self.preference_revision
            .set(self.preference_revision.get().wrapping_add(1));
        self.preferences.set(next);
        if let Err(error) = self.save_tx.send(self.preferences.get_untracked()) {
            tracing::error!(%error, "Could not queue recent project appearance save");
        }
    }

    fn create_group(&self) {
        let group = self
            .group_name
            .with_untracked(|name| name.trim().to_owned());
        if group.is_empty() {
            return;
        }
        if let Some(project) = self.editing_group.get_untracked() {
            self.change(|settings| {
                settings.groups.insert(group.clone());
                settings.projects.entry(project).or_default().group = Some(group);
            });
            self.editing_group.set(None);
        }
    }

    pub(super) fn group_form(&self, config: Config) -> impl View + use<> {
        let add = self.clone();
        let submit = self.clone();
        let visible = self.editing_group;
        let input = TextField::new(self.group_name)
            .colors(move || m3_from_config(config))
            .placeholder("Project group name")
            .on_submit(move |_| submit.create_group())
            .into_view()
            .style(|s| {
                s.width(floem::unit::PxPctAuto::Auto)
                    .flex_grow(1.0_f32)
                    .flex_basis(0)
                    .min_width(0)
            });
        let id = input.id();
        floem::reactive::create_effect(move |_| {
            if visible.with(Option::is_some) {
                id.request_focus();
            }
        });
        stack((
            input,
            crate::widgets::M3Button::new(|| "Create Group")
                .kind(ButtonKind::Outlined)
                .colors(move || crate::widgets::m3_from_config(config))
                .into_view()
                .on_click_stop(move |_| add.create_group())
                .style(|s| s.height(28).padding_horiz(8)),
            crate::widgets::M3Button::new(|| "Cancel")
                .kind(ButtonKind::Plain)
                .colors(move || crate::widgets::m3_from_config(config))
                .into_view()
                .on_click_stop(move |_| visible.set(None))
                .style(|s| s.height(28).padding_horiz(8)),
        ))
        .style(move |s| {
            s.width_full()
                .gap(6)
                .items_center()
                .apply_if(visible.with(Option::is_none), |s| s.hide())
        })
    }

    pub(super) fn group(&self, project: &str) -> Option<String> {
        self.preferences.with(|settings| {
            settings
                .projects
                .get(project)
                .and_then(|appearance| appearance.group.clone())
        })
    }

    pub(super) fn badge(
        &self,
        project: String,
        initials: String,
        config: Config,
    ) -> impl View + use<> {
        let prefs = self.preferences;
        dyn_container(
            move || {
                prefs.with(|settings| {
                    settings
                        .projects
                        .get(&project)
                        .and_then(|appearance| appearance.icon.clone())
                })
            },
            move |icon| {
                if let Some(source) = icon {
                    svg(move || source.clone())
                        .style(|s| s.size(24, 24).set(floem::style::TextColor, None))
                        .into_any()
                } else {
                    let initials = initials.clone();
                    label(move || initials.clone()).into_any()
                }
            },
        )
        .style(move |s| {
            s.size(32, 32)
                .items_center()
                .justify_center()
                .border_radius(8)
                .background(
                    config.get().color(SparrowColor::PANEL_SELECTION_BACKGROUND),
                )
        })
    }

    pub(super) fn actions(
        &self,
        menu: Menu,
        project: String,
        config: Config,
    ) -> Menu {
        let mut groups = Menu::new("Move to Group");
        for name in self
            .preferences
            .with_untracked(|prefs| prefs.groups.clone())
        {
            let data = self.clone();
            let project = project.clone();
            groups = groups.entry(MenuItem::new(name.clone()).action(move || {
                data.change(|prefs| {
                    prefs.projects.entry(project.clone()).or_default().group =
                        Some(name.clone())
                });
            }));
        }
        let data = self.clone();
        let ungroup = project.clone();
        groups = groups.entry(MenuItem::new("Ungrouped").action(move || {
            data.change(|prefs| {
                prefs.projects.entry(ungroup.clone()).or_default().group = None
            });
        }));
        let group_editor = self.clone();
        let group_project = project.clone();
        let icon_editor = self.clone();
        menu.separator()
            .entry(MenuItem::new("New Project Group…").action(move || {
                group_editor.group_name.set(String::new());
                group_editor.editing_group.set(Some(group_project.clone()));
            }))
            .entry(groups)
            .entry(MenuItem::new("Set Custom Project Icon…").action(move || {
                let data = icon_editor.clone();
                let project = project.clone();
                file_picker::open_file(
                    FileDialogOptions::new()
                        .title("Choose an SVG project icon")
                        .allowed_types(vec![floem::file::FileSpec {
                            name: "SVG image",
                            extensions: &["svg"],
                        }]),
                    config,
                    move |file| {
                        let Some(path) =
                            file.and_then(|file| file.path.into_iter().next())
                        else {
                            return;
                        };
                        let send_data = data.clone();
                        let project = project.clone();
                        let send = create_ext_action(
                            data.scope,
                            move |icon: Option<String>| {
                                if let Some(icon) = icon {
                                    send_data.change(|prefs| {
                                        prefs
                                            .projects
                                            .entry(project.clone())
                                            .or_default()
                                            .icon = Some(icon)
                                    });
                                }
                            },
                        );
                        std::thread::spawn(move || {
                            use std::io::Read;
                            let mut icon = String::new();
                            let icon = std::fs::File::open(path)
                                .and_then(|file| {
                                    file.take(128 * 1024 + 1)
                                        .read_to_string(&mut icon)
                                })
                                .ok()
                                .filter(|_| {
                                    !icon.is_empty() && icon.len() <= 128 * 1024
                                })
                                .map(|_| icon);
                            send(icon);
                        });
                    },
                );
            }))
    }
}
