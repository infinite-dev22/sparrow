//! Reviewed, reversible renames for individual Flutter asset files.

use super::{
    apply_asset_project_changes, asset_import_backup_id, edit_pubspec_asset,
    project_changes::{self, ProjectFileChange},
    walk,
};
use std::path::{Path, PathBuf};

const MAX_DART_REFERENCE_FILES: usize = 100;
const MAX_DART_FILE_BYTES: u64 = 256 * 1024;

#[derive(Clone)]
struct DartReferenceEdit {
    change: Option<ProjectFileChange>,
    relative_path: PathBuf,
    preview_lines: Vec<String>,
}

#[derive(Default)]
struct DartReferenceScan {
    edits: Vec<DartReferenceEdit>,
    file_count: usize,
    occurrence_count: usize,
    truncated: bool,
    skipped_large_files: bool,
}

#[derive(Clone)]
pub(super) struct AssetRenamePlan {
    root: PathBuf,
    old_relative: PathBuf,
    new_relative: PathBuf,
    changes: Vec<ProjectFileChange>,
    backup_id: String,
    pubspec_changed: bool,
    details: String,
}

impl AssetRenamePlan {
    pub(super) fn details(&self) -> &str {
        &self.details
    }

    pub(super) fn changes_pubspec(&self) -> bool {
        self.pubspec_changed
    }

    pub(super) fn changed_paths(&self) -> Vec<PathBuf> {
        self.changes
            .iter()
            .map(|change| self.root.join(&change.relative_path))
            .collect()
    }

    pub(super) fn moved_paths(&self) -> (PathBuf, PathBuf) {
        (
            self.root.join(&self.old_relative),
            self.root.join(&self.new_relative),
        )
    }

    pub(super) fn text_updates(&self) -> Vec<(PathBuf, String)> {
        self.changes
            .iter()
            .filter(|change| {
                !change.delete
                    && change.before.is_some()
                    && change.relative_path != self.new_relative
                    && (change.relative_path == Path::new("pubspec.yaml")
                        || change
                            .relative_path
                            .extension()
                            .is_some_and(|ext| ext == "dart"))
            })
            .filter_map(|change| {
                String::from_utf8(change.after.clone())
                    .ok()
                    .map(|text| (self.root.join(&change.relative_path), text))
            })
            .collect()
    }

    pub(super) fn apply(&self) -> Result<super::AssetImportUndo, String> {
        apply_asset_project_changes(
            &self.root,
            self.backup_id.clone(),
            &self.changes,
            self.pubspec_changed,
        )
    }
}

