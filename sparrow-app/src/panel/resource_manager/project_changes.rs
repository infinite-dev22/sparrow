//! Reviewed, reversible file changes for Resource Manager project tools.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug)]
pub(in crate::panel) struct ProjectFileChange {
    pub(in crate::panel) relative_path: PathBuf,
    pub(in crate::panel) before: Option<Vec<u8>>,
    pub(in crate::panel) after: Vec<u8>,
    pub(in crate::panel) delete: bool,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub(in crate::panel) struct BackupEntry {
    pub(in crate::panel) relative_path: String,
    pub(in crate::panel) backup_file: String,
    pub(in crate::panel) had_previous: bool,
    pub(in crate::panel) generated_sha256: String,
    #[serde(default)]
    pub(in crate::panel) deleted: bool,
}

#[derive(Clone, Debug)]
pub(super) struct GeneratedFileDrift {
    pub(super) relative_path: PathBuf,
    pub(super) diff: String,
}

#[derive(Deserialize)]
struct PreviousGeneration {
    #[serde(default)]
    reverted: bool,
    #[serde(default)]
    files: Vec<BackupEntry>,
}

type RestoreFile = (PathBuf, Option<Vec<u8>>, Option<Vec<u8>>);

pub(in crate::panel) struct ProjectChangeRestore<'a> {
    pub(in crate::panel) root: &'a Path,
    pub(in crate::panel) metadata_relative: &'a Path,
    pub(in crate::panel) backup_directory: &'a Path,
    pub(in crate::panel) backup_id: &'a str,
    pub(in crate::panel) entries: &'a [BackupEntry],
    pub(in crate::panel) created_directories: &'a [String],
    pub(in crate::panel) updated_metadata: &'a [u8],
    pub(in crate::panel) label: &'a str,
}

pub(super) fn preview_generated_file_drift(
    root: &Path,
    metadata_relative: &Path,
    files: &[ProjectFileChange],
) -> Result<Vec<GeneratedFileDrift>, String> {
    let metadata_path = safe_project_path(root, metadata_relative)?;
    let Some(metadata_bytes) = read_regular_file_or_missing(&metadata_path)? else {
        return Ok(Vec::new());
    };
    let metadata: PreviousGeneration = serde_json::from_slice(&metadata_bytes)
        .map_err(|error| {
            format!("The previous generated-file record is invalid: {error}")
        })?;
    if metadata.reverted {
        return Ok(Vec::new());
    }

    let mut drift = Vec::new();
    for entry in metadata.files {
        let relative_path =
            manifest_to_path(&entry.relative_path, "generated-file")?;
        let Some(file) = files
            .iter()
            .find(|file| file.relative_path == relative_path)
        else {
            continue;
        };
        if !entry.deleted
            && (entry.generated_sha256.len() != 64
                || !entry
                    .generated_sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(format!(
                "The previous generated-file checksum for {} is invalid.",
                relative_path.display()
            ));
        }
        let current_sha256 = file.before.as_deref().map(digest);
        if (entry.deleted && file.before.is_none())
            || (!entry.deleted
                && current_sha256.as_deref()
                    == Some(entry.generated_sha256.as_str()))
        {
            continue;
        }
        drift.push(GeneratedFileDrift {
            relative_path: relative_path.clone(),
            diff: if entry.deleted {
                format!(
                    "{} changed since Sparrow generated it.\n  Previously generated state: deleted\n  Current: {} bytes\n  Proposed: deleted",
                    relative_path.display(),
                    file.before.as_ref().map_or(0, Vec::len)
                )
            } else {
                generated_file_diff(
                    &relative_path,
                    file.before.as_deref(),
                    &file.after,
                    &entry.generated_sha256,
                )
            },
        });
    }
    Ok(drift)
}

