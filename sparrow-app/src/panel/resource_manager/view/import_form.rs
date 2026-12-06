//! Resource imports and new Android resource values.

use crate::config::icon::SparrowIcons;
use crate::panel::resource_manager::{
    AssetImportConflictPolicy, AssetImportPlan, AssetImportUndo, Kind, Variant,
    apply_asset_import_with_undo, create_value, preview_asset_font_import,
    preview_asset_group_duplicate, preview_asset_import_batch_with_policy,
    preview_asset_replace,
};
use crate::text_input::{TextField, m3_from_config};
use crate::{
    widgets::{
        IconButtonStyle,
        file_picker::{FileDialogOptions, open_file},
        sparrow_scroll,
    },
    window_tab::WindowTabData,
};
use floem::{
    IntoView, View,
    event::{Event, EventListener, EventPropagation},
    reactive::{
        RwSignal, Scope, SignalGet, SignalUpdate, SignalWith, create_effect,
        create_rw_signal,
    },
    views::{Decorators, container, label, stack},
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};
#[derive(Clone, Copy, PartialEq, Eq)]
enum PubGetState {
    Hidden,
    Offer,
    Running,
    Complete,
    Failed,
}

#[derive(Clone, Copy)]
pub(super) struct ImportForm {
    import_open: RwSignal<bool>,
    create_kind: RwSignal<Option<Kind>>,
    source: RwSignal<String>,
    selected_sources: RwSignal<Vec<PathBuf>>,
    duplicate_group: RwSignal<Option<Vec<Variant>>>,
    destination: RwSignal<String>,
    replace_target: RwSignal<Option<PathBuf>>,
    register_font: RwSignal<bool>,
    font_family: RwSignal<String>,
    font_weight: RwSignal<String>,
    font_style: RwSignal<String>,
    conflict_policy: RwSignal<AssetImportConflictPolicy>,
    error: RwSignal<String>,
    preview: RwSignal<String>,
    pending_plan: RwSignal<Option<AssetImportPlan>>,
    importing: RwSignal<bool>,
    pub_get_state: RwSignal<PubGetState>,
    pub(super) last_undo: RwSignal<Option<AssetImportUndo>>,
}

fn source_selection_label(paths: &[PathBuf]) -> String {
    match paths {
        [path] => path.to_string_lossy().into_owned(),
        [] => String::new(),
        paths => format!("{} files selected", paths.len()),
    }
}

fn source_selection_matches(label: &str, paths: &[PathBuf]) -> bool {
    match paths {
        [path] => label == path.to_string_lossy(),
        [] => false,
        paths => label == format!("{} files selected", paths.len()),
    }
}

fn source_paths_from_input(source: &str, selected: &[PathBuf]) -> Vec<PathBuf> {
    if source_selection_matches(source, selected) {
        selected.to_vec()
    } else {
        source
            .lines()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .collect()
    }
}

fn suggested_asset_destination(paths: &[PathBuf]) -> &'static str {
    let Some(first) = paths.first() else {
        return "assets/";
    };
    let category = |path: &Path| {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => {
                Some("assets/images/")
            }
            "ttf" | "otf" | "woff" | "woff2" => Some("assets/fonts/"),
            "svg" | "ico" | "icns" => Some("assets/icons/"),
            "json" | "yaml" | "yml" | "csv" | "tsv" | "xml" | "txt" => {
                Some("assets/data/")
            }
            _ => None,
        }
    };
    let Some(destination) = category(first) else {
        return "assets/";
    };
    if paths.iter().all(|path| category(path) == Some(destination)) {
        destination
    } else {
        "assets/"
    }
}

fn suggest_destination_if_default(destination: RwSignal<String>, paths: &[PathBuf]) {
    if destination.get_untracked() == "assets/" {
        destination.set(suggested_asset_destination(paths).into());
    }
}

fn font_registration_available(source: &str, selected: &[PathBuf]) -> bool {
    let paths = source_paths_from_input(source, selected);
    matches!(paths.as_slice(), [path] if path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "ttf" | "otf")))
}

