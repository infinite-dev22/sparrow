//! Stage Flutter's Web template and install only its reviewed platform files.
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::panel::resource_manager::project_changes::{
    BackupEntry, ProjectFileChange, apply_project_changes,
    read_regular_file_or_missing, revert_project_changes, safe_project_path,
};

const RECORD: &str = ".sparrow/flutter-web-setup.json";
const BACKUPS: &str = ".sparrow/flutter-web-backups";
const LABEL: &str = "Flutter Web setup";

#[derive(Clone, Debug)]
pub(super) struct Plan {
    root: PathBuf,
    manifest: Vec<u8>,
    files: Vec<ProjectFileChange>,
}

#[derive(Deserialize, Serialize)]
struct Record {
    backup_id: String,
    files: Vec<BackupEntry>,
    created_directories: Vec<String>,
    reverted: bool,
}

impl Plan {
    pub(super) fn summary(&self) -> String {
        self.files
            .iter()
            .map(|change| {
                format!(
                    "Add {} ({} bytes)",
                    change.relative_path.display(),
                    change.after.len()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn apply(&self) -> Result<(), String> {
        require_missing_web(&self.root)?;
        if read_regular_file_or_missing(&safe_project_path(
            &self.root,
            Path::new("pubspec.yaml"),
        )?)?
        .as_deref()
            != Some(&self.manifest)
        {
            return Err(
                "pubspec.yaml changed. Preview Web setup again before applying."
                    .into(),
            );
        }
        let previous = load_record(&self.root)?;
        if previous.is_some_and(|record| !record.reverted) {
            return Err("An existing Web setup record must be reverted before applying again.".into());
        }
        let backup_id = format!(
            "{:x}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        apply_project_changes(
            &self.root,
            Path::new(RECORD),
            Path::new(BACKUPS),
            &backup_id,
            &self.files,
            LABEL,
            |files, created_directories| {
                Ok(Record {
                    backup_id: backup_id.clone(),
                    files,
                    created_directories,
                    reverted: false,
                })
            },
        )
    }
}

pub(super) fn has_web(root: &Path) -> bool {
    root.join("web/index.html").is_file()
}

fn require_missing_web(root: &Path) -> Result<(), String> {
    let web = safe_project_path(root, Path::new("web"))?;
    match fs::symlink_metadata(web) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Ok(_) => Err("A web path already exists. Review or repair it before adding Web support.".into()),
        Err(error) => Err(format!("Could not inspect the web path: {error}")),
    }
}

pub(super) fn stage(flutter: &Path, root: PathBuf) -> Result<Plan, String> {
    require_missing_web(&root)?;
    let manifest = read_regular_file_or_missing(&safe_project_path(
        &root,
        Path::new("pubspec.yaml"),
    )?)?
    .ok_or("Open a Flutter application with a pubspec.yaml file.")?;
    let yaml: serde_yaml::Value = serde_yaml::from_slice(&manifest)
        .map_err(|error| format!("Could not read pubspec.yaml: {error}"))?;
    let name = yaml["name"]
        .as_str()
        .filter(|name| {
            name.starts_with(|c: char| c.is_ascii_lowercase())
                && name.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || byte == b'_'
                })
        })
        .ok_or("Set a valid Dart package name in pubspec.yaml first.")?;
    if yaml["dependencies"]["flutter"]["sdk"].as_str() != Some("flutter")
        || !safe_project_path(&root, Path::new("lib/main.dart"))?.is_file()
        || !yaml["flutter"]["plugin"].is_null()
    {
        return Err(
            "Web setup here requires a Flutter application with lib/main.dart."
                .into(),
        );
    }

    let staging = tempfile::tempdir()
        .map_err(|error| format!("Could not create a staging folder: {error}"))?;
    let project = staging.path().join(name);
    let output = Command::new(flutter)
        .args([
            "create",
            "--no-pub",
            "--platforms=web",
            "--project-name",
            name,
        ])
        .arg(&project)
        .current_dir(staging.path())
        .output()
        .map_err(|error| {
            format!("Could not start Flutter Web template generation: {error}")
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        return Err(format!(
            "Flutter Web template generation failed ({}). {detail}",
            output.status
        ));
    }
    plan_from_template(root, manifest, &project)
}

fn plan_from_template(
    root: PathBuf,
    manifest: Vec<u8>,
    template: &Path,
) -> Result<Plan, String> {
    fn collect(
        template: &Path,
        relative: &Path,
        files: &mut Vec<ProjectFileChange>,
    ) -> Result<(), String> {
        let absolute = safe_project_path(template, relative)?;
        let metadata = fs::symlink_metadata(&absolute).map_err(|error| {
            format!(
                "Could not inspect generated {}: {error}",
                relative.display()
            )
        })?;
        if metadata.is_dir() {
            for entry in
                fs::read_dir(&absolute).map_err(|error| error.to_string())?
            {
                let entry = entry.map_err(|error| error.to_string())?;
                collect(template, &relative.join(entry.file_name()), files)?;
            }
        } else {
            let after = read_regular_file_or_missing(&absolute)?
                .ok_or("A generated Web file disappeared.")?;
            files.push(ProjectFileChange {
                relative_path: relative.to_path_buf(),
                before: None,
                after,
                delete: false,
            });
        }
        Ok(())
    }

    let mut files = Vec::new();
    collect(template, Path::new("web"), &mut files)?;
    if !files
        .iter()
        .any(|change| change.relative_path == Path::new("web/index.html"))
    {
        return Err("Flutter did not generate web/index.html.".into());
    }
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(Plan {
        root,
        manifest,
        files,
    })
}

fn load_record(root: &Path) -> Result<Option<Record>, String> {
    read_regular_file_or_missing(&safe_project_path(root, Path::new(RECORD))?)?
        .map(|bytes| {
            serde_json::from_slice(&bytes).map_err(|error| {
                format!("Could not read the Web setup record: {error}")
            })
        })
        .transpose()
}

pub(super) fn revert(root: &Path) -> Result<(), String> {
    let mut record = load_record(root)?
        .filter(|record| !record.reverted)
        .ok_or("No Web setup applied by Sparrow is available to revert.")?;
    if record.files.is_empty()
        || record.files.iter().any(|entry| {
            entry.had_previous
                || entry.deleted
                || !Path::new(&entry.relative_path).starts_with("web")
        })
        || record
            .created_directories
            .iter()
            .any(|path| !Path::new(path).starts_with("web"))
    {
        return Err("The Web setup record contains unexpected project paths.".into());
    }
    record.reverted = true;
    let metadata =
        serde_json::to_vec_pretty(&record).map_err(|error| error.to_string())?;
    revert_project_changes(
        root,
        Path::new(RECORD),
        Path::new(BACKUPS),
        &record.backup_id,
        &record.files,
        &record.created_directories,
        &metadata,
        LABEL,
    )
}

pub(super) fn view(
    root: PathBuf,
    offered: floem::reactive::RwSignal<bool>,
    session: super::session::Session,
    config: floem::reactive::ReadSignal<
        std::sync::Arc<crate::config::SparrowConfig>,
    >,
) -> impl floem::View {
    use crate::widgets::{ButtonKind, M3Button, m3_from_config};
    use floem::{
        ext_event::create_ext_action,
        reactive::{Scope, SignalGet, SignalUpdate, SignalWith, create_rw_signal},
        views::{Decorators, label, stack},
    };

    let plan = create_rw_signal(None::<Plan>);
    let busy = create_rw_signal(false);
    let can_revert = create_rw_signal(
        load_record(&root)
            .ok()
            .flatten()
            .is_some_and(|record| !record.reverted),
    );
    let status = session.status;
    let scope = Scope::current();
    let preview_root = root.clone();
    let action = move |title: &'static str, perform: Box<dyn Fn()>| {
        M3Button::new(move || title)
            .kind(ButtonKind::Outlined)
            .colors(move || m3_from_config(config))
            .disabled(move || busy.get())
            .into_view()
            .on_click_stop(move |_| perform())
    };

    stack((
        action("Preview Web setup", Box::new(move || {
            let Some(flutter) = crate::dart::sdk::find_flutter_binary(Some(&preview_root)) else {
                status.set("Configure a Flutter SDK before adding Web support.".into());
                return;
            };
            busy.set(true);
            status.set("Generating the Web template in a temporary folder…".into());
            let ready = create_ext_action(scope, move |result| {
                busy.set(false);
                match result {
                    Ok(proposal) => {
                        plan.set(Some(proposal));
                        status.set("Review the Web files below before applying.".into());
                    }
                    Err(error) => status.set(error),
                }
            });
            let root = preview_root.clone();
            std::thread::spawn(move || ready(stage(&flutter, root)));
        })).style(move |s| s.apply_if(!offered.get() || plan.with(Option::is_some), |s| s.hide())),
        label(move || plan.with(|plan| plan.as_ref().map(Plan::summary).unwrap_or_default()))
            .style(move |s| s.width_full().selectable(true)
                .apply_if(plan.with(Option::is_none), |s| s.hide())),
        stack((
            action("Apply Web setup", Box::new(move || {
                let Some(proposal) = plan.get_untracked() else { return; };
                busy.set(true);
                let ready = create_ext_action(scope, move |result| {
                    busy.set(false);
                    match result {
                        Ok(()) => {
                            plan.set(None);
                            can_revert.set(true);
                            offered.set(false);
                            status.set("Web support added. Select Run app to start the preview.".into());
                        }
                        Err(error) => status.set(error),
                    }
                });
                std::thread::spawn(move || ready(proposal.apply()));
            })),
            action("Cancel", Box::new(move || {
                plan.set(None);
                status.set(String::new());
            })),
        )).style(move |s| s.gap(6.0).apply_if(plan.with(Option::is_none), |s| s.hide())),
        action("Revert Web setup", Box::new(move || {
            session.stop();
            busy.set(true);
            let ready = create_ext_action(scope, move |result| {
                busy.set(false);
                match result {
                    Ok(()) => {
                        can_revert.set(false);
                        status.set("Web setup reverted.".into());
                    }
                    Err(error) => status.set(error),
                }
            });
            let root = root.clone();
            std::thread::spawn(move || ready(revert(&root)));
        })).style(move |s| s.apply_if(!can_revert.get() || plan.with(Option::is_some), |s| s.hide())),
    ))
    .style(|s| s.width_full().flex_col().gap(6.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn web_setup_runs_sdk_in_staging_and_does_not_publish_generated_app_files() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("app");
        fs::create_dir_all(root.join("lib")).unwrap();
        fs::write(root.join("lib/main.dart"), "void main() {}").unwrap();
        let manifest = "name: demo\ndependencies:\n  flutter:\n    sdk: flutter\n";
        fs::write(root.join("pubspec.yaml"), manifest).unwrap();
        let flutter = fixture.path().join("flutter");
        fs::write(
            &flutter,
            r#"#!/bin/sh
set -eu
[ "$1 $2 $3 $4 $5" = 'create --no-pub --platforms=web --project-name demo' ]
[ "$PWD/demo" = "$6" ]
mkdir -p "$6/web"
printf 'demo' > "$6/web/index.html"
printf 'unrelated' > "$6/.metadata"
"#,
        )
        .unwrap();
        fs::set_permissions(&flutter, fs::Permissions::from_mode(0o700)).unwrap();

        let plan = stage(&flutter, root.clone()).unwrap();
        assert!(!has_web(&root));
        plan.apply().unwrap();
        assert_eq!(
            fs::read_to_string(root.join("web/index.html")).unwrap(),
            "demo"
        );
        assert!(!root.join(".metadata").exists());
        assert_eq!(
            fs::read_to_string(root.join("pubspec.yaml")).unwrap(),
            manifest
        );
    }

    #[test]
    fn reviewed_web_setup_applies_and_reverts_only_web_files() {
        let root = tempfile::tempdir().unwrap();
        let template = tempfile::tempdir().unwrap();
        let manifest = b"# keep this comment\nname: demo\n";
        fs::write(root.path().join("pubspec.yaml"), manifest).unwrap();
        fs::create_dir_all(template.path().join("web/icons")).unwrap();
        fs::write(template.path().join("web/index.html"), "<html></html>").unwrap();
        fs::write(template.path().join("web/icons/icon.png"), [1, 2, 3]).unwrap();
        fs::write(template.path().join("pubspec.yaml"), "generated").unwrap();
        let plan = plan_from_template(
            root.path().into(),
            manifest.to_vec(),
            template.path(),
        )
        .unwrap();

        assert!(plan.summary().contains("web/index.html"));
        assert!(!root.path().join("web").exists());
        fs::write(root.path().join("pubspec.yaml"), "name: changed\n").unwrap();
        assert!(plan.apply().unwrap_err().contains("pubspec.yaml changed"));
        fs::write(root.path().join("pubspec.yaml"), manifest).unwrap();
        plan.apply().unwrap();
        assert!(has_web(root.path()));
        assert!(plan.apply().is_err());
        assert_eq!(
            fs::read(root.path().join("pubspec.yaml")).unwrap(),
            manifest
        );

        let index = root.path().join("web/index.html");
        fs::write(&index, "a user edit").unwrap();
        assert!(revert(root.path()).is_err());
        assert_eq!(fs::read_to_string(&index).unwrap(), "a user edit");
        fs::write(index, "<html></html>").unwrap();
        revert(root.path()).unwrap();
        assert!(!root.path().join("web").exists());
        assert_eq!(
            fs::read(root.path().join("pubspec.yaml")).unwrap(),
            manifest
        );
    }
}