pub(super) fn preview_asset_rename(
    root: &Path,
    source: &Path,
    new_stem: &str,
    update_references: bool,
) -> Result<AssetRenamePlan, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    let metadata = std::fs::symlink_metadata(source)
        .map_err(|error| format!("Could not inspect the asset: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("Only a regular asset file can be renamed.".into());
    }
    let source = source
        .canonicalize()
        .map_err(|error| format!("Could not resolve the asset path: {error}"))?;
    let old_relative = source
        .strip_prefix(&root)
        .map_err(|_| "The asset is outside the open Flutter project.".to_string())?
        .to_path_buf();
    if !old_relative.starts_with("assets") {
        return Err(
            "Rename is currently supported only for files under assets/.".into(),
        );
    }
    if is_resolution_variant(&source) {
        return Err(
            "Rename is unavailable for resolution-aware asset groups; rename the complete group together.".into(),
        );
    }

    let file_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The asset filename is not valid UTF-8.".to_string())?;
    let stem = source
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The asset filename is not valid UTF-8.".to_string())?;
    let extension = source.extension().and_then(|value| value.to_str());
    if !is_safe_filename_stem(new_stem) {
        return Err(
            "Enter a valid filename stem without path separators, reserved names, or control characters; the existing extension is preserved.".into(),
        );
    }
    if new_stem == stem {
        return Err("Choose a different asset filename.".into());
    }
    let new_file_name = extension
        .map(|extension| format!("{new_stem}.{extension}"))
        .unwrap_or_else(|| new_stem.to_string());
    let new_relative = old_relative
        .parent()
        .unwrap_or_else(|| Path::new("assets"))
        .join(&new_file_name);
    let new_path = project_changes::safe_project_path(&root, &new_relative)?;
    if project_changes::read_regular_file_or_missing(&new_path)?.is_some() {
        return Err("A file already exists at the renamed asset destination.".into());
    }

    let old_target = project_changes::safe_project_path(&root, &old_relative)?;
    let before = project_changes::read_regular_file_or_missing(&old_target)?
        .ok_or_else(|| {
            "The asset no longer exists; refresh and preview again.".to_string()
        })?;
    let old_asset_path = manifest_path(&old_relative);
    let new_asset_path = manifest_path(&new_relative);
    let pubspec_path = root.join("pubspec.yaml");
    let original_manifest = std::fs::read_to_string(&pubspec_path)
        .map_err(|error| format!("Could not read pubspec.yaml: {error}"))?;
    let manifest: serde_yaml::Value = serde_yaml::from_str(&original_manifest)
        .map_err(|error| format!("Could not parse pubspec.yaml: {error}"))?;
    let entries = manifest
        .get("flutter")
        .and_then(|flutter| flutter.get("assets"))
        .and_then(serde_yaml::Value::as_sequence);
    let matching_scalar_count = entries
        .into_iter()
        .flatten()
        .filter(|entry| entry.as_str() == Some(&old_asset_path))
        .count();
    let destination_scalar_count = entries
        .into_iter()
        .flatten()
        .filter(|entry| entry.as_str() == Some(&new_asset_path))
        .count();
    let has_mapped_path = entries.into_iter().flatten().any(|entry| {
        entry.get("path").and_then(serde_yaml::Value::as_str)
            == Some(&old_asset_path)
    });
    if has_mapped_path {
        return Err(
            "This asset uses a structured pubspec.yaml entry that Sparrow cannot safely rename; edit that declaration manually.".into(),
        );
    }
    if matching_scalar_count > 1 {
        return Err(
            "Multiple exact pubspec.yaml entries declare this asset; consolidate them before renaming.".into(),
        );
    }
    if destination_scalar_count > 0 {
        return Err(
            "pubspec.yaml already declares the rename destination; choose a different filename.".into(),
        );
    }
    let pubspec_change = if matching_scalar_count == 1 {
        let updated = edit_pubspec_asset(
            &original_manifest,
            Some(&old_asset_path),
            Some(&new_asset_path),
        )?;
        (updated != original_manifest).then_some(updated)
    } else {
        None
    };

    let references = scan_dart_references(
        &root,
        &source,
        &old_asset_path,
        &new_asset_path,
        update_references,
    );
    if update_references && references.truncated {
        return Err(format!(
            "Found matching paths in more than {MAX_DART_REFERENCE_FILES} Dart files; narrow the references and preview again."
        ));
    }

    let mut changes = vec![
        ProjectFileChange {
            relative_path: old_relative.clone(),
            before: Some(before.clone()),
            after: Vec::new(),
            delete: true,
        },
        ProjectFileChange {
            relative_path: new_relative.clone(),
            before: None,
            after: before,
            delete: false,
        },
    ];
    if let Some(updated_manifest) = &pubspec_change {
        changes.push(ProjectFileChange {
            relative_path: PathBuf::from("pubspec.yaml"),
            before: Some(original_manifest.as_bytes().to_vec()),
            after: updated_manifest.as_bytes().to_vec(),
            delete: false,
        });
    }
    if update_references {
        changes.extend(
            references
                .edits
                .iter()
                .filter_map(|reference| reference.change.clone()),
        );
    }

    let mut details = vec![
        format!("Rename {file_name} → {new_file_name}"),
        "The existing file extension is preserved. Only one regular file is changed; resolution-aware groups are not supported.".into(),
        "Dart references are literal path matches only; dynamic references are not analyzed.".into(),
    ];
    match (references.file_count, update_references) {
        (0, _) => details.push(
            "No matching literal paths were found in the scanned Dart files.".into(),
        ),
        (count, true) => {
            details.push(format!(
                "Update {} literal path occurrence(s) across {count} Dart file(s):",
                references.occurrence_count
            ));
            for reference in references.edits.iter().take(8) {
                let Some(change) = &reference.change else {
                    continue;
                };
                let before = String::from_utf8_lossy(
                    change.before.as_deref().unwrap_or_default(),
                );
                let after = String::from_utf8_lossy(&change.after);
                details.push(bounded_text_diff(
                    &reference.relative_path.to_string_lossy(),
                    &before,
                    &after,
                ));
            }
            if count > 8 {
                details.push(format!("…and {} more Dart file(s).", count - 8));
            }
        }
        (count, false) => {
            details.push(format!(
                "Found {} possible literal path occurrence(s) in {count} Dart file(s); these references will not be changed unless you opt in.",
                references.occurrence_count
            ));
            for reference in &references.edits {
                details.push(format!(
                    "{}: {}",
                    reference.relative_path.display(),
                    reference.preview_lines.join(" | ")
                ));
            }
            if count > 8 {
                details.push(format!("…and {} more Dart file(s).", count - 8));
            }
        }
    }
    if let Some(updated_manifest) = &pubspec_change {
        details.push(format!(
            "pubspec.yaml diff:\n{}",
            bounded_text_diff("pubspec.yaml", &original_manifest, updated_manifest,)
        ));
    } else {
        details.push(
            "No exact file entry was changed in pubspec.yaml; any folder declaration is preserved.".into(),
        );
    }
    if references.truncated {
        details.push(format!(
            "Dart reference scan was capped at {MAX_DART_REFERENCE_FILES} matching files; no references beyond that cap are shown."
        ));
    }
    if references.skipped_large_files {
        details.push(format!(
            "Dart files larger than {} KiB or with invalid UTF-8 were not scanned.",
            MAX_DART_FILE_BYTES / 1024
        ));
    }

    Ok(AssetRenamePlan {
        root,
        old_relative,
        new_relative,
        changes,
        backup_id: asset_import_backup_id(),
        pubspec_changed: pubspec_change.is_some(),
        details: details.join("\n"),
    })
}

