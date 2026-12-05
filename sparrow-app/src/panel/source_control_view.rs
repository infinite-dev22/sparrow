use std::{rc::Rc, sync::Arc};

use floem::{
    IntoView, View,
    event::{Event, EventListener, EventPropagation},
    reactive::{ReadSignal, SignalGet, SignalUpdate, SignalWith, create_effect, create_memo, create_rw_signal},
    style::{Style, TextOverflow},
    taffy::FlexWrap,
    views::{Decorators, container, dyn_container, label, stack},
};
use parking_lot::Mutex;
use sparrow_core::buffer::rope_text::RopeText;

use super::{kind::PanelKind, position::PanelPosition};
use crate::{
    ai_commit::providers::Provider,
    config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons},
    editor::view::editor_view,
    widgets::{CheckboxState, M3Checkbox, M3Colors, m3_from_config},
    window_tab::{Focus, WindowTabData},
};

mod file_list;

use crate::widgets::sparrow_scroll;
use file_list::file_diffs_view;

fn commit_colors(config: ReadSignal<Arc<SparrowConfig>>) -> M3Colors {
    let mut colors = m3_from_config(config);
    let config = config.get();
    colors.primary = config.color(SparrowColor::SPARROW_BUTTON_PRIMARY_BACKGROUND);
    colors.on_primary = config.color(SparrowColor::SPARROW_BUTTON_PRIMARY_FOREGROUND);
    colors
}

fn action_row(s: Style) -> Style {
    s.width_full()
        .min_width(0.0)
        .flex_shrink(0.0_f32)
        .flex_wrap(FlexWrap::Wrap)
        .items_center()
        .gap(6.0)
}

fn compact_action(s: Style) -> Style {
    s.height(26.0)
        .padding_horiz(9.0)
        .border_radius(4.0)
        .flex_shrink(0.0_f32)
}