pub(in crate::panel) fn apply_project_changes<T, F>(
    root: &Path,
    metadata_relative: &Path,
    backup_directory: &Path,
    backup_id: &str,
    files: &[ProjectFileChange],
    label: &str,
    make_metadata: F,
) -> Result<(), String>
where
    T: Serialize,
    F: FnOnce(Vec<BackupEntry>, Vec<String>) -> Result<T, String>,
{
    if files.is_empty() {
        return Err(format!("There are no {label} changes to apply."));
    }
    validate_backup_id(backup_id, label)?;
    validate_unique_paths(files)?;

    for file in files {
        let target = safe_project_path(root, &file.relative_path)?;
        if read_regular_file_or_missing(&target)? != file.before {
            return Err(format!(
                "{} changed after the preview. Preview the {label} changes again before applying.",
                file.relative_path.display()
            ));
        }
    }

    create_safe_directories(root, backup_directory)?;
    let backup_root_relative = backup_directory.join(backup_id);
    let backup_root = safe_project_path(root, &backup_root_relative)?;
    match fs::symlink_metadata(&backup_root) {
        Ok(_) => {
            return Err(format!(
                "The {label} backup already exists; preview the changes again."
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "Could not inspect the {label} backup directory: {error}"
            ));
        }
    }
    fs::create_dir(&backup_root)
        .map_err(|error| format!("Could not create the {label} backup: {error}"))?;

    let mut entries = Vec::with_capacity(files.len());
    for (index, file) in files.iter().enumerate() {
        let backup_file = format!("before-{index}.bin");
        if let Some(before) = &file.before
            && let Err(error) = fs::write(backup_root.join(&backup_file), before) {
                return Err(format!("Could not save a {label} backup: {error}"));
            }
        entries.push(BackupEntry {
            relative_path: path_to_manifest(&file.relative_path),
            backup_file,
            had_previous: file.before.is_some(),
            generated_sha256: digest(&file.after),
            deleted: file.delete,
        });
    }

    let created_directories = create_project_parent_directories(root, files)?;
    let created_directory_names = created_directories
        .iter()
        .map(|path| path_to_manifest(path))
        .collect::<Vec<_>>();
    let metadata = match make_metadata(entries, created_directory_names) {
        Ok(metadata) => metadata,
        Err(error) => {
            let _ = remove_project_directories(root, &created_directories);
            return Err(error);
        }
    };
    let metadata_bytes = match serde_json::to_vec_pretty(&metadata) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = remove_project_directories(root, &created_directories);
            return Err(format!("Could not record the {label} backup: {error}"));
        }
    };

    let mut applied = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let target = match safe_project_path(root, &file.relative_path) {
            Ok(target) => target,
            Err(error) => {
                return Err(rollback_apply_error(
                    root,
                    files,
                    &applied,
                    &created_directories,
                    label,
                    error,
                ));
            }
        };
        let current = match read_regular_file_or_missing(&target) {
            Ok(current) => current,
            Err(error) => {
                return Err(rollback_apply_error(
                    root,
                    files,
                    &applied,
                    &created_directories,
                    label,
                    error,
                ));
            }
        };
        if current != file.before {
            return Err(rollback_apply_error(
                root,
                files,
                &applied,
                &created_directories,
                label,
                format!(
                    "{} changed after the preview. Preview the {label} changes again before applying.",
                    file.relative_path.display()
                ),
            ));
        }
        let result = if file.delete {
            fs::remove_file(&target).map_err(|error| error.to_string())
        } else {
            atomic_write(&target, &file.after)
        };
        if let Err(error) = result {
            return Err(rollback_apply_error(
                root,
                files,
                &applied,
                &created_directories,
                label,
                format!("Could not write generated {label}: {error}"),
            ));
        }
        applied.push(index);
    }

    let metadata_path = match safe_project_path(root, metadata_relative) {
        Ok(path) => path,
        Err(error) => {
            return Err(rollback_apply_error(
                root,
                files,
                &applied,
                &created_directories,
                label,
                error,
            ));
        }
    };
    if let Err(error) = atomic_write(&metadata_path, &metadata_bytes) {
        return Err(rollback_apply_error(
            root,
            files,
            &applied,
            &created_directories,
            label,
            format!("Could not record the {label} backup: {error}"),
        ));
    }
    Ok(())
}