fn manifest_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            std::path::Component::Normal(value) => Some(value.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn is_resolution_variant(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| super::resolution_scale(name).is_some())
    {
        return true;
    }
    let Some(file_name) = path.file_name() else {
        return false;
    };
    std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| super::resolution_scale(name).is_some())
                && std::fs::symlink_metadata(entry.path().join(file_name)).is_ok_and(
                    |metadata| {
                        metadata.is_file() && !metadata.file_type().is_symlink()
                    },
                )
        })
}

fn scan_dart_references(
    root: &Path,
    source_path: &Path,
    old_asset_path: &str,
    new_asset_path: &str,
    include_changes: bool,
) -> DartReferenceScan {
    let mut paths = Vec::new();
    walk(root, &mut paths, 0);
    let mut scan = DartReferenceScan::default();
    for path in paths {
        if path == source_path
            || path.extension().and_then(|extension| extension.to_str())
                != Some("dart")
            || path.strip_prefix(root).is_ok_and(|relative| {
                relative.components().any(|component| {
                    component.as_os_str().to_string_lossy().starts_with('.')
                })
            })
        {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if metadata.len() > MAX_DART_FILE_BYTES {
            scan.skipped_large_files = true;
            continue;
        }
        let Ok(before) = std::fs::read(&path) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&before) else {
            scan.skipped_large_files = true;
            continue;
        };
        let (after, occurrences) =
            replace_literal_path(text, old_asset_path, new_asset_path);
        if occurrences == 0 {
            continue;
        }
        if include_changes && scan.file_count == MAX_DART_REFERENCE_FILES {
            scan.truncated = true;
            break;
        }
        let relative_path = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        let preview_lines = text
            .lines()
            .zip(after.lines())
            .filter(|(old, new)| old != new)
            .take(3)
            .map(|(old, new)| {
                format!("− {} / + {}", bounded_line(old), bounded_line(new))
            })
            .collect();
        scan.file_count += 1;
        scan.occurrence_count += occurrences;
        let change = include_changes.then(|| ProjectFileChange {
            relative_path,
            before: Some(before),
            after: after.into_bytes(),
            delete: false,
        });
        if include_changes || scan.edits.len() < 8 {
            scan.edits.push(DartReferenceEdit {
                change,
                relative_path: path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_path_buf(),
                preview_lines,
            });
        }
    }
    scan
}

fn replace_literal_path(source: &str, old: &str, new: &str) -> (String, usize) {
    let mut matches = Vec::new();
    for (index, _) in source.match_indices(old) {
        let end = index + old.len();
        let before = source[..index].chars().next_back();
        let after = source[end..].chars().next();
        if before.is_none_or(|character| !is_asset_path_character(character))
            && after.is_none_or(|character| !is_asset_path_character(character))
        {
            matches.push((index, end));
        }
    }
    if matches.is_empty() {
        return (source.to_string(), 0);
    }
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0;
    for (start, end) in &matches {
        output.push_str(&source[cursor..*start]);
        output.push_str(new);
        cursor = *end;
    }
    output.push_str(&source[cursor..]);
    (output, matches.len())
}

fn is_asset_path_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '.' | '/')
}

