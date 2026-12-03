//! Resolve Flutter's logical asset path and its resolution-specific files.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{
    edit_pubspec_asset, project_changes::safe_project_path, resolution_scale,
};

#[derive(Clone)]
pub(super) struct AssetGroup {
    pub(super) base: PathBuf,
    pub(super) files: Vec<PathBuf>,
}

impl AssetGroup {
    pub(super) fn from_source(
        project: &Path,
        source: &Path,
    ) -> Result<(PathBuf, Self), String> {
        let root = project.canonicalize().map_err(|error| {
            format!("Could not open the Flutter project: {error}")
        })?;
        let relative = source
            .strip_prefix(project)
            .or_else(|_| source.strip_prefix(&root))
            .map_err(|_| "The asset is outside the open Flutter project.")?;
        if !relative.starts_with("assets") {
            return Err("Only files under assets/ can be managed here.".into());
        }
        let base = resolution_variant(relative)
            .map(|(base, _)| base)
            .unwrap_or_else(|| relative.to_path_buf());
        safe_project_path(&root, relative)?;
        let files = group_files(&root, &base)?;
        if !files.iter().any(|path| path == relative) {
            return Err(
                "The selected asset is missing. Refresh and preview again.".into()
            );
        }
        Ok((root, Self { base, files }))
    }

    pub(super) fn verify(&self, root: &Path) -> Result<(), String> {
        if group_files(root, &self.base)? != self.files {
            return Err(
                "The resolution group changed. Refresh and preview again.".into()
            );
        }
        Ok(())
    }

    pub(super) fn logical_paths(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.base.as_path()).chain(
            self.files
                .iter()
                .filter(|path| **path != self.base)
                .map(PathBuf::as_path),
        )
    }
}

pub(super) fn group_files(root: &Path, base: &Path) -> Result<Vec<PathBuf>, String> {
    let name = base.file_name().ok_or("The asset has no filename.")?;
    let directory = base.parent().ok_or("The asset has no parent directory.")?;
    let parent = safe_project_path(root, directory)?;
    let mut files = Vec::new();
    if regular_file_exists(root, base)? {
        files.push(base.to_path_buf());
    }
    let entries = fs::read_dir(&parent).map_err(|error| {
        format!("Could not inspect {}: {error}", parent.display())
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!("Could not inspect an asset directory: {error}")
        })?;
        if !is_scale_directory(&entry.path()) {
            continue;
        }
        let kind = entry.file_type().map_err(|error| {
            format!("Could not inspect {}: {error}", entry.path().display())
        })?;
        if kind.is_symlink() {
            return Err(format!(
                "Refusing to follow a scale directory symlink at {}.",
                entry.path().display()
            ));
        }
        if kind.is_dir() {
            let path = directory.join(entry.file_name()).join(name);
            if regular_file_exists(root, &path)? {
                files.push(path);
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

fn is_scale_directory(path: &Path) -> bool {
    scale_directory_name(path).is_some()
}

fn scale_directory_name(path: &Path) -> Option<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(resolution_scale)
}

pub(super) fn resolution_variant(path: &Path) -> Option<(PathBuf, &str)> {
    let parent = path.parent()?;
    let scale = scale_directory_name(parent)?;
    Some((parent.parent()?.join(path.file_name()?), scale))
}

fn regular_file_exists(root: &Path, relative: &Path) -> Result<bool, String> {
    let absolute = safe_project_path(root, relative)?;
    match fs::symlink_metadata(&absolute) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(format!("{} is not a regular file.", absolute.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => {
            Err(format!("Could not inspect {}: {error}", absolute.display()))
        }
    }
}

pub(super) fn manifest_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn edit_manifest(
    original: &str,
    paths: impl IntoIterator<Item = (String, Option<String>)>,
) -> Result<Option<String>, String> {
    let manifest: serde_yaml::Value = serde_yaml::from_str(original)
        .map_err(|error| format!("Could not parse pubspec.yaml: {error}"))?;
    let entries = manifest
        .get("flutter")
        .and_then(|flutter| flutter.get("assets"))
        .and_then(serde_yaml::Value::as_sequence)
        .into_iter()
        .flatten();
    let mut updated = original.to_owned();
    for (old, new) in paths {
        let count = entries
            .clone()
            .filter(|entry| entry.as_str() == Some(&old))
            .count();
        if entries.clone().any(|entry| {
            entry.get("path").and_then(serde_yaml::Value::as_str) == Some(&old)
        }) {
            return Err(format!(
                "{old} uses a structured pubspec.yaml entry. Edit that declaration manually."
            ));
        }
        if count > 1 {
            return Err(format!(
                "Multiple exact pubspec.yaml entries declare {old}. Consolidate them before editing."
            ));
        }
        if let Some(new) = new.as_deref()
            && entries.clone().any(|entry| {
                entry.as_str() == Some(new)
                    || entry.get("path").and_then(serde_yaml::Value::as_str)
                        == Some(new)
            })
        {
            return Err(format!(
                "pubspec.yaml already declares {new}. Choose a different filename."
            ));
        }
        if count == 1 {
            updated = edit_pubspec_asset(&updated, Some(&old), new.as_deref())?;
        }
    }
    Ok((updated != original).then_some(updated))
}