pub(in crate::panel) fn revert_project_changes(
    request: ProjectChangeRestore<'_>,
) -> Result<(), String> {
    let ProjectChangeRestore {
        root,
        metadata_relative,
        backup_directory,
        backup_id,
        entries,
        created_directories,
        updated_metadata,
        label,
    } = request;
    validate_backup_id(backup_id, label)?;
    let backup_root = safe_project_path(root, &backup_directory.join(backup_id))?;
    let backup_metadata = fs::symlink_metadata(&backup_root).map_err(|error| {
        format!("Could not inspect the saved {label} backup: {error}")
    })?;
    if backup_metadata.file_type().is_symlink() || !backup_metadata.is_dir() {
        return Err(format!(
            "The saved {label} backup is not a regular directory."
        ));
    }

    let mut restore = Vec::with_capacity(entries.len());
    for entry in entries {
        let relative_path = manifest_to_path(&entry.relative_path, label)?;
        let target = safe_project_path(root, &relative_path)?;
        let generated = read_regular_file_or_missing(&target)?;
        if entry.deleted {
            if generated.is_some() {
                return Err(format!(
                    "{} changed after {label} deletion; refusing to overwrite the user's edit.",
                    entry.relative_path
                ));
            }
        } else if generated.as_deref().map(digest).as_deref()
            != Some(entry.generated_sha256.as_str())
        {
            return Err(format!(
                "{} changed after {label} generation; refusing to overwrite the user's edit.",
                entry.relative_path
            ));
        }
        let before =
            if entry.had_previous {
                if entry.backup_file != format!("before-{}.bin", restore.len()) {
                    return Err(format!(
                        "The saved {label} backup has an unexpected file entry."
                    ));
                }
                let backup_file = safe_project_path(
                    root,
                    &backup_directory.join(backup_id).join(&entry.backup_file),
                )?;
                Some(read_regular_file_or_missing(&backup_file)?.ok_or_else(
                    || format!("A saved {label} backup file is missing."),
                )?)
            } else {
                if entry.backup_file != format!("before-{}.bin", restore.len()) {
                    return Err(format!(
                        "The saved {label} backup has an unexpected file entry."
                    ));
                }
                None
            };
        restore.push((relative_path, generated, before));
    }
    let metadata_path = safe_project_path(root, metadata_relative)?;

    let mut restored = Vec::new();
    for (index, (relative_path, _, before)) in restore.iter().enumerate() {
        let target = match safe_project_path(root, relative_path) {
            Ok(target) => target,
            Err(error) => {
                return Err(rollback_restore_error(
                    root, &restore, &restored, label, error,
                ));
            }
        };
        let result = match before {
            Some(bytes) => atomic_write(&target, bytes),
            None => fs::remove_file(&target).map_err(|error| error.to_string()),
        };
        if let Err(error) = result {
            return Err(rollback_restore_error(
                root,
                &restore,
                &restored,
                label,
                format!("Could not restore {label}: {error}"),
            ));
        }
        restored.push(index);
    }
    if let Err(error) = atomic_write(&metadata_path, updated_metadata) {
        return Err(rollback_restore_error(
            root,
            &restore,
            &restored,
            label,
            format!("Could not update the {label} backup record: {error}"),
        ));
    }
    remove_created_directories(root, created_directories, label)
}

pub(super) fn remove_project_backup_directory(
    root: &Path,
    backup_directory: &Path,
    backup_id: &str,
    entries: &[BackupEntry],
    label: &str,
) -> Result<(), String> {
    validate_backup_id(backup_id, label)?;
    let backup_root = safe_project_path(root, &backup_directory.join(backup_id))?;
    let metadata = match fs::symlink_metadata(&backup_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!("Could not inspect the {label} backup: {error}"));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("The {label} backup is not a regular directory."));
    }

    let mut expected = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let expected_name = format!("before-{index}.bin");
        if entry.backup_file != expected_name {
            return Err(format!(
                "The {label} backup record has an unexpected file entry."
            ));
        }
        if entry.had_previous {
            expected.push(std::ffi::OsString::from(expected_name));
        }
    }
    let mut actual = Vec::new();
    for entry in fs::read_dir(&backup_root).map_err(|error| {
        format!("Could not read the {label} backup directory: {error}")
    })? {
        let entry = entry.map_err(|error| {
            format!("Could not read the {label} backup directory: {error}")
        })?;
        let file_type = entry.file_type().map_err(|error| {
            format!("Could not inspect the {label} backup file: {error}")
        })?;
        if file_type.is_symlink() || !file_type.is_file() {
            return Err(format!(
                "Unexpected content in the {label} backup directory; it was retained."
            ));
        }
        actual.push(entry.file_name());
    }
    expected.sort();
    actual.sort();
    if actual != expected {
        return Err(format!(
            "Unexpected content in the {label} backup directory; it was retained."
        ));
    }

    for name in expected {
        fs::remove_file(backup_root.join(name)).map_err(|error| {
            format!("Could not remove the {label} backup file: {error}")
        })?;
    }
    fs::remove_dir(&backup_root).map_err(|error| {
        format!("Could not remove the {label} backup directory: {error}")
    })
}