pub fn source_control_panel(
    window: Rc<WindowTabData>,
    _position: PanelPosition,
) -> impl View {
    let source = window.source_control.clone();
    let config = window.common.config;
    let focus = source.common.focus;
    let editor = create_rw_signal(source.editor.clone());
    let doc = source.editor.doc_signal();
    let viewport = source.editor.viewport();
    let origin = source.editor.window_origin();
    let debug = create_memo(move |_| None);
    let active = move |tracked| {
        if tracked {
            focus.get() == Focus::Panel(PanelKind::SourceControl)
        } else {
            focus.get_untracked() == Focus::Panel(PanelKind::SourceControl)
        }
    };
    let message_width = create_rw_signal(400.0f64);
    let empty_message =
        create_memo(move |_| doc.get().buffer.with(|b| b.is_empty()));
    let commit = source.clone();
    let push = source.clone();
    let amend_source = source.clone();
    let amend = source.amend;
    let busy = source.busy;
    let status = source.status;
    let untracked = source.untracked;
    let files = source.file_diffs;
    let selected_file_count = create_memo(move |_| {
        files.with(|files| files.values().filter(|(_, checked)| *checked).count())
    });
    let tracked_open = create_rw_signal(true);
    let new_open = create_rw_signal(true);
    let refresh_source = source.clone();
    let commit_action = source.commit_action;
    let lease = source.pending_amend_push;
    let pending_source = source.clone();
    let ai_window = window.clone();
    let ai_model = create_rw_signal(config.get_untracked().ai_commit.model.clone());
    let ai_models = create_rw_signal(Vec::<String>::new());
    let model_discovery_target = create_memo(move |_| {
        let settings = config.get();
        (settings.ai_commit.provider.clone(), settings.ai_commit.base_url.clone(), settings.ai_commit.cloud_base_url.clone())
    });
    create_effect(move |_| {
        let _ = model_discovery_target.get();
        ai_models.set(Vec::new());
    });
    let ai_context = create_rw_signal(None::<crate::ai_commit::PromptContext>);
    let cloud_consent = create_rw_signal(false);
    let approved_cloud = create_rw_signal(None::<(crate::ai_commit::providers::CloudEndpoint, String)>);
    let ai_files = source.file_diffs;
    let ai_checked_files = create_memo(move |_| {
        ai_files.with(|items| {
            items
                .values()
                .filter(|(_, checked)| *checked)
                .map(|(diff, _)| diff.clone())
                .collect::<Vec<_>>()
        })
    });
    let docs = window.main_split.docs;
    let ai_checked_files_dirty = create_memo(move |_| {
        ai_checked_files.with(|checked| {
            docs.with(|docs| {
                checked.iter().any(|diff| {
                    docs.get(diff.path())
                        .is_some_and(|doc| doc.buffer.with(|buffer| !buffer.is_pristine()))
                })
            })
        })
    });
    let ai_reviewed_files = create_rw_signal(None);
    let ai_preview_stale = move || ai_reviewed_files.with(Option::is_none);
    const STALE_PREVIEW_MESSAGE: &str =
        "Checked files changed. Select Suggest commit message to review the new diff.";
    const SAVE_CHECKED_FILES_MESSAGE: &str =
        "Save the checked files before generating a suggestion.";
    let use_cloud = move || config.get().ai_commit.provider != "ollama";
    let cloud_model = create_memo(move |_| config.get().ai_commit.cloud_model.clone());
    create_effect(move |_| {
        let _ = config.get();
        let _ = cloud_model.get();
        ai_context.with(|_| ());
        ai_files.with(|_| ());
        let dirty = ai_checked_files_dirty.get();
        ai_checked_files.with(|checked| {
            if ai_reviewed_files.with_untracked(|reviewed| {
                reviewed.as_ref().is_some_and(|reviewed| dirty || reviewed != checked)
            }) {
                ai_reviewed_files.set(None);
            }
        });
        cloud_consent.set(false);
        approved_cloud.set(None);
    });
    let ai_open = create_rw_signal(false);
    let ai_options_open = create_rw_signal(false);
    let ai_loading = create_rw_signal(false);
    let ai_generating = create_rw_signal(false);
    let ai_repository_enabled = create_rw_signal(true);
    let ai_repository_setting = create_rw_signal(false);
    let ai_cancellation =
        Arc::new(Mutex::new(None::<tokio::sync::oneshot::Sender<()>>));
    let ai_suggestion = create_rw_signal(String::new());
    let ai_status = create_rw_signal(String::new());
    let ai_update_window = window.clone();
    let model_picker = dyn_container(
        move || ai_models.get(),
        move |models| {
            if models.is_empty() {
                label(move || {
                    let settings = config.get();
                    let model = if use_cloud() {
                        cloud_model.get()
                    } else {
                        settings.ai_commit.model.clone()
                    };
                    if model.trim().is_empty() {
                        "No model selected".into()
                    } else {
                        format!("Model  {model}")
                    }
                })
                .style(move |s| {
                    s.text_ellipsis().width_full().min_width(0.0).color(
                        config.get().color(SparrowColor::PANEL_FOREGROUND_DIM),
                    )
                })
                .into_any()
            } else {
                let selected_model = ai_model;
                let update_window = ai_update_window.clone();
                let picker_status = ai_status;
                crate::widgets::dropdown::controlled_dropdown_with_label(
                    move || {
                        if use_cloud() {
                            cloud_model.get()
                        } else {
                            selected_model.get()
                        }
                    },
                    models,
                    config,
                    |model| model.clone(),
                    move |model| {
                        if crate::config::SparrowConfig::update_file(
                            "ai-commit",
                            if use_cloud() { "cloud-model" } else { "model" },
                            model.clone().into(),
                        )
                        .is_some()
                        {
                            selected_model.set(model);
                            update_window.reload_config();
                        } else {
                            picker_status
                                .set("Unable to save the selected model.".into());
                        }
                    },
                )
                .disabled(move || {
                    !ai_repository_enabled.get()
                        || ai_repository_setting.get()
                        || ai_loading.get()
                        || ai_generating.get()
                })
                .style(|s| s.width_full().min_width(0.0))
                .into_any()
            }
        },
    )
    .style(|s| s.width_full().min_width(0.0));
    let refresh_models_window = ai_window.clone();
    let refresh_models = crate::widgets::M3Button::new(|| "Refresh models")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| {
            let settings = config.get_untracked();
            let provider = match Provider::configured(&settings.ai_commit) {
                Ok(provider) => provider,
                Err(error) => {
                    ai_status.set(error);
                    return;
                }
            };
            let local_url = settings.ai_commit.base_url.clone();
            let target = model_discovery_target.get_untracked();
            ai_status.set("Refreshing the model list…".into());
            let send = floem::ext_event::create_ext_action(
                refresh_models_window.scope,
                move |result: Result<Vec<String>, String>| {
                    if target != model_discovery_target.get_untracked() {
                        return;
                    }
                    match result {
                        Ok(models) => {
                            let count = models.len();
                            ai_models.set(models);
                            ai_status.set(format!("Found {count} models."));
                        }
                        Err(error) => ai_status.set(error),
                    }
                },
            );
            std::thread::spawn(move || send(provider.discover_models(&local_url)));
        })
        .disabled(move || {
            !ai_repository_enabled.get()
                || ai_repository_setting.get()
                || ai_loading.get()
                || ai_generating.get()
        })
        .style(compact_action);
    let open_ai_settings_window = ai_window.clone();
    let open_ai_settings = crate::widgets::M3Button::new(|| "AI settings")
        .kind(crate::widgets::ButtonKind::Plain)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
    .on_click_stop(move |_| {
        open_ai_settings_window
            .settings_search_query
            .set("ai-commit".into());
        open_ai_settings_window.settings_modal_visible.set(true);
    })
    .style(compact_action);
    let preview_settings = config;
    let ai_preview = sparrow_scroll(
        label(move || {
            let Some(context) = ai_context.get() else {
                return if ai_loading.get() {
                    "Building a preview from selected files…".into()
                } else {
                    String::new()
                };
            };
            let ai_config = preview_settings.get().ai_commit.clone();
            let [system, user] = crate::ai_commit::prompt_messages(
                &context,
                &ai_config.style,
                &ai_config.language,
            );
            format!("{user}\n\nSystem prompt\n{system}")
        })
        .style(move |s| {
            s.width_full()
                .min_width(0.0)
                .padding(8.0)
                .font_size(11.0)
                .text_overflow(TextOverflow::Wrap)
        }),
    )
    .style(move |s| {
        let config = config.get();
        s.height(98.0)
            .min_height(60.0)
            .width_full()
            .min_width(0.0)
            .background(config.color(SparrowColor::EDITOR_BACKGROUND))
            .border(1.0)
            .border_radius(4.0)
            .border_color(config.color(SparrowColor::SPARROW_BORDER))
    });
    let generate_window = ai_window.clone();
    let generate_cancellation = ai_cancellation.clone();
    let cloud_destination_label = move || {
        let config = config.get();
        match Provider::configured(&config.ai_commit) {
            Ok(provider) => provider.cloud_endpoint().map_or_else(String::new, |endpoint| {
                let model = cloud_model.get();
                if model.trim().is_empty() || !provider.accepts_model(&model) {
                    return "Choose a model using Refresh models.".into();
                }
                format!("Destination {} · Model {model}", endpoint.label())
            }),
            Err(error) => error,
        }
    };
    let generation_disabled = move || {
        ai_generating.get()
            || ai_loading.get()
            || ai_repository_setting.get()
            || ai_context.get().is_none()
            || ai_preview_stale()
            || !ai_repository_enabled.get()
            || !config.get().ai_commit.enabled
            || if use_cloud() {
                let settings = config.get();
                let model = cloud_model.get();
                !cloud_consent.get()
                    || model.trim().is_empty()
                    || Provider::configured(&settings.ai_commit)
                        .is_ok_and(|provider| !provider.accepts_model(&model))
            } else {
                ai_model.get().trim().is_empty()
            }
    };
    let generate = Rc::new(move || {
        if ai_generating.get_untracked() || ai_loading.get_untracked() {
            return;
        }
        let Some(context) = ai_context.get_untracked() else {
            ai_status.set("Build and review the prompt preview first.".into());
            return;
        };
        let Some(root) = generate_window
            .workspace
            .path
            .clone()
            .filter(|_| generate_window.workspace.kind.is_local())
        else {
            ai_status.set("AI commit messages require a local Git project.".into());
            return;
        };
        let ai_config = config.get_untracked().ai_commit.clone();
        if !ai_config.enabled {
            ai_status.set("AI commit messages are disabled in Settings.".into());
            return;
        }
        let checked = ai_checked_files.get_untracked();
        let matches_review =
            ai_reviewed_files.with_untracked(|reviewed| reviewed.as_ref() == Some(&checked));
        if !matches_review || ai_checked_files_dirty.get_untracked() {
            ai_status.set(STALE_PREVIEW_MESSAGE.into());
            return;
        }
        let provider = match Provider::configured(&ai_config) {
            Ok(provider) => provider,
            Err(error) => {
                ai_status.set(error);
                return;
            }
        };
        let endpoint = provider.cloud_endpoint();
        let model = if endpoint.is_some() {
            ai_config.cloud_model.clone()
        } else {
            ai_model.get_untracked()
        };
        let approval = if cloud_consent.get_untracked() {
            approved_cloud.get_untracked()
                .filter(|(target, approved_model)| Some(target) == endpoint.as_ref() && approved_model == &model)
                .map(|(target, _)| target)
        } else {
            None
        };
        if model.trim().is_empty() {
            ai_status.set("Choose a model in Settings before generating.".into());
            return;
        }
        if !provider.accepts_model(&model) {
            ai_status.set("Choose a model for this family using Refresh models.".into());
            return;
        }
        if endpoint.is_some() && approval.is_none() {
            ai_status.set("Review and approve sending the prompt to this provider.".into());
            return;
        }
        cloud_consent.set(false);
        approved_cloud.set(None);
        ai_generating.set(true);
        ai_status.set(endpoint.as_ref().map_or_else(
            || "Generating on local Ollama…".to_owned(),
            |target| format!("Sending the reviewed prompt to {}…", target.label()),
        ));
        let (cancel_sender, cancel_receiver) = tokio::sync::oneshot::channel();
        *generate_cancellation.lock() = Some(cancel_sender);
        let completion_cancellation = generate_cancellation.clone();
        let message_doc = doc.get_untracked();
        let message_revision = message_doc.rev();
        let can_fill_draft = message_doc.buffer.with_untracked(|buffer| buffer.is_empty());
        let send = floem::ext_event::create_ext_action(
            generate_window.scope,
            move |result: Result<Option<String>, String>| {
                ai_generating.set(false);
                let request_active = completion_cancellation.lock().take().is_some();
                match result {
                    Ok(Some(message)) if request_active && ai_reviewed_files.with_untracked(Option::is_some) => {
                        if can_fill_draft && message_doc.rev() == message_revision {
                            message_doc.reload(lapce_xi_rope::Rope::from(message), false);
                            ai_status.set(String::new());
                            ai_open.set(false);
                        } else {
                            ai_suggestion.set(message);
                            ai_status.set(String::new());
                            ai_options_open.set(false);
                            ai_open.set(true);
                        }
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        ai_reviewed_files.set(None);
                        ai_status.set(STALE_PREVIEW_MESSAGE.into());
                    }
                    Err(error) => ai_status.set(error),
                }
            },
        );
        std::thread::spawn(move || {
            let result = match crate::ai_commit::repository_ai_enabled(&root) {
                Ok(true) => match endpoint {
                    Some(endpoint) => (|| {
                        // Git status can stay unchanged when the contents of a
                        // modified file change again. Rebuild locally before sending.
                        let current = crate::ai_commit::build_context_for_style(
                            &root,
                            &checked,
                            ai_config.max_diff_chars,
                            &ai_config.exclude_globs,
                            &ai_config.style,
                        )?;
                        if current != context {
                            return Ok(None);
                        }
                        crate::ai_commit::generate_cloud_message(
                            &endpoint,
                            approval.as_ref(),
                            &model,
                            &ai_config.style,
                            &ai_config.language,
                            &context,
                            cancel_receiver,
                        )
                        .map(Some)
                    })(),
                    None => crate::ai_commit::generate_message_cancellable(
                        &ai_config.base_url,
                        &model,
                        &ai_config.style,
                        &ai_config.language,
                        &context,
                        cancel_receiver,
                    ).map(Some),
                },
                Ok(false) => Err("AI features are disabled for this repository.".into()),
                Err(error) => Err(error),
            };
            send(result);
        });
    });
    let generate_from_review = generate.clone();
    let generate_button = crate::widgets::M3Button::new(|| "Send reviewed prompt")
        .kind(crate::widgets::ButtonKind::Primary)
        .colors(move || commit_colors(config))
        .disabled(generation_disabled)
        .into_view()
        .on_click_stop(move |_| generate_from_review())
        .style(compact_action)
        .style(move |s| s.apply_if(
            ai_generating.get() || !use_cloud() || ai_suggestion.with(|text| !text.is_empty()),
            |s| s.hide(),
        ));
    let start_ai_window = ai_window.clone();
    let provider_chooser_open = create_rw_signal(false);
    let provider_saving = create_rw_signal(false);
    let provider_status = create_rw_signal(String::new());
    let start_preview = Rc::new(move |generate_local: bool| {
        if ai_loading.get_untracked()
            || ai_generating.get_untracked()
            || busy.get_untracked()
        {
            return;
        }
        let ai_config = config.get_untracked().ai_commit.clone();
        if !ai_config.enabled {
            ai_status.set("AI commit messages are disabled in Settings.".into());
            return;
        }
        let Some(root) = start_ai_window
            .workspace
            .path
            .clone()
            .filter(|_| start_ai_window.workspace.kind.is_local())
        else {
            ai_status.set("AI commit messages require a local project.".into());
            return;
        };
        let selected = ai_checked_files.get_untracked();
        if selected.is_empty() {
            ai_status.set("Select files to include before building the preview.".into());
            return;
        }
        if ai_config.needs_provider_choice() {
            provider_status.set(String::new());
            provider_chooser_open.set(true);
            return;
        }
        provider_chooser_open.set(false);
        if ai_checked_files_dirty.get_untracked() {
            ai_status.set(SAVE_CHECKED_FILES_MESSAGE.into());
            return;
        }
        let configured_model = if use_cloud() { &ai_config.cloud_model } else { &ai_config.model };
        let needs_configuration = configured_model.trim().is_empty()
            || Provider::configured(&ai_config)
                .map_or(true, |provider| !provider.accepts_model(configured_model));
        let generate_now = generate_local && !use_cloud() && !needs_configuration;
        ai_open.set(!generate_now);
        ai_options_open.set(!generate_local || needs_configuration);
        ai_model.set(configured_model.clone());
        ai_reviewed_files.set(Some(selected.clone()));
        cloud_consent.set(false);
        ai_context.set(None);
        ai_suggestion.set(String::new());
        ai_loading.set(true);
        ai_status.set("Preparing checked changes…".into());
        let generate = generate.clone();
        let send = floem::ext_event::create_ext_action(
            start_ai_window.scope,
            move |result: Result<(bool, Option<crate::ai_commit::PromptContext>), String>| {
                ai_loading.set(false);
                match result {
                    Ok((enabled, context)) => {
                        ai_repository_enabled.set(enabled);
                        if let Some(context) = context {
                            ai_status.set(format!(
                                "{} selected · {} redacted{}",
                                context.paths.len(),
                                context.redacted_values,
                                if context.truncated { " · Diff truncated" } else { "" },
                            ));
                            ai_context.set(Some(context));
                            if generate_now && ai_reviewed_files.with_untracked(Option::is_some) {
                                generate();
                            }
                        } else {
                            ai_open.set(true);
                            ai_options_open.set(true);
                            ai_status.set("AI features are disabled for this repository. Re-enable them below to use this preview.".into());
                        }
                    }
                    Err(error) => ai_status.set(error),
                }
            },
        );
        std::thread::spawn(move || {
            let result = crate::ai_commit::repository_ai_enabled(&root).and_then(|enabled| {
                let context = if enabled {
                    Some(crate::ai_commit::build_context_for_style(
                        &root,
                        &selected,
                        ai_config.max_diff_chars,
                        &ai_config.exclude_globs,
                        &ai_config.style,
                    )?)
                } else {
                    None
                };
                Ok((enabled, context))
            });
            send(result);
        });
    });
    let start_suggestion = start_preview.clone();
    let open_options = start_preview.clone();
    let ai_action_unavailable = move || {
        busy.get()
            || ai_loading.get()
            || ai_generating.get()
            || ai_repository_setting.get()
            || provider_saving.get()
            || !config.get().ai_commit.enabled
    };
    let suggest: Rc<dyn Fn()> = Rc::new(move || {
        if !ai_action_unavailable() {
            start_suggestion(true);
        }
    });
    let suggest_action = source.suggest_commit_message;
    suggest_action.set(Some(suggest.clone()));
    let suggest_from_button = suggest.clone();
    let keypress = window.common.keypress;
    let suggest_command: &'static str =
        crate::command::SparrowWorkbenchCommand::SuggestCommitMessage.into();
    let ai_button = crate::widgets::clickable_icon(
        || SparrowIcons::LIGHTBULB,
        move || suggest_from_button(),
        move || ai_open.get() && !ai_options_open.get(),
        ai_action_unavailable,
        move || {
            keypress.with(|keys| {
                keys.command_keymaps
                    .get(suggest_command)
                    .and_then(|maps| maps.first())
                    .map_or_else(
                        || "Suggest commit message".to_owned(),
                        |map| {
                            let shortcut = map.key.iter()
                                .map(|press| press.label())
                                .collect::<Vec<_>>()
                                .join(" ");
                            format!("Suggest commit message ({shortcut})")
                        },
                    )
            })
        },
        config,
    );
    let ai_options_button = crate::widgets::clickable_icon(
        || SparrowIcons::DROPDOWN_ARROW,
        move || open_options(false),
        move || ai_open.get() && ai_options_open.get(),
        ai_action_unavailable,
        || "AI Commit options",
        config,
    );

    let provider_buttons = crate::config::ai_commit::AiCommitConfig::PROVIDERS.map(
        |(id, name)| {
            let window = ai_window.clone();
            let start_preview = start_preview.clone();
            crate::widgets::M3Button::new(move || name)
                .kind(crate::widgets::ButtonKind::Outlined)
                .colors(move || m3_from_config(config))
                .disabled(move || provider_saving.get())
                .into_view()
                .on_click_stop(move |_| {
                    if provider_saving.get_untracked() {
                        return;
                    }
                    provider_saving.set(true);
                    provider_status.set("Saving provider…".into());
                    let window = window.clone();
                    let start_preview = start_preview.clone();
                    let done = floem::ext_event::create_ext_action(window.scope, move |result| {
                        provider_saving.set(false);
                        match result {
                            Ok(()) => {
                                window.reload_config();
                                provider_chooser_open.set(false);
                                start_preview(true);
                            }
                            Err(_) => {
                                provider_status.set("Could not save the provider in IDE settings.".into());
                            }
                        }
                    });
                    std::thread::spawn(move || {
                        done(crate::config::SparrowConfig::scoped_settings_file(None, false)
                            .and_then(|path| crate::config::SparrowConfig::update_scoped_settings(vec![
                                (path, vec![
                                    ("ai-commit".into(), "provider".into(), Some(id.into())),
                                    ("ai-commit".into(), "provider-chosen".into(), Some(true.into())),
                                ]),
                            ])));
                    });
                })
                .style(compact_action)
        },
    );
    let provider_chooser = sparrow_scroll(stack((
        label(|| "Choose a commit message provider"),
        label(|| "Local Ollama keeps the prompt on this device. Cloud providers require setup and your approval before sending source diffs.")
            .style(|s| s.width_full().min_width(0.0).text_overflow(TextOverflow::Wrap)),
        floem::views::stack_from_iter(provider_buttons)
            .style(action_row),
        crate::widgets::M3Button::new(|| "Cancel")
            .kind(crate::widgets::ButtonKind::Plain)
            .colors(move || m3_from_config(config))
            .disabled(move || provider_saving.get())
            .into_view()
            .on_click_stop(move |_| provider_chooser_open.set(false))
            .style(|s| s.align_self(floem::taffy::AlignSelf::Start)),
        label(move || provider_status.get())
            .style(move |s| s.apply_if(provider_status.with(String::is_empty), |s| s.hide())),
    ))
    .style(|s| s.width_full().min_width(0.0).flex_col().gap(8.0).padding(8.0)))
    .style(move |s| {
        s.width_full().min_width(0.0).min_height(0.0).max_height_pct(45.0)
            .apply_if(!provider_chooser_open.get(), |s| s.hide())
    });

    let cancel_request = ai_cancellation.clone();
    let cancel_button = crate::widgets::M3Button::new(|| "Cancel generation")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
    .on_click_stop(move |_| {
        if let Some(cancel) = cancel_request.lock().take() {
            let _ = cancel.send(());
            ai_status.set("Cancelling generation…".into());
        }
    })
    .style(compact_action)
    .style(move |s| s.apply_if(!ai_generating.get(), |s| s.hide()));

    let replace_source = source.clone();
    let apply_replace = crate::widgets::M3Button::new(|| "Replace message")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
    .on_click_stop(move |_| {
        let message = ai_suggestion.get_untracked();
        if message.trim().is_empty() {
            return;
        }
        replace_source
            .editor
            .doc()
            .reload(lapce_xi_rope::Rope::from(message), false);
        ai_status
            .set("Suggestion applied. Review the message before committing.".into());
        ai_open.set(false);
    })
    .style(move |s| s.apply_if(ai_suggestion.get().trim().is_empty(), |s| s.hide()));
    let append_source = source.clone();
    let apply_append = crate::widgets::M3Button::new(|| "Append message")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
    .on_click_stop(move |_| {
        let suggestion = ai_suggestion.get_untracked();
        if suggestion.trim().is_empty() {
            return;
        }
        let existing = append_source
            .editor
            .doc()
            .buffer
            .with_untracked(|buffer| buffer.to_string());
        let message = if existing.trim().is_empty() {
            suggestion
        } else {
            format!("{}\n\n{}", existing.trim_end(), suggestion)
        };
        append_source
            .editor
            .doc()
            .reload(lapce_xi_rope::Rope::from(message), false);
        ai_status.set(
            "Suggestion appended. Review the message before committing.".into(),
        );
        ai_open.set(false);
    })
    .style(move |s| s.apply_if(ai_suggestion.get().trim().is_empty(), |s| s.hide()));
    let repository_setting_window = ai_window.clone();
    let repository_setting_cancellation = ai_cancellation.clone();
    let repository_setting_button = crate::widgets::M3Button::new(move || {
            if ai_repository_enabled.get() {
                "Disable AI for this repo"
            } else {
                "Enable AI for this repo"
            }
        }).kind(crate::widgets::ButtonKind::Outlined).colors(move || crate::widgets::m3_from_config(config)).into_view()
    .on_click_stop(move |_| {
        if ai_repository_setting.get_untracked() || ai_loading.get_untracked() {
            return;
        }
        let Some(root) = repository_setting_window
            .workspace
            .path
            .clone()
            .filter(|_| repository_setting_window.workspace.kind.is_local())
        else {
            ai_status.set(
                "Repository-specific preferences require a local Git project."
                    .into(),
            );
            return;
        };
        let enabled = !ai_repository_enabled.get_untracked();
        ai_repository_setting.set(true);
        ai_status.set("Saving this repository's local AI preference…".into());
        if !enabled {
            ai_context.set(None);
            ai_suggestion.set(String::new());
            if let Some(cancel) = repository_setting_cancellation.lock().take() {
                let _ = cancel.send(());
            }
        }
        let send = floem::ext_event::create_ext_action(
            repository_setting_window.scope,
            move |result: Result<(), String>| {
                ai_repository_setting.set(false);
                match result {
                    Ok(()) => {
                        ai_repository_enabled.set(enabled);
                        ai_status.set(if enabled {
                            "AI features enabled for this repository.".into()
                        } else {
                            "AI features disabled for this repository.".into()
                        });
                    }
                    Err(error) => ai_status.set(error),
                }
            },
        );
        std::thread::spawn(move || {
            send(crate::ai_commit::set_repository_ai_enabled(&root, enabled));
        });
    })
    .disabled(move || ai_repository_setting.get() || ai_loading.get());
    let close_cancellation = ai_cancellation.clone();
    let show_cloud_review = move || {
        use_cloud() && !ai_options_open.get() && ai_suggestion.with(String::is_empty)
    };
    let cloud_actions = stack((
        crate::widgets::toggle_row(
            "Approve sending the diff",
            None,
            cloud_consent,
            move |approved| {
                let settings = config.get_untracked();
                let target = if approved {
                    Provider::configured(&settings.ai_commit).ok()
                        .and_then(|provider| provider.cloud_endpoint())
                        .map(|target| (target, cloud_model.get_untracked()))
                } else {
                    None
                };
                approved_cloud.set(target);
            },
            config,
        )
        .disabled(move || ai_context.get().is_none() || ai_preview_stale() || ai_generating.get()),
        stack((generate_button,)).style(action_row),
    ))
    .style(move |s| {
        s.flex_col()
            .gap(3.0)
            .width_full()
            .min_width(0.0)
            .flex_shrink(0.0_f32)
            .apply_if(!show_cloud_review(), |s| s.hide())
    });
    let ai_panel = stack((
        stack((
            label(move || {
                if ai_options_open.get() {
                    "AI Commit options"
                } else if ai_suggestion.with(String::is_empty) {
                    "Review AI diff"
                } else {
                    "Suggested commit message"
                }
            })
            .style(|s| s.font_bold().flex_grow(1.0_f32).min_width(0.0).text_ellipsis()),
            crate::widgets::clickable_icon(
                || SparrowIcons::CLOSE,
                move || {
                    ai_open.set(false);
                    cloud_consent.set(false);
                    approved_cloud.set(None);
                    ai_status.set(String::new());
                    if let Some(cancel) = close_cancellation.lock().take() {
                        let _ = cancel.send(());
                    }
                },
                || false,
                || false,
                || "Close AI Commit",
                config,
            ),
        ))
        .style(|s| s.width_full().items_center().gap(6.0)),
        sparrow_scroll(
            stack((
                stack((
                    model_picker,
                    stack((refresh_models, open_ai_settings, repository_setting_button.style(compact_action)))
                        .style(action_row),
                ))
                .style(move |s| s.flex_col().width_full().min_width(0.0).gap(6.0)
                    .apply_if(!ai_options_open.get(), |s| s.hide())),
                stack((
                    label(cloud_destination_label)
                        .style(move |s| s.width_full().min_width(0.0).font_size(11.0)
                            .text_overflow(TextOverflow::Wrap)
                            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))),
                    ai_preview,
                    label(|| "Provider charges and retention policies apply.")
                        .style(move |s| s.font_size(11.0).width_full().min_width(0.0)
                            .text_overflow(TextOverflow::Wrap)
                            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))),
                ))
                .style(move |s| s.flex_col().width_full().min_width(0.0).gap(4.0)
                    .apply_if(!show_cloud_review(), |s| s.hide())),
                stack((
                    label(move || ai_suggestion.get()).style(move |s| {
                        s.width_full()
                            .min_width(0.0)
                            .text_overflow(TextOverflow::Wrap)
                            .color(config.get().color(SparrowColor::EDITOR_FOREGROUND))
                    }),
                    stack((apply_replace.style(compact_action), apply_append.style(compact_action)))
                        .style(action_row),
                ))
                .style(move |s| s.flex_col().width_full().min_width(0.0).gap(6.0)
                    .apply_if(ai_options_open.get() || ai_suggestion.with(String::is_empty), |s| s.hide())),
            ))
            .style(|s| s.flex_col().width_full().min_width(0.0).padding_right(6.0)),
        )
        .style(move |s| s.width_full().min_width(0.0).min_height(0.0)
            .apply_if(show_cloud_review(), |s| s.flex_basis(0.0).flex_grow(1.0_f32))),
        cloud_actions,
    ))
    .style(move |s| {
        s.flex_col()
            .min_width(0.0)
            .min_height(0.0)
            .max_height_pct(43.0)
            .apply_if(show_cloud_review(), |s| s.height_pct(43.0))
            .margin_top(5.0)
            .margin_horiz(7.0)
            .gap(4.0)
            .padding(8.0)
            .border(1.0)
            .border_radius(6.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
            .apply_if(!ai_open.get(), |s| s.hide())
    });

    let ai_status_text = move || {
        if ai_preview_stale() && ai_context.with(Option::is_some) && !ai_generating.get() {
            if ai_checked_files_dirty.get() {
                SAVE_CHECKED_FILES_MESSAGE.into()
            } else {
                STALE_PREVIEW_MESSAGE.into()
            }
        } else {
            ai_status.get()
        }
    };
    let ai_feedback = stack((
        label(ai_status_text).style(move |s| {
            s.flex_grow(1.0_f32)
                .min_width(0.0)
                .font_size(11.0)
                .text_overflow(TextOverflow::Wrap)
                .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
        }),
        cancel_button,
    ))
    .style(move |s| {
        s.width_full()
            .min_width(0.0)
            .items_center()
            .flex_shrink(0.0_f32)
            .gap(4.0)
            .padding_horiz(8.0)
            .apply_if(ai_status_text().is_empty() && !ai_generating.get(), |s| s.hide())
    });
    let group = move |unversioned: bool, open: floem::reactive::RwSignal<bool>| {
        let selection = create_memo(move |_| {
            untracked.with(|untracked| {
                files.with(|items| {
                    items
                        .values()
                        .filter(|(diff, _)| {
                            untracked.contains(diff.path()) == unversioned
                        })
                        .fold((0, 0), |(total, selected), (_, checked)| {
                            (total + 1, selected + usize::from(*checked))
                        })
                })
            })
        });
        let count = move || selection.with(|(total, _)| *total);
        stack((
            stack((
                crate::widgets::tree_chevron(config, move || open.get(), || true)
                    .on_click_stop(move |_| open.update(|v| *v = !*v))
                    .style(|s| s.margin_right(6.0)),
                M3Checkbox::tri(move || {
                    selection.with(|&(total, selected)| {
                        CheckboxState::from_selection(total, selected)
                    })
                })
                .compact()
                .config(config)
                .colors(move || commit_colors(config))
                .on_change(move |selected| {
                    untracked.with_untracked(|untracked| {
                        files.update(|items| {
                            for (diff, checked) in items.values_mut() {
                                if untracked.contains(diff.path()) == unversioned {
                                    *checked = selected;
                                }
                            }
                        });
                    });
                })
                .into_view(),
                label(move || {
                    if unversioned {
                        "Unversioned Files"
                    } else {
                        "Changes"
                    }
                })
                .on_click_stop(move |_| {
                    open.update(|expanded| *expanded = !*expanded)
                })
                .style(|s| s.font_bold().text_ellipsis().min_width(0.0)),
                label(move || {
                    let total = count();
                    let noun = if total == 1 { "file" } else { "files" };
                    format!("{total} {noun}")
                })
                .style(move |s| {
                    s.flex_shrink(0.0_f32).font_size(11.0).color(
                        config.get().color(SparrowColor::PANEL_FOREGROUND_DIM),
                    )
                }),
            ))
            .style(move |s| {
                s.height(24.0)
                    .flex_shrink(0.0_f32)
                    .width_full()
                    .min_width(0.0)
                    .items_center()
                    .gap(5.0)
                    .padding_horiz(5.0)
                    .border_radius(4.0)
                    .background(
                        config.get().color(SparrowColor::PANEL_HOVERED_BACKGROUND),
                    )
            }),
            file_diffs_view(source.clone(), unversioned)
                .style(move |s| s.apply_if(!open.get(), |s| s.hide())),
        ))
        .style(move |s| {
            s.width_full()
                .flex_col()
                .flex_shrink(0.0_f32)
                .apply_if(count() == 0, |s| s.hide())
        })
    };
    let commit_button = crate::widgets::M3Button::new(move || {
        if busy.get() {
            "Committing…"
        } else if amend.get() {
            "Amend Commit"
        } else {
            "Commit"
        }
    })
    .kind(crate::widgets::ButtonKind::Primary)
    .colors(move || commit_colors(config))
    .into_view()
    .on_click_stop(move |_| commit.commit())
    .disabled(move || busy.get())
    .style(compact_action);
    let commit_button_id = commit_button.id();
    commit_action.set(Some(commit_button_id));
    let push_button = crate::widgets::M3Button::new(|| "Commit and Push…")
        .kind(crate::widgets::ButtonKind::Outlined)
        .colors(move || crate::widgets::m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| push.commit_with_options(true))
        .disabled(move || busy.get())
        .style(compact_action);
    let pending_window = window.clone();
    let pending_push_button = crate::widgets::M3Button::new(move || {
        lease.with(|pending| {
            pending
                .as_ref()
                .map(|pending| format!("{}…", pending.label()))
                .unwrap_or_default()
        })
    })
    .kind(crate::widgets::ButtonKind::Outlined)
    .colors(move || crate::widgets::m3_from_config(config))
    .into_view()
    .on_click_stop(move |_| {
        let Some(pending) = lease.get_untracked() else {
            return;
        };
        let label = pending.label();
        let source = pending_source.clone();
        let alert_active = pending_window.alert_data.active;
        pending_window.show_alert(
            label.into(),
            pending.confirmation(),
            vec![crate::widgets::alert::AlertButton {
                text: label.into(),
                action: Rc::new(move || {
                    alert_active.set(false);
                    source.push_pending_amend(pending.clone());
                }),
            }],
        );
    })
    .disabled(move || busy.get())
    .style(compact_action)
    .style(move |s| s.apply_if(lease.with(Option::is_none), |s| s.hide()));
    let message_view = stack((
        editor_view(editor.get_untracked(), debug, active)
            .style(move |s| s.width(message_width.get().max(40.0) as f32)),
        label(|| "Commit Message").style(move |s| {
            s.absolute()
                .color(config.get().color(SparrowColor::EDITOR_DIM))
                .apply_if(!empty_message.get(), |s| s.hide())
        }),
    ))
    .style(|s| s.absolute().min_size_pct(100.0, 100.0).padding(8.0));
    let message_id = message_view.id();
    let message_window = window.clone();
    let message_view = message_view
        .keyboard_navigable()
        .on_event(EventListener::KeyDown, move |event| {
            if let Event::KeyDown(key) = event
                && message_window.key_down(key)
            {
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        })
        .on_event_cont(EventListener::FocusGained, move |_| {
            focus.set(Focus::Panel(PanelKind::SourceControl));
        })
        .on_event_stop(EventListener::PointerDown, move |event| {
            focus.set(Focus::Panel(PanelKind::SourceControl));
            message_id.request_focus();
            if let Event::PointerDown(pointer) = event.clone().offset((8.0, 8.0)) {
                message_id.request_active();
                editor.get_untracked().pointer_down(&pointer);
            }
        })
        .on_event_stop(EventListener::PointerMove, move |event| {
            if let Event::PointerMove(pointer) = event.clone().offset((8.0, 8.0)) {
                editor.get_untracked().pointer_move(&pointer);
            }
        })
        .on_event_stop(EventListener::PointerUp, move |event| {
            if let Event::PointerUp(pointer) = event.clone().offset((8.0, 8.0)) {
                editor.get_untracked().pointer_up(&pointer);
            }
        });
    stack((
        super::chrome::header(
            window.clone(),
            PanelKind::SourceControl,
            "Commit",
            floem::views::empty(),
        ),
        stack((
            crate::widgets::clickable_icon(
                || SparrowIcons::LOGCAT_REFRESH,
                move || refresh_source.refresh(),
                || false,
                || false,
                || "Refresh changes",
                config,
            ),
            crate::widgets::clickable_icon(
                || SparrowIcons::SCM,
                move || window.show_panel(PanelKind::GitHistory),
                || false,
                || false,
                || "Show Git Log",
                config,
            ),
            crate::widgets::clickable_icon(
                || SparrowIcons::FOLD_DOWN,
                move || {
                    tracked_open.set(true);
                    new_open.set(true);
                },
                || false,
                || false,
                || "Expand all change groups",
                config,
            ),
            crate::widgets::clickable_icon(
                || SparrowIcons::FOLD_UP,
                move || {
                    tracked_open.set(false);
                    new_open.set(false);
                },
                || false,
                || false,
                || "Collapse all change groups",
                config,
            ),
        ))
        .style(|s| {
            s.height(28.0)
                .flex_shrink(0.0_f32)
                .gap(2.0)
                .items_center()
                .padding_horiz(7.0)
        }),
        sparrow_scroll(
            stack((group(false, tracked_open), group(true, new_open))).style(|s| {
                s.flex_col()
                    .width_full()
                    .min_width(0.0)
                    .padding_horiz(7.0)
                    .gap(3.0)
            }),
        )
        .style(|s| {
            s.flex_grow(1.0_f32)
                .flex_basis(0.0)
                .min_height(48.0)
                .width_full()
                .min_width(0.0)
        }),
        stack((
            stack((
                M3Checkbox::new(move || amend.get())
                    .compact()
                    .label(|| "Amend last commit")
                    .config(config)
                    .colors(move || commit_colors(config))
                    .on_change(move |checked| amend_source.set_amend(checked))
                    .into_view(),
                ai_button,
                ai_options_button,
            ))
            .style(|s| s.items_center().gap(3.0).min_width(0.0)),
            label(move || format!("{} selected", selected_file_count.get())).style(
                move |s| {
                    s.min_width(0.0).text_ellipsis().font_size(11.0).color(
                        config.get().color(SparrowColor::PANEL_FOREGROUND_DIM),
                    )
                },
            ),
        ))
        .style(move |s| {
            s.min_height(28.0)
                .flex_shrink(0.0_f32)
                .width_full()
                .gap(6.0)
                .padding_horiz(7.0)
                .items_center()
                .justify_between()
                .border_top(1.0)
                .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
        }),
        container(
            sparrow_scroll(message_view)
                .on_move(move |point| origin.set(point + (8.0, 8.0)))
                .on_scroll(move |rect| viewport.set(rect))
                .style(|s| s.absolute().size_full()),
        )
        .on_resize(move |rect| message_width.set((rect.width() - 18.0).max(40.0)))
        .style(move |s| {
            let config = config.get();
            s.height_pct(if ai_open.get() || provider_chooser_open.get() {
                28.0
            } else {
                41.0
            })
            .min_height(64.0)
            .flex_shrink(0.0_f32)
            .margin_horiz(7.0)
            .border(1.0)
            .border_radius(4.0)
            .border_color(config.color(SparrowColor::SPARROW_BORDER))
        }),
        provider_chooser,
        ai_panel,
        ai_feedback,
        label(move || status.get()).style(move |s| {
            s.width_full()
                .max_height(72.0)
                .padding_horiz(8.0)
                .font_size(11.0)
                .apply_if(status.with(|s| s.is_empty()), |s| s.hide())
        }),
        stack((commit_button, push_button, pending_push_button))
            .style(action_row)
            .style(|s| s.padding_horiz(7.0).padding_vert(6.0)),
    ))
    .style(|s| s.absolute().size_full().flex_col().font_size(13.0))
    .on_cleanup(move || {
        if let Some(cancel) = ai_cancellation.lock().take() {
            let _ = cancel.send(());
        }
        if commit_action.get_untracked() == Some(commit_button_id) {
            commit_action.set(None);
        }
        if suggest_action.with_untracked(|current| {
            current.as_ref().is_some_and(|current| Rc::ptr_eq(current, &suggest))
        }) {
            suggest_action.set(None);
        }
    })
}