fn is_safe_filename_stem(stem: &str) -> bool {
    if stem.trim() != stem
        || stem.is_empty()
        || matches!(stem, "." | "..")
        || stem.ends_with(['.', ' '])
        || stem.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | '\0' | '<' | '>' | ':' | '"' | '|' | '?' | '*'
                )
        })
    {
        return false;
    }
    let device_name = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(device_name.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !["COM", "LPT"].iter().any(|prefix| {
            device_name.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
        })
}

fn bounded_line(line: &str) -> String {
    let mut characters = line.chars();
    let mut preview = characters.by_ref().take(300).collect::<String>();
    if characters.next().is_some() {
        preview.push('…');
    }
    preview
}

fn bounded_text_diff(path: &str, before: &str, after: &str) -> String {
    let diff = project_changes::text_diff(path, before, after);
    let mut characters = diff.chars();
    let mut preview = characters.by_ref().take(4_000).collect::<String>();
    if characters.next().is_some() {
        preview.push_str("\n… preview truncated …");
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(manifest: &str) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("assets/images")).unwrap();
        std::fs::create_dir_all(root.path().join("lib")).unwrap();
        std::fs::write(root.path().join("pubspec.yaml"), manifest).unwrap();
        std::fs::write(root.path().join("assets/images/old.png"), b"image bytes")
            .unwrap();
        root
    }

    #[test]
    fn asset_rename_previews_manifest_and_literal_reference_updates_and_undoes() {
        let root = project(
            "# retain\r\nname: probe\r\nflutter:\r\n  assets:\r\n    # asset comment\r\n    - 'assets/images/old.png' # keep note\r\n",
        );
        let original_manifest =
            std::fs::read(root.path().join("pubspec.yaml")).unwrap();
        let original_dart = b"const icon = 'assets/images/old.png';\n";
        std::fs::write(root.path().join("lib/main.dart"), original_dart).unwrap();
        let plan = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            true,
        )
        .unwrap();

        assert!(plan.changes_pubspec());
        assert!(plan.details().contains("assets/images/old.png"));
        assert!(plan.details().contains("assets/images/new.png"));
        assert_eq!(
            std::fs::read(root.path().join("pubspec.yaml")).unwrap(),
            original_manifest
        );

        let undo = plan.apply().unwrap();
        assert!(!root.path().join("assets/images/old.png").exists());
        assert_eq!(
            std::fs::read(root.path().join("assets/images/new.png")).unwrap(),
            b"image bytes"
        );
        assert_eq!(
            std::fs::read_to_string(root.path().join("lib/main.dart")).unwrap(),
            "const icon = 'assets/images/new.png';\n"
        );
        let updated_manifest =
            std::fs::read_to_string(root.path().join("pubspec.yaml")).unwrap();
        assert!(updated_manifest.contains("# retain\r\n"));
        assert!(updated_manifest.contains("# asset comment\r\n"));
        assert!(
            updated_manifest.contains("- 'assets/images/new.png' # keep note\r\n")
        );

        undo.revert().unwrap();
        assert_eq!(
            std::fs::read(root.path().join("assets/images/old.png")).unwrap(),
            b"image bytes"
        );
        assert!(!root.path().join("assets/images/new.png").exists());
        assert_eq!(
            std::fs::read(root.path().join("pubspec.yaml")).unwrap(),
            original_manifest
        );
        assert_eq!(
            std::fs::read(root.path().join("lib/main.dart")).unwrap(),
            original_dart
        );
    }

    #[test]
    fn asset_rename_leaves_dart_references_unchanged_without_opt_in() {
        let root = project(
            "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n",
        );
        let dart = "const icon = 'assets/images/old.png';\n";
        std::fs::write(root.path().join("lib/main.dart"), dart).unwrap();
        let plan = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            false,
        )
        .unwrap();
        assert!(
            plan.details()
                .contains("will not be changed unless you opt in")
        );
        plan.apply().unwrap();
        assert_eq!(
            std::fs::read_to_string(root.path().join("lib/main.dart")).unwrap(),
            dart
        );
    }

    #[test]
    fn asset_rename_preserves_folder_declarations_and_rejects_collisions() {
        let root =
            project("name: probe\nflutter:\n  assets:\n    - assets/images/\n");
        let manifest = std::fs::read(root.path().join("pubspec.yaml")).unwrap();
        let plan = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            false,
        )
        .unwrap();
        assert!(!plan.changes_pubspec());
        assert!(plan.details().contains("folder declaration is preserved"));
        std::fs::write(root.path().join("assets/images/new.png"), b"existing")
            .unwrap();
        assert!(
            preview_asset_rename(
                root.path(),
                &root.path().join("assets/images/old.png"),
                "new",
                false,
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(root.path().join("pubspec.yaml")).unwrap(),
            manifest
        );
    }

    #[test]
    fn asset_rename_refuses_stale_source_and_existing_manifest_destination() {
        let root = project(
            "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n",
        );
        let plan = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            false,
        )
        .unwrap();
        std::fs::write(
            root.path().join("assets/images/old.png"),
            b"changed after preview",
        )
        .unwrap();
        assert!(plan.apply().is_err());
        assert_eq!(
            std::fs::read(root.path().join("assets/images/old.png")).unwrap(),
            b"changed after preview"
        );
        assert!(!root.path().join("assets/images/new.png").exists());

        let manifest = "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n    - assets/images/new.png\n";
        std::fs::write(root.path().join("pubspec.yaml"), manifest).unwrap();
        assert!(
            preview_asset_rename(
                root.path(),
                &root.path().join("assets/images/old.png"),
                "new",
                false,
            )
            .is_err()
        );
    }

    #[test]
    fn asset_rename_refuses_stale_dart_reference_snapshots() {
        let root = project(
            "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n",
        );
        std::fs::write(
            root.path().join("lib/main.dart"),
            "const icon = 'assets/images/old.png';\n",
        )
        .unwrap();
        let plan = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            true,
        )
        .unwrap();
        std::fs::write(
            root.path().join("lib/main.dart"),
            "const icon = 'assets/images/old.png'; // edited\n",
        )
        .unwrap();
        assert!(plan.apply().is_err());
        assert!(root.path().join("assets/images/old.png").exists());
        assert!(!root.path().join("assets/images/new.png").exists());
        assert!(
            std::fs::read_to_string(root.path().join("lib/main.dart"))
                .unwrap()
                .contains("// edited")
        );
    }

    #[test]
    fn asset_rename_reference_preview_is_bounded_for_long_lines() {
        let root = project(
            "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n",
        );
        let dart = format!(
            "const icon = 'assets/images/old.png'; // {}\n",
            "x".repeat(10_000)
        );
        std::fs::write(root.path().join("lib/main.dart"), dart).unwrap();
        let plan = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            false,
        )
        .unwrap();
        assert!(plan.details().len() < 2_000);
        assert!(plan.details().contains('…'));
    }

    #[test]
    fn asset_rename_reference_updates_refuse_scans_over_the_file_cap() {
        let root = project(
            "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n",
        );
        for index in 0..=MAX_DART_REFERENCE_FILES {
            std::fs::write(
                root.path().join(format!("lib/reference_{index}.dart")),
                "const icon = 'assets/images/old.png';\n",
            )
            .unwrap();
        }
        let error = preview_asset_rename(
            root.path(),
            &root.path().join("assets/images/old.png"),
            "new",
            true,
        )
        .err()
        .unwrap();
        assert!(error.contains("more than 100 Dart files"));
    }

    #[test]
    fn asset_rename_rejects_resolution_groups_and_path_like_names() {
        let root = project(
            "name: probe\nflutter:\n  assets:\n    - assets/images/old.png\n",
        );
        std::fs::create_dir_all(root.path().join("assets/images/2.0x")).unwrap();
        std::fs::write(root.path().join("assets/images/2.0x/old.png"), b"variant")
            .unwrap();
        assert!(
            preview_asset_rename(
                root.path(),
                &root.path().join("assets/images/old.png"),
                "new",
                false,
            )
            .is_err()
        );
        std::fs::remove_file(root.path().join("assets/images/2.0x/old.png"))
            .unwrap();
        assert!(
            preview_asset_rename(
                root.path(),
                &root.path().join("assets/images/old.png"),
                "../new",
                false,
            )
            .is_err()
        );
        assert!(
            preview_asset_rename(
                root.path(),
                &root.path().join("assets/images/old.png"),
                "NUL",
                false,
            )
            .is_err()
        );
    }

    #[test]
    fn literal_replacement_does_not_change_prefix_or_suffix_matches() {
        let (updated, count) = replace_literal_path(
            "'assets/old.png' 'assets/old.png.copy' 'prefixassets/old.png'",
            "assets/old.png",
            "assets/new.png",
        );
        assert_eq!(count, 1);
        assert_eq!(
            updated,
            "'assets/new.png' 'assets/old.png.copy' 'prefixassets/old.png'"
        );
    }
}
