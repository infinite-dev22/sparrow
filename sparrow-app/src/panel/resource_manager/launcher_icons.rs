//! Android legacy launcher icon generation and reversible project changes.

use image::{
    ImageFormat, Rgba, RgbaImage,
    imageops::{self, FilterType},
    io::{Limits, Reader},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";
// Legacy sizes are 48 px at mdpi multiplied by the density scales 1, 1.5, 2, 3, and 4.
const OUTPUTS: [(&str, u32); 5] = [
    ("mipmap-mdpi", 48),
    ("mipmap-hdpi", 72),
    ("mipmap-xhdpi", 96),
    ("mipmap-xxhdpi", 144),
    ("mipmap-xxxhdpi", 192),
];
const BACKUP_METADATA: &str = ".sparrow/launcher-icons/last-backup.json";
static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub(super) struct AndroidIconPlan {
    root: PathBuf,
    backup_id: String,
    files: Vec<PlannedFile>,
    warnings: Vec<String>,
}

#[derive(Clone, Debug)]
struct PlannedFile {
    relative_path: PathBuf,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
    size: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BackupMetadata {
    version: u32,
    backup_id: String,
    reverted: bool,
    files: Vec<BackupEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BackupEntry {
    relative_path: String,
    backup_file: String,
    had_previous: bool,
    generated_sha256: String,
}

pub(super) fn preview_android_icon_plan(
    root: &Path,
    source: &Path,
) -> Result<AndroidIconPlan, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    validate_android_project(&root)?;

    let mut reader = Reader::open(source)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| format!("Could not read the PNG icon: {error}"))?;
    if reader.format() != Some(ImageFormat::Png) {
        return Err("Choose a PNG image for the launcher icon.".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let source = reader
        .decode()
        .map_err(|error| format!("Could not decode the launcher icon PNG: {error}"))?
        .into_rgba8();
    let (width, height) = source.dimensions();
    if width == 0 || height == 0 {
        return Err("The selected PNG has no image pixels.".into());
    }

    let mut warnings = Vec::new();
    if width != height {
        warnings.push(format!(
            "The source is {width}×{height}; it will be centered on a transparent square canvas to avoid cropping."
        ));
    }
    if width < 1024 || height < 1024 {
        warnings.push(format!(
            "The source is {width}×{height}; 1024×1024 is recommended, so some generated icons may look soft."
        ));
    }

    let mut files = Vec::with_capacity(OUTPUTS.len());
    for (density, size) in OUTPUTS {
        let relative_path = PathBuf::from("android/app/src/main/res")
            .join(density)
            .join("ic_launcher.png");
        let target = root.join(&relative_path);
        let before = read_regular_file_or_missing(&target)?;
        let pixels = render_square(&source, size);
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, ImageFormat::Png)
            .map_err(|error| {
                format!("Could not encode the {size}×{size} icon: {error}")
            })?;
        files.push(PlannedFile {
            relative_path,
            before,
            after: bytes.into_inner(),
            size,
        });
    }

    Ok(AndroidIconPlan {
        root,
        backup_id: new_backup_id(),
        files,
        warnings,
    })
}

impl AndroidIconPlan {
    pub(super) fn details(&self) -> String {
        let mut lines = self
            .files
            .iter()
            .map(|file| {
                format!(
                    "{}  ·  {} {}×{} PNG",
                    if file.before.is_some() {
                        "Replace"
                    } else {
                        "Create"
                    },
                    file.relative_path.display(),
                    file.size,
                    file.size
                )
            })
            .collect::<Vec<_>>();
        lines.extend(
            self.warnings
                .iter()
                .map(|warning| format!("Warning: {warning}")),
        );
        lines.join("\n")
    }

    pub(super) fn apply(&self) -> Result<(), String> {
        validate_android_project(&self.root)?;
        for file in &self.files {
            let target = safe_project_path(&self.root, &file.relative_path)?;
            if read_regular_file_or_missing(&target)? != file.before {
                return Err(format!(
                    "{} changed after the preview. Preview the icon changes again before applying.",
                    file.relative_path.display()
                ));
            }
        }

        let backup_root = backup_root(&self.root, &self.backup_id)?;
        create_safe_directory(&self.root.join(".sparrow"))?;
        create_safe_directory(&self.root.join(".sparrow/launcher-icons"))?;
        create_safe_directory(&self.root.join(".sparrow/launcher-icons/backups"))?;
        if backup_root.exists() {
            return Err(
                "The icon backup already exists; preview the changes again.".into(),
            );
        }
        create_safe_directory(&backup_root)?;

        let mut entries = Vec::with_capacity(self.files.len());
        for (index, file) in self.files.iter().enumerate() {
            let backup_file = format!("before-{index}.bin");
            if let Some(before) = &file.before {
                fs::write(backup_root.join(&backup_file), before).map_err(
                    |error| format!("Could not save an icon backup: {error}"),
                )?;
            }
            entries.push(BackupEntry {
                relative_path: path_to_manifest(&file.relative_path),
                backup_file,
                had_previous: file.before.is_some(),
                generated_sha256: digest(&file.after),
            });
        }

        let metadata = BackupMetadata {
            version: 1,
            backup_id: self.backup_id.clone(),
            reverted: false,
            files: entries,
        };
        safe_project_path(&self.root, Path::new(BACKUP_METADATA))?;
        let metadata_bytes = serde_json::to_vec_pretty(&metadata)
            .map_err(|error| format!("Could not record the icon backup: {error}"))?;
        let mut applied = Vec::new();
        for (index, file) in self.files.iter().enumerate() {
            let target = match safe_project_path(&self.root, &file.relative_path) {
                Ok(target) => target,
                Err(error) => {
                    return Err(rollback_plan_error(
                        &self.root,
                        &self.files,
                        &applied,
                        error,
                    ));
                }
            };
            let current = match read_regular_file_or_missing(&target) {
                Ok(current) => current,
                Err(error) => {
                    return Err(rollback_plan_error(
                        &self.root,
                        &self.files,
                        &applied,
                        error,
                    ));
                }
            };
            if current != file.before {
                return Err(rollback_plan_error(
                    &self.root,
                    &self.files,
                    &applied,
                    format!(
                        "{} changed after the preview. Preview the icon changes again before applying.",
                        file.relative_path.display()
                    ),
                ));
            }
            if let Err(error) = atomic_write(&target, &file.after) {
                return Err(rollback_plan_error(
                    &self.root,
                    &self.files,
                    &applied,
                    format!("Could not write generated icons: {error}"),
                ));
            }
            applied.push(index);
        }

        let metadata_path =
            match safe_project_path(&self.root, Path::new(BACKUP_METADATA)) {
                Ok(path) => path,
                Err(error) => {
                    return Err(rollback_plan_error(
                        &self.root,
                        &self.files,
                        &applied,
                        error,
                    ));
                }
            };
        if let Err(error) = atomic_write(&metadata_path, &metadata_bytes) {
            return Err(rollback_plan_error(
                &self.root,
                &self.files,
                &applied,
                format!("Could not record the icon backup: {error}"),
            ));
        }
        Ok(())
    }
}

pub(super) fn has_revertible_android_icons(root: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let Ok(path) = safe_project_path(&root, Path::new(BACKUP_METADATA)) else {
        return false;
    };
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BackupMetadata>(&bytes).ok())
        .is_some_and(|metadata| {
            validate_backup_entries(&metadata).is_ok()
                && backup_root(&root, &metadata.backup_id).is_ok()
        })
}

pub(super) fn revert_last_android_icons(root: &Path) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    validate_android_project(&root)?;
    let metadata_path = safe_project_path(&root, Path::new(BACKUP_METADATA))?;
    let bytes = fs::read(&metadata_path).map_err(|error| {
        format!("No saved launcher icon backup is available: {error}")
    })?;
    let mut metadata: BackupMetadata =
        serde_json::from_slice(&bytes).map_err(|error| {
            format!("The launcher icon backup record is invalid: {error}")
        })?;
    validate_backup_entries(&metadata)?;
    let backup_root = backup_root(&root, &metadata.backup_id)?;
    let backup_metadata = fs::symlink_metadata(&backup_root).map_err(|error| {
        format!("Could not inspect the saved launcher icon backup: {error}")
    })?;
    if backup_metadata.file_type().is_symlink() || !backup_metadata.is_dir() {
        return Err(
            "The saved launcher icon backup is not a regular directory.".into()
        );
    }

    let mut restore = Vec::with_capacity(metadata.files.len());
    for entry in &metadata.files {
        let relative_path = manifest_to_path(&entry.relative_path)?;
        let target = safe_project_path(&root, &relative_path)?;
        let generated = read_regular_file_or_missing(&target)?.ok_or_else(|| {
            format!(
                "{} is missing; refusing to revert over a changed project.",
                entry.relative_path
            )
        })?;
        if digest(&generated) != entry.generated_sha256 {
            return Err(format!(
                "{} changed after icon generation; refusing to overwrite the user's edit.",
                entry.relative_path
            ));
        }
        let before = if entry.had_previous {
            let backup_file = safe_project_path(
                &root,
                &Path::new(".sparrow/launcher-icons/backups")
                    .join(&metadata.backup_id)
                    .join(&entry.backup_file),
            )?;
            Some(read_regular_file_or_missing(&backup_file)?.ok_or_else(|| {
                "A saved launcher icon backup file is missing.".to_string()
            })?)
        } else {
            None
        };
        restore.push((relative_path, generated, before));
    }

    let mut restored = Vec::new();
    for (index, (relative_path, _, before)) in restore.iter().enumerate() {
        let target = match safe_project_path(&root, relative_path) {
            Ok(target) => target,
            Err(error) => {
                return Err(rollback_restore_error(
                    &root, &restore, &restored, error,
                ));
            }
        };
        let result = match before {
            Some(bytes) => atomic_write(&target, bytes),
            None => fs::remove_file(&target).map_err(|error| error.to_string()),
        };
        if let Err(error) = result {
            let rollback = rollback_restore(&root, &restore, &restored);
            return match rollback {
                Ok(()) => Err(format!("Could not restore launcher icons: {error}")),
                Err(rollback_error) => Err(format!(
                    "Could not restore launcher icons: {error}; rollback also failed: {rollback_error}"
                )),
            };
        }
        restored.push(index);
    }

    metadata.reverted = true;
    let bytes = serde_json::to_vec_pretty(&metadata).map_err(|error| {
        format!("Could not update the icon backup record: {error}")
    })?;
    let metadata_path = match safe_project_path(&root, Path::new(BACKUP_METADATA)) {
        Ok(path) => path,
        Err(error) => {
            return Err(rollback_restore_error(&root, &restore, &restored, error));
        }
    };
    if let Err(error) = atomic_write(&metadata_path, &bytes) {
        return Err(rollback_restore_error(
            &root,
            &restore,
            &restored,
            format!("Could not update the icon backup record: {error}"),
        ));
    }
    Ok(())
}