fn validate_backup_id(backup_id: &str, label: &str) -> Result<(), String> {
    if backup_id.is_empty()
        || !backup_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(format!("The {label} backup id is invalid."));
    }
    Ok(())
}

fn validate_unique_paths(files: &[ProjectFileChange]) -> Result<(), String> {
    for (index, file) in files.iter().enumerate() {
        validate_relative_path(&file.relative_path)?;
        if file.delete && file.before.is_none() {
            return Err(format!(
                "{} cannot be deleted because it was absent in the reviewed snapshot.",
                file.relative_path.display()
            ));
        }
        if files[..index]
            .iter()
            .any(|previous| previous.relative_path == file.relative_path)
        {
            return Err(format!(
                "{} appears more than once in the project change plan.",
                file.relative_path.display()
            ));
        }
    }
    Ok(())
}

fn validate_relative_path(relative: &Path) -> Result<(), String> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(
            "The generated file path is not a safe project-relative path.".into(),
        );
    }
    Ok(())
}

pub(in crate::panel) fn safe_project_path(
    root: &Path,
    relative: &Path,
) -> Result<PathBuf, String> {
    validate_relative_path(relative)?;
    let target = root.join(relative);
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(
                "The generated file path is not a safe project-relative path."
                    .into(),
            );
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "Refusing to follow a project symlink at {}.",
                    current.display()
                ));
            }
            Ok(metadata) if current != target && !metadata.is_dir() => {
                return Err(format!("{} is not a directory.", current.display()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Could not inspect {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(target)
}

pub(in crate::panel) fn read_regular_file_or_missing(
    path: &Path,
) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(format!("{} is not a regular file.", path.display()))
        }
        Ok(_) => fs::read(path)
            .map(Some)
            .map_err(|error| format!("Could not read {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not inspect {}: {error}", path.display())),
    }
}

fn create_safe_directories(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("The backup path is not project-relative.".into());
        };
        current.push(name);
        let absolute = safe_project_path(root, &current)?;
        match fs::symlink_metadata(&absolute) {
            Ok(metadata)
                if metadata.file_type().is_symlink() || !metadata.is_dir() =>
            {
                return Err(format!(
                    "{} is not a safe directory.",
                    absolute.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&absolute).map_err(|error| {
                    format!("Could not create {}: {error}", absolute.display())
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "Could not inspect {}: {error}",
                    absolute.display()
                ));
            }
        }
    }
    Ok(())
}