fn append_dropped_source(
    paths: &mut Vec<PathBuf>,
    path: PathBuf,
) -> Result<bool, String> {
    if !path.is_file() {
        return Err(format!("Drop a file, not a folder: {}", path.display()));
    }
    if paths.contains(&path) {
        return Ok(false);
    }
    paths.push(path);
    Ok(true)
}

impl ImportForm {
    pub(super) fn new() -> Self {
        Self {
            import_open: create_rw_signal(false),
            create_kind: create_rw_signal(None),
            source: create_rw_signal(String::new()),
            selected_sources: create_rw_signal(Vec::new()),
            duplicate_group: create_rw_signal(None),
            destination: create_rw_signal(String::from("assets/")),
            replace_target: create_rw_signal(None),
            register_font: create_rw_signal(false),
            font_family: create_rw_signal(String::new()),
            font_weight: create_rw_signal(String::from("400")),
            font_style: create_rw_signal(String::from("normal")),
            conflict_policy: create_rw_signal(AssetImportConflictPolicy::Skip),
            error: create_rw_signal(String::new()),
            preview: create_rw_signal(String::new()),
            pending_plan: create_rw_signal(None),
            importing: create_rw_signal(false),
            pub_get_state: create_rw_signal(PubGetState::Hidden),
            last_undo: create_rw_signal(None),
        }
    }

    pub(super) fn is_busy(self) -> bool {
        self.importing.get() || self.pub_get_state.get() == PubGetState::Running
    }

    pub(super) fn record_undo(self, undo: AssetImportUndo) {
        self.last_undo.set(Some(undo));
    }

    pub(super) fn undo_last_import(self, refresh: RwSignal<u64>, scope: Scope) {
        if self.is_busy() {
            return;
        }
        let Some(undo) = self.last_undo.get_untracked() else {
            return;
        };
        let changed_pubspec = undo.changes_pubspec();
        self.importing.set(true);
        let send = floem::ext_event::create_ext_action(scope, move |result| {
            self.importing.set(false);
            match result {
                Ok(()) => {
                    self.last_undo.set(None);
                    refresh.update(|n| *n += 1);
                    if changed_pubspec {
                        self.pub_get_state.set(PubGetState::Offer);
                        self.import_open.set(true);
                        self.error.set(
                            "Last asset change undone. Run flutter pub get to refresh package resolution, or choose Not now.".into(),
                        );
                    } else {
                        self.import_open.set(false);
                        self.error.set(String::new());
                    }
                }
                Err(message) => {
                    self.import_open.set(true);
                    self.error.set(message);
                }
            }
        });
        std::thread::spawn(move || send(undo.revert()));
    }

    pub(super) fn show(self, kind: Option<Kind>, source: &str, destination: &str) {
        self.create_kind.set(kind);
        self.source.set(source.into());
        self.selected_sources.set(Vec::new());
        self.duplicate_group.set(None);
        self.destination.set(destination.into());
        self.replace_target.set(None);
        self.register_font.set(false);
        self.font_family.set(String::new());
        self.font_weight.set("400".into());
        self.font_style.set("normal".into());
        self.conflict_policy.set(AssetImportConflictPolicy::Skip);
        self.error.set(String::new());
        self.preview.set(String::new());
        self.pending_plan.set(None);
        self.pub_get_state.set(PubGetState::Hidden);
        self.import_open.set(true);
    }

    pub(super) fn show_duplicate(self, source: &Path, destination: &str) {
        self.show(None, &source.to_string_lossy(), destination);
        self.conflict_policy
            .set(AssetImportConflictPolicy::KeepBoth);
    }

    pub(super) fn show_duplicate_group(
        self,
        variants: &[Variant],
        destination: &str,
    ) {
        if variants.is_empty() {
            return;
        }
        let paths = variants
            .iter()
            .map(|variant| variant.path.clone())
            .collect::<Vec<_>>();
        self.show(
            None,
            &format!("{} files selected", paths.len()),
            destination,
        );
        self.selected_sources.set(paths);
        self.duplicate_group.set(Some(variants.to_vec()));
        self.conflict_policy
            .set(AssetImportConflictPolicy::KeepBoth);
    }