fn validate_android_project(root: &Path) -> Result<(), String> {
    let manifest = root.join("android/app/src/main/AndroidManifest.xml");
    let source = fs::read_to_string(&manifest).map_err(|_| {
        "This project has no standard Android app manifest. Add Android support or open an Android Flutter app.".to_string()
    })?;
    let document = roxmltree::Document::parse(&source).map_err(|error| {
        format!("Could not safely inspect AndroidManifest.xml: {error}")
    })?;
    let application = document
        .descendants()
        .find(|node| node.has_tag_name("application"))
        .ok_or_else(|| {
            "AndroidManifest.xml has no application element.".to_string()
        })?;
    let icon = application.attribute((ANDROID_NS, "icon"));
    if icon != Some("@mipmap/ic_launcher") {
        return Err(format!(
            "This project uses a custom Android launcher icon reference ({:?}). Sparrow only replaces the template @mipmap/ic_launcher set in this checkpoint; no files were changed.",
            icon
        ));
    }
    if let Some(round_icon) = application.attribute((ANDROID_NS, "roundIcon"))
        && round_icon != "@mipmap/ic_launcher"
    {
        return Err(format!(
            "This project has a separate roundIcon reference ({round_icon}); no files were changed."
        ));
    }
    for (density, _) in OUTPUTS {
        let directory = root.join("android/app/src/main/res").join(density);
        let metadata = fs::symlink_metadata(&directory).map_err(|_| {
            format!(
                "The standard Android resource directory {} is missing.",
                directory.display()
            )
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!(
                "The Android resource directory {} is not a regular directory.",
                directory.display()
            ));
        }
    }
    Ok(())
}