fn create_project_parent_directories(
    root: &Path,
    files: &[ProjectFileChange],
) -> Result<Vec<PathBuf>, String> {
    let mut created = Vec::new();
    let result = (|| {
        for file in files {
            let parent = file.relative_path.parent().ok_or_else(|| {
                "The generated file has no parent directory.".to_string()
            })?;
            let mut relative = PathBuf::new();
            for component in parent.components() {
                let Component::Normal(name) = component else {
                    return Err(
                        "The generated file path is not project-relative.".into()
                    );
                };
                relative.push(name);
                let absolute = safe_project_path(root, &relative)?;
                match fs::symlink_metadata(&absolute) {
                    Ok(metadata)
                        if metadata.file_type().is_symlink()
                            || !metadata.is_dir() =>
                    {
                        return Err(format!(
                            "{} is not a safe resource directory.",
                            absolute.display()
                        ));
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        match fs::create_dir(&absolute) {
                            Ok(()) => created.push(relative.clone()),
                            Err(error)
                                if error.kind()
                                    == std::io::ErrorKind::AlreadyExists =>
                            {
                                let metadata = fs::symlink_metadata(&absolute)
                                    .map_err(|error| error.to_string())?;
                                if metadata.file_type().is_symlink()
                                    || !metadata.is_dir()
                                {
                                    return Err(format!(
                                        "{} is not a safe resource directory.",
                                        absolute.display()
                                    ));
                                }
                            }
                            Err(error) => {
                                return Err(format!(
                                    "Could not create {}: {error}",
                                    absolute.display()
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        return Err(format!(
                            "Could not inspect {}: {error}",
                            absolute.display()
                        ));
                    }
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        return match remove_project_directories(root, &created) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(format!(
                "{error}; directory cleanup also failed: {cleanup_error}"
            )),
        };
    }
    Ok(created)
}

fn remove_created_directories(
    root: &Path,
    directories: &[String],
    label: &str,
) -> Result<(), String> {
    let paths = directories
        .iter()
        .map(|path| manifest_to_path(path, label))
        .collect::<Result<Vec<_>, _>>()?;
    remove_project_directories(root, &paths)
}

fn remove_project_directories(
    root: &Path,
    directories: &[PathBuf],
) -> Result<(), String> {
    for relative in directories.iter().rev() {
        let target = safe_project_path(root, relative)?;
        match fs::remove_dir(&target) {
            Ok(()) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    || error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {}
            Err(error) => {
                return Err(format!(
                    "Could not remove generated directory {}: {error}",
                    target.display()
                ));
            }
        }
    }
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "The target file has no parent directory.".to_string())?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not prepare {}: {error}", path.display()))?;
    temporary
        .write_all(bytes)
        .map_err(|error| format!("Could not write {}: {error}", path.display()))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| format!("Could not flush {}: {error}", path.display()))?;
    temporary.persist(path).map(|_| ()).map_err(|error| {
        format!("Could not replace {}: {}", path.display(), error.error)
    })
}

fn rollback_apply(
    root: &Path,
    files: &[ProjectFileChange],
    applied: &[usize],
    created_directories: &[PathBuf],
    label: &str,
) -> Result<(), String> {
    for index in applied.iter().rev() {
        let file = &files[*index];
        let target = safe_project_path(root, &file.relative_path)?;
        let current = read_regular_file_or_missing(&target)?;
        let expected = if file.delete {
            None
        } else {
            Some(file.after.as_slice())
        };
        if current.as_deref() != expected {
            return Err(format!(
                "{} changed during {label} generation; it was not overwritten during rollback.",
                file.relative_path.display()
            ));
        }
        match &file.before {
            Some(bytes) => atomic_write(&target, bytes)?,
            None => fs::remove_file(&target).map_err(|error| {
                format!("Could not remove {}: {error}", target.display())
            })?,
        }
    }
    remove_project_directories(root, created_directories)
}

fn rollback_apply_error(
    root: &Path,
    files: &[ProjectFileChange],
    applied: &[usize],
    created_directories: &[PathBuf],
    label: &str,
    error: String,
) -> String {
    match rollback_apply(root, files, applied, created_directories, label) {
        Ok(()) => error,
        Err(rollback_error) => {
            format!("{error}; rollback also failed: {rollback_error}")
        }
    }
}

fn rollback_restore(
    root: &Path,
    files: &[RestoreFile],
    restored: &[usize],
    label: &str,
) -> Result<(), String> {
    for index in restored.iter().rev() {
        let (relative, generated, before) = &files[*index];
        let target = safe_project_path(root, relative)?;
        if read_regular_file_or_missing(&target)?.as_deref() != before.as_deref() {
            return Err(format!(
                "{} changed during {label} restoration; it was not overwritten during rollback.",
                relative.display()
            ));
        }
        match generated {
            Some(bytes) => atomic_write(&target, bytes)?,
            None => fs::remove_file(&target).map_err(|error| error.to_string())?,
        }
    }
    Ok(())
}

fn rollback_restore_error(
    root: &Path,
    files: &[RestoreFile],
    restored: &[usize],
    label: &str,
    error: String,
) -> String {
    match rollback_restore(root, files, restored, label) {
        Ok(()) => error,
        Err(rollback_error) => {
            format!("{error}; rollback also failed: {rollback_error}")
        }
    }
}

fn path_to_manifest(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn manifest_to_path(path: &str, label: &str) -> Result<PathBuf, String> {
    let relative = PathBuf::from(path);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "The {label} backup contains an unsafe project path."
        ));
    }
    Ok(relative)
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn generated_file_diff(
    relative_path: &Path,
    current: Option<&[u8]>,
    proposed: &[u8],
    expected_sha256: &str,
) -> String {
    let path = path_to_manifest(relative_path);
    let Some(current) = current else {
        if let Some(proposed_text) = readable_text(proposed) {
            let mut output =
                format!("--- current: {path} (missing)\n+++ proposed: {path}\n");
            for line in proposed_text.lines().take(80) {
                output.push_str(&format!("+{line}\n"));
            }
            return output;
        }
        return format!(
            "Binary diff unavailable for {path}.\n  Previously generated SHA-256: {expected_sha256}\n  Current: missing\n  Proposed SHA-256: {} ({} bytes)",
            digest(proposed),
            proposed.len()
        );
    };

    if let (Some(current_text), Some(proposed_text)) =
        (readable_text(current), readable_text(proposed))
    {
        return text_diff(&path, current_text, proposed_text);
    }

    format!(
        "Binary diff unavailable for {path}.\n  Previously generated SHA-256: {expected_sha256}\n  Current SHA-256: {} ({} bytes)\n  Proposed SHA-256: {} ({} bytes)",
        digest(current),
        current.len(),
        digest(proposed),
        proposed.len()
    )
}

fn readable_text(bytes: &[u8]) -> Option<&str> {
    if bytes.len() > 32 * 1024 {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    text.chars()
        .all(|character| {
            !character.is_control() || matches!(character, '\n' | '\r' | '\t')
        })
        .then_some(text)
}

pub(super) fn text_diff(path: &str, current: &str, proposed: &str) -> String {
    let current_lines = current.lines().collect::<Vec<_>>();
    let proposed_lines = proposed.lines().collect::<Vec<_>>();
    let mut prefix = 0;
    while prefix < current_lines.len()
        && prefix < proposed_lines.len()
        && current_lines[prefix] == proposed_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < current_lines.len().saturating_sub(prefix)
        && suffix < proposed_lines.len().saturating_sub(prefix)
        && current_lines[current_lines.len() - suffix - 1]
            == proposed_lines[proposed_lines.len() - suffix - 1]
    {
        suffix += 1;
    }

    let mut output = format!("--- current: {path}\n+++ proposed: {path}\n");
    for line in current_lines[..prefix].iter().rev().take(3).rev() {
        output.push_str(&format!(" {line}\n"));
    }
    let current_end = current_lines.len() - suffix;
    let proposed_end = proposed_lines.len() - suffix;
    let mut count = 0;
    for line in &current_lines[prefix..current_end] {
        if count == 80 {
            output.push_str("… diff truncated …\n");
            return output;
        }
        output.push_str(&format!("-{line}\n"));
        count += 1;
    }
    for line in &proposed_lines[prefix..proposed_end] {
        if count == 80 {
            output.push_str("… diff truncated …\n");
            return output;
        }
        output.push_str(&format!("+{line}\n"));
        count += 1;
    }
    for line in current_lines[current_end..].iter().take(3) {
        output.push_str(&format!(" {line}\n"));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    const METADATA: &str = ".sparrow/test-tool/last-backup.json";
    const BACKUPS: &str = ".sparrow/test-tool/backups";

    fn change(
        relative_path: &str,
        before: Option<&[u8]>,
        after: &[u8],
    ) -> ProjectFileChange {
        ProjectFileChange {
            relative_path: PathBuf::from(relative_path),
            before: before.map(<[u8]>::to_vec),
            after: after.to_vec(),
            delete: false,
        }
    }

    fn apply(
        root: &Path,
        files: &[ProjectFileChange],
        entries: &mut Vec<BackupEntry>,
        directories: &mut Vec<String>,
    ) -> Result<(), String> {
        apply_project_changes(
            root,
            Path::new(METADATA),
            Path::new(BACKUPS),
            "test-1",
            files,
            "test files",
            |new_entries, new_directories| {
                *entries = new_entries.clone();
                *directories = new_directories.clone();
                Ok(
                    serde_json::json!({"version": 1, "backup_id": "test-1", "reverted": false, "files": new_entries, "created_directories": new_directories}),
                )
            },
        )
    }

    #[test]
    fn transaction_applies_and_reverts_with_custom_storage_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("existing")).unwrap();
        fs::write(root.join("existing/old.txt"), b"before").unwrap();
        let files = vec![
            change("existing/old.txt", Some(b"before"), b"after"),
            change("new/nested/file.txt", None, b"created"),
        ];
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        apply(root, &files, &mut entries, &mut directories).unwrap();
        assert_eq!(fs::read(root.join("existing/old.txt")).unwrap(), b"after");
        assert_eq!(
            fs::read(root.join("new/nested/file.txt")).unwrap(),
            b"created"
        );
        assert!(root.join(METADATA).is_file());
        assert!(root.join(BACKUPS).join("test-1/before-0.bin").is_file());
        assert_eq!(directories, vec!["new", "new/nested"]);

        let updated_metadata = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "backup_id": "test-1",
            "reverted": true,
            "files": &entries,
            "created_directories": &directories,
        }))
        .unwrap();
        revert_project_changes(
            ProjectChangeRestore {
                root,
                metadata_relative: Path::new(METADATA),
                backup_directory: Path::new(BACKUPS),
                backup_id: "test-1",
                entries: &entries,
                created_directories: &directories,
                updated_metadata: &updated_metadata,
                label: "test files",
            },
        )
        .unwrap();
        assert_eq!(fs::read(root.join("existing/old.txt")).unwrap(), b"before");
        assert!(!root.join("new/nested/file.txt").exists());
        assert!(!root.join("new/nested").exists());
    }

    #[test]
    fn transaction_deletes_and_reverts_a_file_from_its_backup() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("assets/icon.png"), b"original bytes").unwrap();
        let files = vec![ProjectFileChange {
            relative_path: PathBuf::from("assets/icon.png"),
            before: Some(b"original bytes".to_vec()),
            after: Vec::new(),
            delete: true,
        }];
        let mut entries = Vec::new();
        let mut directories = Vec::new();

        apply(root, &files, &mut entries, &mut directories).unwrap();

        assert!(!root.join("assets/icon.png").exists());
        assert!(entries[0].deleted);
        let updated_metadata = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "backup_id": "test-1",
            "reverted": true,
            "files": &entries,
            "created_directories": &directories,
        }))
        .unwrap();
        revert_project_changes(
            ProjectChangeRestore {
                root,
                metadata_relative: Path::new(METADATA),
                backup_directory: Path::new(BACKUPS),
                backup_id: "test-1",
                entries: &entries,
                created_directories: &directories,
                updated_metadata: &updated_metadata,
                label: "test files",
            },
        )
        .unwrap();

        assert_eq!(
            fs::read(root.join("assets/icon.png")).unwrap(),
            b"original bytes"
        );
    }

    #[test]
    fn deleted_file_undo_refuses_to_overwrite_a_recreated_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("assets/icon.png"), b"original bytes").unwrap();
        let files = vec![ProjectFileChange {
            relative_path: PathBuf::from("assets/icon.png"),
            before: Some(b"original bytes".to_vec()),
            after: Vec::new(),
            delete: true,
        }];
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        apply(root, &files, &mut entries, &mut directories).unwrap();
        fs::write(root.join("assets/icon.png"), b"user recreated it").unwrap();

        let error = revert_project_changes(
            ProjectChangeRestore {
                root,
                metadata_relative: Path::new(METADATA),
                backup_directory: Path::new(BACKUPS),
                backup_id: "test-1",
                entries: &entries,
                created_directories: &directories,
                updated_metadata: b"{}",
                label: "test files",
            },
        )
        .unwrap_err();

        assert!(error.contains("changed after test files deletion"));
        assert_eq!(
            fs::read(root.join("assets/icon.png")).unwrap(),
            b"user recreated it"
        );
    }

    #[test]
    fn stale_snapshot_and_duplicate_paths_are_rejected_before_writing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("assets/icon.png"), b"changed").unwrap();
        let stale = vec![change("assets/icon.png", Some(b"old"), b"generated")];
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        assert!(
            apply(root, &stale, &mut entries, &mut directories)
                .unwrap_err()
                .contains("changed after the preview")
        );
        assert!(!root.join(METADATA).exists());
        assert!(!root.join(BACKUPS).exists());

        let duplicate = vec![
            change("assets/icon.png", Some(b"changed"), b"one"),
            change("assets/icon.png", Some(b"changed"), b"two"),
        ];
        assert!(
            apply(root, &duplicate, &mut entries, &mut directories)
                .unwrap_err()
                .contains("more than once")
        );
        assert_eq!(fs::read(root.join("assets/icon.png")).unwrap(), b"changed");
    }

    #[test]
    fn preview_reports_drift_against_the_active_generated_file_record() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let generated =
            vec![change("generated/file.txt", None, b"generated\nversion")];
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        apply(root, &generated, &mut entries, &mut directories).unwrap();
        fs::write(root.join("generated/file.txt"), b"hand-edited\nversion").unwrap();

        let proposed = vec![change(
            "generated/file.txt",
            Some(b"hand-edited\nversion"),
            b"new\nversion",
        )];
        let drift =
            preview_generated_file_drift(root, Path::new(METADATA), &proposed)
                .unwrap();
        assert_eq!(drift.len(), 1);
        assert_eq!(drift[0].relative_path, Path::new("generated/file.txt"));
        assert!(drift[0].diff.contains("-hand-edited"));
        assert!(drift[0].diff.contains("+new"));

        let metadata_path = root.join(METADATA);
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
        metadata["reverted"] = serde_json::json!(true);
        fs::write(&metadata_path, serde_json::to_vec(&metadata).unwrap()).unwrap();
        assert!(
            preview_generated_file_drift(root, Path::new(METADATA), &proposed)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn preview_summarizes_a_deleted_generated_binary() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let original = [0, 1, 2, 3];
        let generated = vec![change("generated/image.bin", None, &original)];
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        apply(root, &generated, &mut entries, &mut directories).unwrap();
        fs::remove_file(root.join("generated/image.bin")).unwrap();

        let proposed = vec![change("generated/image.bin", None, &[4, 5, 6])];
        let drift =
            preview_generated_file_drift(root, Path::new(METADATA), &proposed)
                .unwrap();

        assert_eq!(drift.len(), 1);
        assert!(drift[0].diff.contains(&digest(&original)));
        assert!(drift[0].diff.contains("Current: missing"));
        assert!(drift[0].diff.contains("Proposed SHA-256"));
    }

    #[test]
    fn apply_rolls_back_earlier_writes_without_overwriting_a_later_change() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(root.join("first.txt"), b"before first").unwrap();
        fs::write(root.join("second.txt"), b"before second").unwrap();
        let files = vec![
            change("first.txt", Some(b"before first"), b"generated first"),
            change("second.txt", Some(b"before second"), b"generated second"),
        ];

        let result = apply_project_changes(
            root,
            Path::new(METADATA),
            Path::new(BACKUPS),
            "rollback-1",
            &files,
            "test files",
            |_, _| {
                fs::write(root.join("second.txt"), b"external change").unwrap();
                Ok(serde_json::json!({"version": 1}))
            },
        );

        assert!(result.unwrap_err().contains("changed after the preview"));
        assert_eq!(fs::read(root.join("first.txt")).unwrap(), b"before first");
        assert_eq!(
            fs::read(root.join("second.txt")).unwrap(),
            b"external change"
        );
    }

    #[test]
    fn revert_refuses_to_overwrite_a_modified_generated_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let files = vec![change("generated/file.txt", None, b"generated")];
        let mut entries = Vec::new();
        let mut directories = Vec::new();
        apply(root, &files, &mut entries, &mut directories).unwrap();
        fs::write(root.join("generated/file.txt"), b"user edit").unwrap();
        let result = revert_project_changes(
            ProjectChangeRestore {
                root,
                metadata_relative: Path::new(METADATA),
                backup_directory: Path::new(BACKUPS),
                backup_id: "test-1",
                entries: &entries,
                created_directories: &directories,
                updated_metadata: b"{}",
                label: "test files",
            },
        );
        assert!(result.unwrap_err().contains("refusing to overwrite"));
        assert_eq!(
            fs::read(root.join("generated/file.txt")).unwrap(),
            b"user edit"
        );
    }

    #[test]
    fn backup_cleanup_retains_unexpected_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let backup_root = root.join(BACKUPS).join("cleanup-1");
        fs::create_dir_all(&backup_root).unwrap();
        fs::write(backup_root.join("before-0.bin"), b"prior bytes").unwrap();
        let unexpected = backup_root.join("keep.txt");
        fs::write(&unexpected, b"user data").unwrap();
        let entries = vec![BackupEntry {
            relative_path: "asset.bin".into(),
            backup_file: "before-0.bin".into(),
            had_previous: true,
            generated_sha256: String::new(),
            deleted: false,
        }];

        assert!(
            remove_project_backup_directory(
                root,
                Path::new(BACKUPS),
                "cleanup-1",
                &entries,
                "test files",
            )
            .is_err()
        );
        assert_eq!(
            fs::read(backup_root.join("before-0.bin")).unwrap(),
            b"prior bytes"
        );
        assert_eq!(fs::read(unexpected).unwrap(), b"user data");
    }
}