    pub(super) fn show_replace(self, target: &Path) {
        self.show(None, "", "");
        self.replace_target.set(Some(target.to_path_buf()));
        self.conflict_policy.set(AssetImportConflictPolicy::Replace);
    }

    pub(super) fn view(
        self,
        window: Rc<WindowTabData>,
        import_root: Option<PathBuf>,
        module: RwSignal<String>,
        refresh: RwSignal<u64>,
        scope: Scope,
    ) -> impl View {
        let Self {
            import_open,
            create_kind,
            source,
            selected_sources,
            duplicate_group,
            destination,
            replace_target,
            register_font,
            font_family,
            font_weight,
            font_style,
            conflict_policy,
            error,
            preview,
            pending_plan,
            importing,
            pub_get_state,
            last_undo,
        } = self;
        let config = window.common.config;
        create_effect(move |_| {
            source.get();
            duplicate_group.get();
            destination.get();
            replace_target.get();
            register_font.get();
            font_family.get();
            font_weight.get();
            font_style.get();
            conflict_policy.get();
            preview.set(String::new());
            pending_plan.set(None);
        });
        let pub_get_root = import_root.clone();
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
        let browse_source = source;
        let browse_preview = preview;
        let browse_destination = destination;
        let browse_replace_target = replace_target;
        let browse = crate::widgets::icon_button(
            || SparrowIcons::DIRECTORY,
            || "Browse",
            config,
            IconButtonStyle::default,
        )
        .on_click_stop(move |_| {
            let source = browse_source;
            let selected_sources = selected_sources;
            let preview = browse_preview;
            let pending_plan = pending_plan;
            let replace_target = browse_replace_target.get_untracked();
            let options = if replace_target.is_some() {
                FileDialogOptions::new().title("Choose replacement file")
            } else {
                FileDialogOptions::new()
                    .title("Choose resource files")
                    .multi_selection()
            };
            open_file(options, config, move |info| {
                if let Some(paths) = info.map(|info| info.path().clone())
                    && !paths.is_empty()
                {
                    let source_label = source_selection_label(&paths);
                    if replace_target.is_none() {
                        suggest_destination_if_default(browse_destination, &paths);
                    }
                    selected_sources.set(paths);
                    source.set(source_label);
                    preview.set(String::new());
                    pending_plan.set(None);
                }
            });
        })
        .disabled(move || importing.get())
        .style(move |s| s.apply_if(create_kind.get().is_some(), |s| s.hide()));
        let form = stack((
                  label(move || if duplicate_group.get().is_some() {
                      "Duplicate resolution group"
                  } else { match create_kind.get() {
                      Some(Kind::Color) => "New color resource",
                      Some(Kind::String) => "New string resource",
                      _ if replace_target.get().is_some() => "Replace asset",
                      _ => "Import resource"
                  }}).style(|s| s.font_bold()),
                  sparrow_scroll(stack((
                      TextField::new(source)
                          .colors(move || m3_from_config(config))
                          .placeholder("Source or replacement file path / resource value")
                          .trailing_icon(browse)
                          .disabled(move || importing.get()),
                      label(move || {
                          import_open.get();
                          let replacing = replace_target.get().is_some();
                          #[cfg(target_os = "linux")]
                          if crate::widgets::file_picker::wayland_activation::has_wayland_owner() {
                              return if replacing {
                                  "Use Browse to choose the replacement file."
                              } else {
                                  "Use Browse to choose one or more files."
                              };
                          }
                          if replacing {
                              "Drop one replacement file here, or use Browse…"
                          } else {
                              "Drop one or more files here, or use Browse…"
                          }
                      })
                          .style(move |s| s.apply_if(create_kind.get().is_some(), |s| s.hide())),
                      TextField::new(destination)
                          .colors(move || m3_from_config(config))
                          .placeholder("Destination path / resource name")
                          .disabled(move || importing.get())
                          .style(move |s| s.apply_if(replace_target.get().is_some(), |s| s.hide())),
                      label(move || replace_target.get().map_or_else(String::new, |target| format!("Destination: {}", target.display())))
                          .style(move |s| s.apply_if(replace_target.get().is_none(), |s| s.hide())),
                      crate::widgets::toggle_row(
                          "Register as a Flutter font",
                          Some("One .ttf or .otf file; family, weight, and style are explicit."),
                          register_font,
                          |_| {},
                          config,
                      )
                          .style(move |s| {
                              s.apply_if(
                                  create_kind.get().is_some()
                                      || replace_target.get().is_some()
                                      || !font_registration_available(
                                          &source.get(),
                                          &selected_sources.get(),
                                      ),
                                  |s| s.hide(),
                              )
                          }),
                      TextField::new(font_family)
                          .colors(move || m3_from_config(config))
                          .placeholder("Flutter font family name")
                          .disabled(move || importing.get())
                          .style(move |s| s.apply_if(!register_font.get(), |s| s.hide())),
                      TextField::new(font_weight)
                          .colors(move || m3_from_config(config))
                          .placeholder("Font weight (100–900 in steps of 100; default 400)")
                          .disabled(move || importing.get())
                          .style(move |s| s.apply_if(!register_font.get(), |s| s.hide())),
                      stack((
                          label(|| "Style:"),
                          crate::widgets::M3RadioGroup::new(
                              font_style,
                              ["normal".to_string(), "italic".to_string()],
                          )
                              .colors(move || m3_from_config(config))
                              .into_view(),
                      ))
                          .style(move |s| {
                              s.items_center()
                                  .gap(8.0)
                                  .apply_if(!register_font.get(), |s| s.hide())
                          }),
                      label(|| "Font weight and style are not inferred from the filename. Import additional family variants one file at a time.")
                          .style(move |s| s.apply_if(!register_font.get(), |s| s.hide())),
                      label(|| "Uniform file types suggest images, fonts, icons, or data folders; mixed or unknown files use assets/.")
                          .style(move |s| s.apply_if(create_kind.get().is_some() || replace_target.get().is_some(), |s| s.hide())),
                      stack((
                          label(|| "If a name already exists:"),
                          crate::widgets::M3RadioGroup::new(
                              conflict_policy,
                              [
                                  AssetImportConflictPolicy::Skip,
                                  AssetImportConflictPolicy::Replace,
                                  AssetImportConflictPolicy::KeepBoth,
                              ],
                          )
                              .colors(move || m3_from_config(config))
                              .into_view(),
                          label(|| "Replace backs up the old file for Undo; Keep both adds _2, _3, and so on. Duplicate names in one selection are skipped."),
                      ))
                          .style(move |s| {
                              s.flex_col()
                                  .gap(4.0)
                                  .apply_if(create_kind.get().is_some() || replace_target.get().is_some() || duplicate_group.get().is_some(), |s| s.hide())
                          }),
                      label(|| "Scale folders are preserved as one resolution-aware asset; the new base path is registered once.")
                          .style(move |s| s.apply_if(duplicate_group.get().is_none(), |s| s.hide())),
                      sparrow_scroll(label(move || preview.get()))
                          .style(move |s| s.width_full().max_height(180.0).apply_if(preview.get().is_empty(), |s| s.hide())),
                      label(move || error.get()),
                  )).style(|s| s.flex_col().width_full().gap(12.0)))
                      .style(|s| s.width_full().min_height(0.0)),
                  crate::widgets::action_group((
                          crate::widgets::M3Button::new(move || match pub_get_state.get() {
                                  PubGetState::Offer | PubGetState::Failed => "Not now",
                                  PubGetState::Complete => "Close",
                                  _ => "Cancel",
                              }).kind(crate::widgets::ButtonKind::Outlined).colors(move || crate::widgets::m3_from_config(config)).into_view()
                              .disabled(move || importing.get() || pub_get_state.get() == PubGetState::Running)
                              .on_click_stop(move |_| {
                                  pub_get_state.set(PubGetState::Hidden);
                                  import_open.set(false);
                              }),
                          crate::widgets::M3Button::new(move || match pub_get_state.get() {
                                  PubGetState::Offer => "Run flutter pub get",
                                  PubGetState::Running => "Resolving dependencies…",
                                  PubGetState::Complete => "Close",
                                  PubGetState::Failed => "Retry flutter pub get",
                                  PubGetState::Hidden => {
                                      if create_kind.get().is_some() {
                                          "Create"
                                      } else if duplicate_group.get().is_some() && pending_plan.get().is_some() {
                                          "Apply group duplicate"
                                      } else if pending_plan.get().is_some() && replace_target.get().is_some() {
                                          "Apply replacement"
                                      } else if pending_plan.get().is_some() && register_font.get() {
                                          "Register font"
                                      } else if pending_plan.get().is_some() {
                                          "Apply import"
                                      } else if replace_target.get().is_some() {
                                          "Preview replacement"
                                      } else if duplicate_group.get().is_some() {
                                          "Preview group duplicate"
                                      } else if register_font.get() {
                                          "Preview font registration"
                                      } else {
                                          "Preview changes"
                                      }
                                  }
                              }).kind(crate::widgets::ButtonKind::Primary).colors(move || crate::widgets::m3_from_config(config)).into_view()
                              .disabled(move || importing.get() || pub_get_state.get() == PubGetState::Running)
                              .on_click_stop(move |_| {
                                  match pub_get_state.get_untracked() {
                                      PubGetState::Offer | PubGetState::Failed => {
                                          start_pub_get();
                                          return;
                                      }
                                      PubGetState::Running => return,
                                      PubGetState::Complete => {
                                          pub_get_state.set(PubGetState::Hidden);
                                          import_open.set(false);
                                          return;
                                      }
                                      PubGetState::Hidden => {}
                                  }
                                  let Some(root) = import_root.clone() else {
                                      return;
                                  };
                                  let replacing_target = replace_target.get_untracked();
                                  let dirty = replacing_target.is_none()
                                      && window.main_split.docs.with_untracked(|docs| {
                                          docs.get(&root.join("pubspec.yaml"))
                                              .is_some_and(|doc| !doc.is_pristine())
                                      });
                                  if dirty {
                                      error.set(
                                          "Save pubspec.yaml before importing an asset.".into(),
                                      );
                                      return;
                                  }
                                  if let Some(kind) = create_kind.get_untracked() {
                                      let module = module.get_untracked();
                                      let module = if module.starts_with("android/") { module } else { "android/app".into() };
                                      let target = root.join(module).join("src/main/res/values").join(if kind == Kind::Color { "colors.xml" } else { "strings.xml" });
                                      if window.main_split.docs.with_untracked(|docs| docs.get(&target).is_some_and(|doc| !doc.is_pristine())) {
                                          error.set("Save the resource definition before adding another value.".into());
                                          return;
                                      }
                                  }
                                  if importing.get_untracked() {
                                      return;
                                  }
                                  let source_signal = source;
                                  let destination_signal = destination;
                                  let source_value = source_signal.get_untracked();
                                  let destination_value = destination_signal.get_untracked();
                                  let selected_source_paths = selected_sources.get_untracked();
                                  let source_paths =
                                      source_paths_from_input(&source_value, &selected_source_paths);
                                  let requested_group = duplicate_group.get_untracked();
                                  if requested_group.as_ref().is_some_and(|group| {
                                      group.len() != source_paths.len()
                                          || group
                                              .iter()
                                              .zip(&source_paths)
                                              .any(|(variant, path)| &variant.path != path)
                                  }) {
                                      duplicate_group.set(None);
                                      error.set("The selected files changed; review them as a regular import instead of a resolution-group duplicate.".into());
                                      return;
                                  }
                                  let font_registration = if register_font.get_untracked() {
                                      if source_paths.len() != 1 {
                                          error.set("Choose exactly one .ttf or .otf file to register as a font.".into());
                                          return;
                                      }
                                      let dirty_source = window.main_split.docs.with_untracked(|docs| {
                                          docs.get(&source_paths[0]).is_some_and(|doc| !doc.is_pristine())
                                      });
                                      if dirty_source {
                                          error.set("Save the selected font file before previewing its registration.".into());
                                          return;
                                      }
                                      let weight = match font_weight
                                          .get_untracked()
                                          .trim()
                                          .parse::<u16>()
                                      {
                                          Ok(weight) if (100..=900).contains(&weight) && weight % 100 == 0 => weight,
                                          _ => {
                                              error.set("Font weight must be one of 100, 200, …, 900.".into());
                                              return;
                                          }
                                      };
                                      Some((
                                          font_family.get_untracked(),
                                          weight,
                                          font_style.get_untracked(),
                                      ))
                                  } else {
                                      None
                                  };
                                  if let Some(target) = &replacing_target {
                                      let dirty_file = window.main_split.docs.with_untracked(|docs| {
                                          docs.get(target).is_some_and(|doc| !doc.is_pristine())
                                              || source_paths.iter().any(|path| {
                                                  docs.get(path).is_some_and(|doc| !doc.is_pristine())
                                              })
                                      });
                                      if dirty_file {
                                          error.set("Save the selected asset and replacement source before previewing.".into());
                                          return;
                                      }
                                      if source_paths.len() != 1 {
                                          error.set("Choose exactly one replacement file.".into());
                                          return;
                                      }
                                  }
                                  let create = create_kind.get_untracked();
                                  let selected_module = module.get_untracked();
                                  let selected_plan = pending_plan.get_untracked();
                                  if create.is_none() && selected_plan.is_none() {
                                      importing.set(true);
                                      error.set("Preparing import preview…".into());
                                      let requested_source = source_value.clone();
                                      let requested_destination = destination_value.clone();
                                      let requested_sources = selected_source_paths.clone();
                                      let requested_policy = conflict_policy.get_untracked();
                                      let requested_font_registration = register_font.get_untracked();
                                      let requested_font_family = font_family.get_untracked();
                                      let requested_font_weight = font_weight.get_untracked();
                                      let requested_font_style = font_style.get_untracked();
                                      let requested_target = replacing_target.clone();
                                      let callback_group = requested_group.clone();
                                      let planning_group = requested_group;
                                      let root = root.clone();
                                      let current_source = source_signal;
                                      let current_destination = destination_signal;
                                      let current_sources = selected_sources;
                                      let current_policy = conflict_policy;
                                      let current_target = replace_target;
                                      let current_group = duplicate_group;
                                      let current_font_registration = register_font;
                                      let current_font_family = font_family;
                                      let current_font_weight = font_weight;
                                      let current_font_style = font_style;
                                      let callback_target = requested_target.clone();
                                      let send = floem::ext_event::create_ext_action(
                                          scope,
                                          move |result: Result<AssetImportPlan, String>| {
                                              importing.set(false);
                                              if current_source.get_untracked() != requested_source
                                                  || current_destination.get_untracked()
                                                  != requested_destination
                                                  || current_sources.get_untracked() != requested_sources
                                                  || current_policy.get_untracked() != requested_policy
                                                  || current_target.get_untracked()
                                                      != callback_target
                                                  || current_group.get_untracked()
                                                      != callback_group
                                                  || current_font_registration.get_untracked()
                                                      != requested_font_registration
                                                  || current_font_family.get_untracked()
                                                      != requested_font_family
                                                  || current_font_weight.get_untracked()
                                                      != requested_font_weight
                                                  || current_font_style.get_untracked()
                                                      != requested_font_style
                                              {
                                                  return;
                                              }
                                              match result {
                                                  Ok(details) => {
                                                      preview.set(details.details().to_string());
                                                      pending_plan.set(Some(details));
                                                      error.set("Review the proposed changes, then apply the import.".into());
                                                  }
                                                  Err(message) => error.set(message),
                                              }
                                          },
                                      );
                                      let planning_destination = destination_value.clone();
                                      std::thread::spawn(move || {
                                          send(if let Some(variants) = planning_group {
                                              preview_asset_group_duplicate(
                                                  &root,
                                                  &variants,
                                                  Path::new(&planning_destination),
                                              )
                                          } else if let Some(target) = requested_target {
                                              preview_asset_replace(
                                                  &root,
                                                  &source_paths[0],
                                                  &target,
                                              )
                                          } else if let Some((family, weight, style)) = font_registration {
                                              preview_asset_font_import(
                                                  &root,
                                                  &source_paths,
                                                  Path::new(&destination_value),
                                                  requested_policy,
                                                  &family,
                                                  weight,
                                                  &style,
                                              )
                                          } else {
                                              preview_asset_import_batch_with_policy(
                                                  &root,
                                                  &source_paths,
                                                  Path::new(&destination_value),
                                                  requested_policy,
                                              )
                                          });
                                      });
                                      return;
                                  }
                                  importing.set(true);
                                  let duplicating_group = duplicate_group.get_untracked().is_some();
                                  error.set(if replacing_target.is_some() {
                                      "Replacing asset…"
                                  } else if duplicating_group {
                                      "Duplicating resolution group…"
                                  } else {
                                      "Importing…"
                                  }.into());
                                  let should_offer_pub_get = selected_plan
                                      .as_ref()
                                      .is_some_and(AssetImportPlan::changes_pubspec);
                                  let send = floem::ext_event::create_ext_action(
                                      scope,
                                      move |result: Result<Option<AssetImportUndo>, String>| {
                                          importing.set(false);
                                          match result {
                                              Ok(undo) => {
                                                  if let Some(undo) = undo {
                                                      last_undo.set(Some(undo));
                                                  }
                                                  if should_offer_pub_get {
                                                      pub_get_state.set(PubGetState::Offer);
                                                      error.set(
                                                          if duplicating_group {
                                                              "Group duplicate complete. Run flutter pub get to refresh package resolution, or choose Not now.".into()
                                                          } else {
                                                              "Import complete. Run flutter pub get to refresh package resolution, or choose Not now.".into()
                                                          },
                                                      );
                                                  } else {
                                                      import_open.set(false);
                                                      error.set(String::new());
                                                  }
                                                  preview.set(String::new());
                                                  pending_plan.set(None);
                                                  refresh.update(|n| *n += 1);
                                              }
                                              Err(message) => error.set(message),
                                          }
                                      },
                                  );
                                  std::thread::spawn(move || {
                                      send(if let Some(plan) = selected_plan {
                                          apply_asset_import_with_undo(plan)
                                      } else if let Some(kind) = create {
                                          create_value(
                                              &root,
                                              &selected_module,
                                              kind,
                                              &destination_value,
                                              &source_value,
                                          )
                                          .map(|()| None)
                                      } else {
                                          Err("Preview the import before applying it.".into())
                                      })
                                  });
                              }),
                  )),
              ))
                      .on_event(EventListener::DroppedFile, move |event| {
                          if !import_open.get_untracked() {
                              return EventPropagation::Continue;
                          }
                          let Event::DroppedFile(file) = event else {
                              return EventPropagation::Continue;
                          };
                          if create_kind.get_untracked().is_some() {
                              error.set("File drops are available while importing resources.".into());
                          } else if replace_target.get_untracked().is_some()
                              && !source_paths_from_input(
                                  &source.get_untracked(),
                                  &selected_sources.get_untracked(),
                              )
                              .is_empty()
                          {
                              error.set("Choose one replacement file at a time.".into());
                          } else if importing.get_untracked() {
                              error.set("Wait for the current import operation to finish before adding files.".into());
                          } else {
                              let mut paths = source_paths_from_input(
                                  &source.get_untracked(),
                                  &selected_sources.get_untracked(),
                              );
                              match append_dropped_source(&mut paths, file.path.clone()) {
                                  Ok(added) => {
                                      suggest_destination_if_default(destination, &paths);
                                      source.set(source_selection_label(&paths));
                                      selected_sources.set(paths);
                                      preview.set(String::new());
                                      pending_plan.set(None);
                                      error.set(if added {
                                          "File added. Preview the changes before applying the import.".into()
                                      } else {
                                          "That file is already selected.".into()
                                      });
                                  }
                                  Err(message) => error.set(message),
                              }
                          }
                          EventPropagation::Stop
                      })
              .style(move |s| {
                  crate::widgets::dialog_surface(
                      s.flex_col()
                          .width_full()
                          .max_width(520.0)
                          .max_height_pct(100.0)
                          .min_height(0.0)
                          .padding(12.0)
                          .gap(12.0),
                      &config.get(),
                  )
              });
        container(form).style(move |s| {
            s.absolute()
                .inset_top(0.0)
                .inset_left(0.0)
                .size_full()
                .padding(8.0)
                .items_center()
                .justify_center()
                .z_index(50)
                .apply_if(!import_open.get(), |s| s.hide())
        })

    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_sources_are_deduplicated_and_folders_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("image.png");
        std::fs::write(&file, b"image").unwrap();
        let mut sources = Vec::new();

        assert_eq!(append_dropped_source(&mut sources, file.clone()), Ok(true));
        assert_eq!(append_dropped_source(&mut sources, file.clone()), Ok(false));
        assert_eq!(sources, vec![file]);
        assert!(
            append_dropped_source(&mut sources, directory.path().to_path_buf())
                .is_err()
        );
    }

