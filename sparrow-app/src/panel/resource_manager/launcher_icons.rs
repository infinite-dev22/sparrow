//! Android legacy and adaptive launcher icon generation with reversible project changes.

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
// Adaptive layers are 108dp; density pixels are derived from Android's standard density scales.
const ADAPTIVE_OUTPUTS: [(&str, u32, u32); 5] = [
    ("mipmap-mdpi", 108, 66),
    ("mipmap-hdpi", 162, 99),
    ("mipmap-xhdpi", 216, 132),
    ("mipmap-xxhdpi", 324, 198),
    ("mipmap-xxxhdpi", 432, 264),
];
const ADAPTIVE_XML_PATH: &str =
    "android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml";
const ADAPTIVE_DIRECTORY: &str = "android/app/src/main/res/mipmap-anydpi-v26";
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
    size: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BackupMetadata {
    version: u32,
    backup_id: String,
    reverted: bool,
    files: Vec<BackupEntry>,
    #[serde(default)]
    created_directories: Vec<String>,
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
    warnings.push(
        "The adaptive icon uses this PNG as a derived 66dp-safe-zone foreground over white; no pixel preview or monochrome layer is provided.".into(),
    );

    let mut files = Vec::with_capacity(OUTPUTS.len() + ADAPTIVE_OUTPUTS.len() + 1);
    for (density, size) in OUTPUTS {
        let relative_path = PathBuf::from("android/app/src/main/res")
            .join(density)
            .join("ic_launcher.png");
        let target = safe_project_path(&root, &relative_path)?;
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
            size: Some(size),
        });
    }

    for (density, size, safe_size) in ADAPTIVE_OUTPUTS {
        let relative_path = PathBuf::from("android/app/src/main/res")
            .join(density)
            .join("ic_launcher_foreground.png");
        let target = safe_project_path(&root, &relative_path)?;
        let before = read_regular_file_or_missing(&target)?;
        let pixels = render_contained(&source, size, safe_size);
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, ImageFormat::Png)
            .map_err(|error| {
                format!(
                    "Could not encode the {size}×{size} adaptive foreground: {error}"
                )
            })?;
        files.push(PlannedFile {
            relative_path,
            before,
            after: bytes.into_inner(),
            size: Some(size),
        });
    }

    let relative_path = PathBuf::from(ADAPTIVE_XML_PATH);
    let target = safe_project_path(&root, &relative_path)?;
    let before = read_regular_file_or_missing(&target)?;
    files.push(PlannedFile {
        relative_path,
        before,
        after: format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<adaptive-icon xmlns:android=\"{ANDROID_NS}\">\n    <background android:drawable=\"@android:color/white\" />\n    <foreground android:drawable=\"@mipmap/ic_launcher_foreground\" />\n</adaptive-icon>\n"
        )
        .into_bytes(),
        size: None,
    });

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
                let kind = file
                    .size
                    .map(|size| format!("{size}×{size} PNG"))
                    .unwrap_or_else(|| "adaptive icon XML".into());
                format!(
                    "{}  ·  {} {kind}",
                    if file.before.is_some() {
                        "Replace"
                    } else {
                        "Create"
                    },
                    file.relative_path.display()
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

        let created_directories =
            create_project_parent_directories(&self.root, &self.files)?;
        let metadata = BackupMetadata {
            version: 2,
            backup_id: self.backup_id.clone(),
            reverted: false,
            files: entries,
            created_directories: created_directories
                .iter()
                .map(|path| path_to_manifest(path))
                .collect(),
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
                        &created_directories,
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
                        &created_directories,
                        error,
                    ));
                }
            };
            if current != file.before {
                return Err(rollback_plan_error(
                    &self.root,
                    &self.files,
                    &applied,
                    &created_directories,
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
                    &created_directories,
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
                        &created_directories,
                        error,
                    ));
                }
            };
        if let Err(error) = atomic_write(&metadata_path, &metadata_bytes) {
            return Err(rollback_plan_error(
                &self.root,
                &self.files,
                &applied,
                &created_directories,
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
    remove_created_directories(&root, &metadata.created_directories)?;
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
    render_contained(source, size, size)
}

fn render_contained(
    source: &RgbaImage,
    canvas_size: u32,
    content_size: u32,
) -> RgbaImage {
    let (width, height) = source.dimensions();
    let scale = (content_size as f64 / width as f64)
        .min(content_size as f64 / height as f64);
    let width = ((width as f64 * scale).round() as u32).clamp(1, content_size);
    let height = ((height as f64 * scale).round() as u32).clamp(1, content_size);
    let resized = imageops::resize(source, width, height, FilterType::Lanczos3);
    let mut canvas =
        RgbaImage::from_pixel(canvas_size, canvas_size, Rgba([0, 0, 0, 0]));
    let x = (canvas_size - width) / 2;
    let y = (canvas_size - height) / 2;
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

fn create_project_parent_directories(
    root: &Path,
    files: &[PlannedFile],
) -> Result<Vec<PathBuf>, String> {
    let mut created = Vec::new();
    let result = (|| {
        for file in files {
            let Some(parent) = file.relative_path.parent() else {
                return Err("The generated file has no parent directory.".into());
            };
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
) -> Result<(), String> {
    let paths = directories
        .iter()
        .map(|path| manifest_to_path(path))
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
                    || error.kind() == std::io::ErrorKind::DirectoryNotEmpty =>
            {
                // Keep directories that contain files the user added after generation.
            }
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

fn rollback_plan(
    root: &Path,
    files: &[PlannedFile],
    applied: &[usize],
    created_directories: &[PathBuf],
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
    remove_project_directories(root, created_directories)
}

fn rollback_plan_error(
    root: &Path,
    files: &[PlannedFile],
    applied: &[usize],
    created_directories: &[PathBuf],
    error: String,
) -> String {
    match rollback_plan(root, files, applied, created_directories) {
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
    if !matches!(metadata.version, 1 | 2) || metadata.reverted {
        return Err("There is no unreverted launcher icon change to restore.".into());
    }
    let mut expected = OUTPUTS
        .iter()
        .map(|(density, _)| {
            PathBuf::from("android/app/src/main/res")
                .join(density)
                .join("ic_launcher.png")
        })
        .collect::<Vec<_>>();
    if metadata.version == 2 {
        expected.extend(ADAPTIVE_OUTPUTS.iter().map(|(density, _, _)| {
            PathBuf::from("android/app/src/main/res")
                .join(density)
                .join("ic_launcher_foreground.png")
        }));
        expected.push(PathBuf::from(ADAPTIVE_XML_PATH));
    }
    if metadata.files.len() != expected.len() {
        return Err(
            "The launcher icon backup record has an unexpected file count.".into(),
        );
    }
    for (index, (entry, expected_path)) in
        metadata.files.iter().zip(expected).enumerate()
    {
        if manifest_to_path(&entry.relative_path)? != expected_path
            || entry.backup_file != format!("before-{index}.bin")
        {
            return Err(
                "The launcher icon backup record contains an unexpected path."
                    .into(),
            );
        }
    }
    if metadata.created_directories.len() > 1
        || metadata
            .created_directories
            .iter()
            .any(|path| path != ADAPTIVE_DIRECTORY)
        || (metadata.version == 1 && !metadata.created_directories.is_empty())
    {
        return Err(
            "The launcher icon backup record contains an unexpected directory."
                .into(),
        );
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

        assert_eq!(plan.files.len(), 11);
        assert_eq!(plan.warnings.len(), 3);
        assert!(plan.details().contains("mipmap-mdpi/ic_launcher.png"));
        assert!(plan.details().contains("mipmap-xxxhdpi/ic_launcher.png"));
        assert!(plan.details().contains("mipmap-anydpi-v26/ic_launcher.xml"));
        assert!(
            plan.details()
                .contains("centered on a transparent square canvas")
        );
        assert!(
            OUTPUTS
                .iter()
                .all(|(density, _)| !output_path(project.path(), density).exists())
        );
        assert!(!project.path().join(ADAPTIVE_DIRECTORY).exists());
        for file in &plan.files {
            if let Some(size) = file.size {
                let decoded = image::load_from_memory(&file.after).unwrap();
                assert_eq!(decoded.dimensions(), (size, size));
            } else {
                roxmltree::Document::parse(
                    std::str::from_utf8(&file.after).unwrap(),
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn adaptive_foreground_is_centered_inside_android_safe_zone() {
        let project = project();
        let source = source_png(project.path(), 1024, 1024);
        let plan = preview_android_icon_plan(project.path(), &source).unwrap();
        let foreground = plan
            .files
            .iter()
            .find(|file| {
                file.relative_path
                    == Path::new("android/app/src/main/res/mipmap-xxxhdpi/ic_launcher_foreground.png")
            })
            .unwrap();
        let image = image::load_from_memory(&foreground.after)
            .unwrap()
            .into_rgba8();

        assert_eq!(image.dimensions(), (432, 432));
        assert_eq!(image.get_pixel(83, 216).0[3], 0);
        assert_eq!(image.get_pixel(84, 216).0[3], 255);
        assert_eq!(image.get_pixel(347, 216).0[3], 255);
        assert_eq!(image.get_pixel(348, 216).0[3], 0);
        let adaptive_xml = plan
            .files
            .iter()
            .find(|file| file.relative_path == Path::new(ADAPTIVE_XML_PATH))
            .unwrap();
        let document = roxmltree::Document::parse(
            std::str::from_utf8(&adaptive_xml.after).unwrap(),
        )
        .unwrap();
        assert_eq!(document.root_element().tag_name().name(), "adaptive-icon");
        let layers = document
            .root_element()
            .children()
            .filter(|node| node.is_element())
            .collect::<Vec<_>>();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].tag_name().name(), "background");
        assert_eq!(
            layers[0].attribute((ANDROID_NS, "drawable")),
            Some("@android:color/white")
        );
        assert_eq!(layers[1].tag_name().name(), "foreground");
        assert_eq!(
            layers[1].attribute((ANDROID_NS, "drawable")),
            Some("@mipmap/ic_launcher_foreground")
        );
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
        assert!(root.join(ADAPTIVE_XML_PATH).exists());
        assert!(
            root.join(
                "android/app/src/main/res/mipmap-xxxhdpi/ic_launcher_foreground.png"
            )
            .exists()
        );
        revert_last_android_icons(root).unwrap();

        assert_eq!(fs::read(existing).unwrap(), original);
        assert!(!output_path(root, "mipmap-xxxhdpi").exists());
        assert!(!root.join(ADAPTIVE_XML_PATH).exists());
        assert!(
            !root
                .join("android/app/src/main/res/mipmap-xxxhdpi/ic_launcher_foreground.png")
                .exists()
        );
        assert!(!root.join(ADAPTIVE_DIRECTORY).exists());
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

    #[test]
    fn legacy_backup_records_without_directory_tracking_remain_supported() {
        let files = OUTPUTS
            .iter()
            .enumerate()
            .map(|(index, (density, _))| {
                serde_json::json!({
                    "relative_path": path_to_manifest(
                        &PathBuf::from("android/app/src/main/res")
                            .join(density)
                            .join("ic_launcher.png")
                    ),
                    "backup_file": format!("before-{index}.bin"),
                    "had_previous": true,
                    "generated_sha256": "0".repeat(64),
                })
            })
            .collect::<Vec<_>>();
        let old_format = serde_json::json!({
            "version": 1,
            "backup_id": "legacy-backup",
            "reverted": false,
            "files": files,
        });
        let metadata: BackupMetadata = serde_json::from_value(old_format).unwrap();

        assert!(metadata.created_directories.is_empty());
        assert!(validate_backup_entries(&metadata).is_ok());
    }
}