fn render_square(source: &RgbaImage, size: u32) -> RgbaImage {
    let (width, height) = source.dimensions();
    let scale = (size as f64 / width as f64).min(size as f64 / height as f64);
    let width = ((width as f64 * scale).round() as u32).clamp(1, size);
    let height = ((height as f64 * scale).round() as u32).clamp(1, size);
    let resized = imageops::resize(source, width, height, FilterType::Lanczos3);
    let mut canvas = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    let x = (size - width) / 2;
    let y = (size - height) / 2;
    imageops::overlay(&mut canvas, &resized, i64::from(x), i64::from(y));
    canvas
}

fn read_regular_file_or_missing(path: &Path) -> Result<Option<Vec<u8>>, String> {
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

fn safe_project_path(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(
            "The generated file path is not a safe project-relative path.".into(),
        );
    }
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

fn create_safe_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(format!("{} is not a safe directory.", path.display()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|error| {
                format!("Could not create {}: {error}", path.display())
            })
        }
        Err(error) => Err(format!("Could not inspect {}: {error}", path.display())),
    }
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

fn rollback_plan(
    root: &Path,
    files: &[PlannedFile],
    applied: &[usize],
) -> Result<(), String> {
    for index in applied.iter().rev() {
        let file = &files[*index];
        let target = safe_project_path(root, &file.relative_path)?;
        if read_regular_file_or_missing(&target)?.as_deref()
            != Some(file.after.as_slice())
        {
            return Err(format!(
                "{} changed during icon generation; it was not overwritten during rollback.",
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
    Ok(())
}

fn rollback_plan_error(
    root: &Path,
    files: &[PlannedFile],
    applied: &[usize],
    error: String,
) -> String {
    match rollback_plan(root, files, applied) {
        Ok(()) => error,
        Err(rollback_error) => {
            format!("{error}; rollback also failed: {rollback_error}")
        }
    }
}

fn rollback_restore(
    root: &Path,
    files: &[(PathBuf, Vec<u8>, Option<Vec<u8>>)],
    restored: &[usize],
) -> Result<(), String> {
    for index in restored.iter().rev() {
        let (relative, generated, before) = &files[*index];
        let target = safe_project_path(root, relative)?;
        if read_regular_file_or_missing(&target)?.as_deref() != before.as_deref() {
            return Err(format!(
                "{} changed during icon restoration; it was not overwritten during rollback.",
                relative.display()
            ));
        }
        atomic_write(&target, generated)?;
    }
    Ok(())
}

fn rollback_restore_error(
    root: &Path,
    files: &[(PathBuf, Vec<u8>, Option<Vec<u8>>)],
    restored: &[usize],
    error: String,
) -> String {
    match rollback_restore(root, files, restored) {
        Ok(()) => error,
        Err(rollback_error) => {
            format!("{error}; rollback also failed: {rollback_error}")
        }
    }
}

fn backup_root(root: &Path, backup_id: &str) -> Result<PathBuf, String> {
    if backup_id.is_empty()
        || !backup_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("The launcher icon backup id is invalid.".into());
    }
    safe_project_path(
        root,
        &Path::new(".sparrow/launcher-icons/backups").join(backup_id),
    )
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

fn validate_backup_entries(metadata: &BackupMetadata) -> Result<(), String> {
    if metadata.version != 1 || metadata.reverted {
        return Err("There is no unreverted launcher icon change to restore.".into());
    }
    if metadata.files.len() != OUTPUTS.len() {
        return Err(
            "The launcher icon backup record has an unexpected file count.".into(),
        );
    }
    for (index, (entry, (density, _))) in
        metadata.files.iter().zip(OUTPUTS).enumerate()
    {
        let expected = PathBuf::from("android/app/src/main/res")
            .join(density)
            .join("ic_launcher.png");
        if manifest_to_path(&entry.relative_path)? != expected
            || entry.backup_file != format!("before-{index}.bin")
        {
            return Err(
                "The launcher icon backup record contains an unexpected path."
                    .into(),
            );
        }
    }
    Ok(())
}

fn manifest_to_path(path: &str) -> Result<PathBuf, String> {
    let relative = PathBuf::from(path);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("The icon backup contains an unsafe project path.".into());
    }
    Ok(relative)
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn new_backup_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_BACKUP_ID.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}-{sequence:x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    fn project() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::create_dir_all(root.join("android/app/src/main/res")).unwrap();
        fs::write(
            root.join("android/app/src/main/AndroidManifest.xml"),
            format!(
                "<manifest xmlns:android=\"{ANDROID_NS}\"><application android:icon=\"@mipmap/ic_launcher\" /></manifest>"
            ),
        )
        .unwrap();
        for (density, _) in OUTPUTS {
            fs::create_dir_all(root.join("android/app/src/main/res").join(density))
                .unwrap();
        }
        directory
    }

    fn source_png(directory: &Path, width: u32, height: u32) -> PathBuf {
        let path = directory.join("source.png");
        RgbaImage::from_pixel(width, height, Rgba([40, 100, 180, 255]))
            .save(&path)
            .unwrap();
        path
    }

    fn output_path(root: &Path, density: &str) -> PathBuf {
        root.join("android/app/src/main/res")
            .join(density)
            .join("ic_launcher.png")
    }

    #[test]
    fn preview_lists_template_outputs_without_writing_and_warns_about_source_quality()
     {
        let project = project();
        let source = source_png(project.path(), 600, 400);
        let plan = preview_android_icon_plan(project.path(), &source).unwrap();

        assert_eq!(plan.files.len(), 5);
        assert_eq!(plan.warnings.len(), 2);
        assert!(plan.details().contains("mipmap-mdpi/ic_launcher.png"));
        assert!(plan.details().contains("mipmap-xxxhdpi/ic_launcher.png"));
        assert!(
            plan.details()
                .contains("centered on a transparent square canvas")
        );
        assert!(
            OUTPUTS
                .iter()
                .all(|(density, _)| !output_path(project.path(), density).exists())
        );
        for file in &plan.files {
            let decoded = image::load_from_memory(&file.after).unwrap();
            assert_eq!(decoded.dimensions(), (file.size, file.size));
        }
    }

    #[test]
    fn repeated_previews_generate_byte_identical_icon_files() {
        let project = project();
        let source = source_png(project.path(), 1024, 1024);
        let first = preview_android_icon_plan(project.path(), &source).unwrap();
        let second = preview_android_icon_plan(project.path(), &source).unwrap();

        assert_eq!(
            first
                .files
                .iter()
                .map(|file| &file.after)
                .collect::<Vec<_>>(),
            second
                .files
                .iter()
                .map(|file| &file.after)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn apply_and_revert_restore_existing_bytes_and_remove_new_icons() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let existing = output_path(root, "mipmap-mdpi");
        let original = b"original icon bytes";
        fs::write(&existing, original).unwrap();
        let plan = preview_android_icon_plan(root, &source).unwrap();
        plan.apply().unwrap();

        assert!(has_revertible_android_icons(root));
        assert_eq!(image::image_dimensions(&existing).unwrap(), (48, 48));
        assert!(output_path(root, "mipmap-xxxhdpi").exists());
        revert_last_android_icons(root).unwrap();

        assert_eq!(fs::read(existing).unwrap(), original);
        assert!(!output_path(root, "mipmap-xxxhdpi").exists());
        assert!(!has_revertible_android_icons(root));
    }

    #[test]
    fn apply_refuses_stale_preview_and_revert_preserves_later_user_edits() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let plan = preview_android_icon_plan(root, &source).unwrap();
        fs::write(output_path(root, "mipmap-mdpi"), b"new project file").unwrap();
        assert!(
            plan.apply()
                .unwrap_err()
                .contains("changed after the preview")
        );
        assert_eq!(
            fs::read(output_path(root, "mipmap-mdpi")).unwrap(),
            b"new project file"
        );

        let plan = preview_android_icon_plan(root, &source).unwrap();
        plan.apply().unwrap();
        fs::write(output_path(root, "mipmap-hdpi"), b"hand-edited icon").unwrap();
        assert!(
            revert_last_android_icons(root)
                .unwrap_err()
                .contains("refusing to overwrite the user's edit")
        );
        assert_eq!(
            fs::read(output_path(root, "mipmap-hdpi")).unwrap(),
            b"hand-edited icon"
        );
    }

    #[test]
    fn custom_manifest_icon_reference_is_rejected_without_writes() {
        let project = project();
        let root = project.path();
        fs::write(
            root.join("android/app/src/main/AndroidManifest.xml"),
            format!(
                "<manifest xmlns:android=\"{ANDROID_NS}\"><application android:icon=\"@mipmap/custom_icon\" /></manifest>"
            ),
        )
        .unwrap();
        let source = source_png(root, 1024, 1024);

        let error = preview_android_icon_plan(root, &source).unwrap_err();
        assert!(error.contains("custom Android launcher icon reference"));
        assert!(!output_path(root, "mipmap-mdpi").exists());
    }

    #[test]
    fn revert_rejects_backup_metadata_that_names_an_unrelated_file() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        preview_android_icon_plan(root, &source)
            .unwrap()
            .apply()
            .unwrap();
        let metadata_path = root.join(BACKUP_METADATA);
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
        metadata["files"][0]["relative_path"] = "pubspec.yaml".into();
        fs::write(&metadata_path, serde_json::to_vec(&metadata).unwrap()).unwrap();

        assert!(
            revert_last_android_icons(root)
                .unwrap_err()
                .contains("unexpected path")
        );
        assert!(
            OUTPUTS
                .iter()
                .all(|(density, _)| output_path(root, density).exists())
        );
    }
}