    #[test]
    fn source_selection_labels_round_trip_without_losing_manual_paths() {
        let first = PathBuf::from("/tmp/first.png");
        let second = PathBuf::from("/tmp/second.json");
        let paths = vec![first.clone(), second.clone()];

        let label = source_selection_label(&paths);
        assert_eq!(label, "2 files selected");
        assert!(source_selection_matches(&label, &paths));
        assert_eq!(source_paths_from_input(&label, &paths), paths);
        assert_eq!(
            source_selection_label(std::slice::from_ref(&first)),
            first.to_string_lossy()
        );
        assert_eq!(
            source_paths_from_input("/tmp/manual.png\n/tmp/other.json", &[]),
            vec![
                PathBuf::from("/tmp/manual.png"),
                PathBuf::from("/tmp/other.json")
            ]
        );
    }

    #[test]
    fn asset_destinations_follow_uniform_types_and_fall_back_for_mixed_or_unknown_files()
     {
        assert_eq!(
            suggested_asset_destination(&[PathBuf::from("logo.PNG")]),
            "assets/images/"
        );
        assert_eq!(
            suggested_asset_destination(&[PathBuf::from("regular.otf")]),
            "assets/fonts/"
        );
        assert_eq!(
            suggested_asset_destination(&[PathBuf::from("app.svg")]),
            "assets/icons/"
        );
        assert_eq!(
            suggested_asset_destination(&[PathBuf::from("config.json")]),
            "assets/data/"
        );
        assert_eq!(
            suggested_asset_destination(&[
                PathBuf::from("one.png"),
                PathBuf::from("two.jpg")
            ]),
            "assets/images/"
        );
        assert_eq!(
            suggested_asset_destination(&[
                PathBuf::from("one.png"),
                PathBuf::from("two.json")
            ]),
            "assets/"
        );
        assert_eq!(
            suggested_asset_destination(&[PathBuf::from("archive.bin")]),
            "assets/"
        );
    }

    #[test]
    fn destination_suggestion_preserves_a_custom_path() {
        let destination = create_rw_signal("custom/assets/".to_string());
        suggest_destination_if_default(destination, &[PathBuf::from("image.png")]);
        assert_eq!(destination.get_untracked(), "custom/assets/");
    }
}
