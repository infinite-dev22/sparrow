//! Reviewed splash background changes for Resource Manager.

use super::project_changes::{
    BackupEntry, GeneratedFileDrift, ProjectFileChange, apply_project_changes,
    preview_generated_file_drift, read_regular_file_or_missing,
    revert_project_changes, safe_project_path,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const METADATA: &str = ".sparrow/splash/last-backup.json";
const BACKUPS: &str = ".sparrow/splash/backups";
const SETTINGS: &str = ".sparrow/splash.json";
const MANAGED_MARKER: &str = "<!-- Sparrow splash screen: managed -->";
const IOS_MANAGED_MARKER: &str =
    "<!-- Sparrow splash screen: managed iOS background -->";
const COLOR_NAME: &str = "sparrow_splash_background";
static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SplashSettings {
    version: u32,
    pub(super) light_background: String,
    pub(super) dark_background: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SplashBackupMetadata {
    version: u32,
    backup_id: String,
    reverted: bool,
    files: Vec<BackupEntry>,
    created_directories: Vec<String>,
}

#[derive(Clone, Debug)]
pub(super) struct SplashPlan {
    root: PathBuf,
    backup_id: String,
    files: Vec<ProjectFileChange>,
    drift: Vec<GeneratedFileDrift>,
}

pub(super) fn preview_splash_plan(
    root: &Path,
    light_color: &str,
    dark_color: &str,
) -> Result<SplashPlan, String> {
    let light_color = validate_color(light_color)?;
    let dark_color = if dark_color.trim().is_empty() {
        None
    } else {
        Some(validate_color(dark_color)?)
    };
    let night_background = dark_color.as_deref().unwrap_or(&light_color);
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    if !root.join("pubspec.yaml").is_file() {
        return Err("Open a Flutter project with a pubspec.yaml file first.".into());
    }
    load_splash_settings(&root)?;
    if !platform_folder_present(&root, "android") {
        return Err(format!(
            "The Android platform folder is required, and this tool does not add missing platforms. Detected platform folders: {}.",
            platform_folder_summary(&root)
        ));
    }

    let resource_root = Path::new("android/app/src/main/res");
    let legacy_drawable = resource_root.join("drawable/launch_background.xml");
    let v21_drawable = resource_root.join("drawable-v21/launch_background.xml");
    let base_styles = resource_root.join("values/styles.xml");
    let night_styles = resource_root.join("values-night/styles.xml");
    let legacy = required_file(&root, &legacy_drawable)?;
    let v21 = required_file(&root, &v21_drawable)?;
    validate_launch_theme(&required_file(&root, &base_styles)?, "light")?;
    validate_launch_theme(&required_file(&root, &night_styles)?, "dark")?;

    let mut files = vec![
        changed_file(
            &root,
            legacy_drawable,
            update_layer_background(&legacy, "@android:color/white")?,
        )?,
        changed_file(
            &root,
            v21_drawable,
            update_layer_background(&v21, "?android:colorBackground")?,
        )?,
    ];

    let colors_path = resource_root.join("values/sparrow_splash_colors.xml");
    let night_colors_path =
        resource_root.join("values-night/sparrow_splash_colors.xml");
    files.push(changed_file(
        &root,
        colors_path,
        color_resources(&light_color),
    )?);
    files.push(changed_file(
        &root,
        night_colors_path,
        color_resources(night_background),
    )?);

    for (path, parent) in [
        (
            resource_root.join("values-v31/styles.xml"),
            "@android:style/Theme.Light.NoTitleBar",
        ),
        (
            resource_root.join("values-night-v31/styles.xml"),
            "@android:style/Theme.Black.NoTitleBar",
        ),
    ] {
        files.push(changed_file(&root, path, api_31_styles(parent))?);
    }

    if let Some(ios_background) = ios_background_file(&root, &light_color)? {
        files.push(ios_background);
    }

    let settings = SplashSettings {
        version: 1,
        light_background: light_color,
        dark_background: dark_color.unwrap_or_default(),
    };
    let settings_bytes = serde_json::to_vec_pretty(&settings)
        .map_err(|error| format!("Could not encode splash settings: {error}"))?;
    files.push(changed_file(
        &root,
        PathBuf::from(SETTINGS),
        settings_bytes,
    )?);

    let drift = preview_generated_file_drift(&root, Path::new(METADATA), &files)?;
    Ok(SplashPlan {
        root,
        backup_id: new_backup_id(),
        files,
        drift,
    })
}

fn ios_background_file(
    root: &Path,
    light_color: &str,
) -> Result<Option<ProjectFileChange>, String> {
    let ios_root = safe_project_path(root, Path::new("ios"))?;
    match fs::symlink_metadata(&ios_root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        Err(error) => {
            return Err(format!("Could not inspect the iOS project: {error}"));
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err("The project's ios path is not a directory.".into());
        }
        Ok(_) => {}
    }

    let storyboard_path = Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard");
    let storyboard = required_ios_file(root, storyboard_path)?;
    let info_plist = required_ios_file(root, Path::new("ios/Runner/Info.plist"))?;
    validate_ios_launch_reference(&info_plist)?;
    let updated = update_ios_background(&storyboard, light_color)?;
    changed_file(root, storyboard_path.to_path_buf(), updated).map(Some)
}

fn required_ios_file(root: &Path, relative: &Path) -> Result<Vec<u8>, String> {
    let path = safe_project_path(root, relative)?;
    read_regular_file_or_missing(&path)?.ok_or_else(|| {
        format!(
            "The verified Flutter iOS launch template is incomplete: {} is missing.",
            relative.display()
        )
    })
}

fn validate_ios_launch_reference(bytes: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "The iOS Info.plist is not valid UTF-8.".to_string())?;
    if !text.contains("<key>UILaunchStoryboardName</key>")
        || !text.contains("<string>LaunchScreen</string>")
    {
        return Err(
            "The iOS Info.plist does not use the verified LaunchScreen storyboard; it was left untouched."
                .into(),
        );
    }
    Ok(())
}

fn update_ios_background(
    bytes: &[u8],
    light_color: &str,
) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "The iOS launch storyboard is not valid UTF-8.".to_string())?;
    if !text.contains("launchScreen=\"YES\"")
        || !text.contains("image=\"LaunchImage\"")
    {
        return Err(
            "The iOS launch storyboard is customized; Sparrow left it untouched."
                .into(),
        );
    }
    let root_view_start = text.find("<view key=\"view\"").ok_or_else(|| {
        "The iOS launch storyboard has no standard root view.".to_string()
    })?;
    let root_view_end = text[root_view_start..]
        .find("</view>")
        .map(|offset| root_view_start + offset)
        .ok_or_else(|| "The iOS launch root view is malformed.".to_string())?;

    let color_tag = "<color key=\"backgroundColor\"";
    let mut color_matches = text.match_indices(color_tag);
    let Some((color_start, _)) = color_matches.next() else {
        return Err(
            "The iOS launch storyboard has no standard root background color."
                .into(),
        );
    };
    if color_matches.next().is_some() {
        return Err(
            "The iOS launch storyboard has multiple background colors; Sparrow left it untouched."
                .into(),
        );
    }
    if color_start < root_view_start || color_start >= root_view_end {
        return Err(
            "The iOS launch background is not on the standard root view.".into(),
        );
    }
    let color_end = text[color_start..]
        .find("/>")
        .map(|offset| color_start + offset + 2)
        .ok_or_else(|| {
            "The iOS launch background color is malformed.".to_string()
        })?;
    let current_color = &text[color_start..color_end];
    let marker_before = text[..color_start].trim_end().ends_with(IOS_MANAGED_MARKER);
    let is_default_white = current_color
        == "<color key=\"backgroundColor\" red=\"1\" green=\"1\" blue=\"1\" alpha=\"1\" colorSpace=\"custom\" customColorSpace=\"sRGB\"/>";
    if !marker_before && !is_default_white {
        return Err(
            "The iOS launch background is customized and is not Sparrow-managed; it was left untouched."
                .into(),
        );
    }
    if text.matches(IOS_MANAGED_MARKER).count() > 1 {
        return Err(
            "The iOS launch storyboard has duplicate Sparrow markers.".into()
        );
    }

    let color_values = light_color
        .strip_prefix('#')
        .expect("validated splash colors have a leading hash")
        .as_bytes()
        .chunks_exact(2)
        .map(|digits| {
            let pair = std::str::from_utf8(digits).expect("hex digits are ASCII");
            u8::from_str_radix(pair, 16)
                .expect("validated splash colors are hexadecimal") as f64
                / 255.0
        })
        .map(|channel| format!("{channel:.6}"))
        .collect::<Vec<_>>();
    let replacement = format!(
        "{IOS_MANAGED_MARKER}\n<color key=\"backgroundColor\" red=\"{}\" green=\"{}\" blue=\"{}\" alpha=\"1\" colorSpace=\"custom\" customColorSpace=\"sRGB\"/>",
        color_values[0], color_values[1], color_values[2]
    );
    let mut updated = text.to_owned();
    let replace_start = if marker_before {
        text[..color_start]
            .rfind(IOS_MANAGED_MARKER)
            .expect("marker_before checked above")
    } else {
        color_start
    };
    updated.replace_range(replace_start..color_end, &replacement);
    Ok(updated.into_bytes())
}

fn validate_color(value: &str) -> Result<String, String> {
    let digits = value.strip_prefix('#').unwrap_or_default();
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Enter an opaque RGB color in #RRGGBB format.".into());
    }
    Ok(format!("#{digits}").to_ascii_uppercase())
}

fn required_file(root: &Path, relative: &Path) -> Result<Vec<u8>, String> {
    let path = safe_project_path(root, relative)?;
    read_regular_file_or_missing(&path)?.ok_or_else(|| {
        format!(
            "This project does not use the verified Flutter Android splash template: {} is missing.",
            relative.display()
        )
    })
}

fn changed_file(
    root: &Path,
    relative_path: PathBuf,
    after: Vec<u8>,
) -> Result<ProjectFileChange, String> {
    let path = safe_project_path(root, &relative_path)?;
    let before = read_regular_file_or_missing(&path)?;
    if let Some(bytes) = &before
        && relative_path.to_string_lossy().contains("styles")
        && !bytes
            .windows(MANAGED_MARKER.len())
            .any(|window| window == MANAGED_MARKER.as_bytes())
    {
        return Err(format!(
            "{} already exists and is not Sparrow-managed; it was left untouched.",
            relative_path.display()
        ));
    }
    if let Some(bytes) = &before
        && relative_path
            .to_string_lossy()
            .contains("sparrow_splash_colors")
        && !bytes
            .windows(MANAGED_MARKER.len())
            .any(|window| window == MANAGED_MARKER.as_bytes())
    {
        return Err(format!(
            "{} already exists and is not Sparrow-managed; it was left untouched.",
            relative_path.display()
        ));
    }
    Ok(ProjectFileChange {
        relative_path,
        before,
        after,
    })
}

fn validate_launch_theme(bytes: &[u8], mode: &str) -> Result<(), String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("The {mode} Android theme is not valid UTF-8."))?;
    if !text.contains("<style name=\"LaunchTheme\"")
        || !text.contains("android:windowBackground")
        || !text.contains("@drawable/launch_background")
    {
        return Err(format!(
            "The {mode} Android LaunchTheme is customized; Sparrow left it untouched."
        ));
    }
    Ok(())
}

fn update_layer_background(
    bytes: &[u8],
    expected_default: &str,
) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "An Android launch drawable is not valid UTF-8.".to_string())?;
    if !text.contains("<layer-list") {
        return Err(
            "An Android launch drawable is not a layer-list; no files were changed."
                .into(),
        );
    }
    let item_start = text.find("<item").ok_or_else(|| {
        "An Android launch drawable has no background item.".to_string()
    })?;
    let item_end = text[item_start..]
        .find('>')
        .map(|offset| item_start + offset)
        .ok_or_else(|| {
            "An Android launch drawable has a malformed item.".to_string()
        })?;
    let item = &text[item_start..=item_end];
    let attr = "android:drawable=\"";
    let value_start = item
        .find(attr)
        .map(|offset| item_start + offset + attr.len())
        .ok_or_else(|| {
            "The Android launch background item is customized.".to_string()
        })?;
    let value_end = text[value_start..item_end]
        .find('"')
        .map(|offset| value_start + offset)
        .ok_or_else(|| {
            "The Android launch background item is malformed.".to_string()
        })?;
    let current = &text[value_start..value_end];
    if current != expected_default && current != "@color/sparrow_splash_background" {
        return Err("The Android launch background is customized; Sparrow left it untouched.".into());
    }
    let mut updated = text.to_owned();
    updated
        .replace_range(value_start..value_end, "@color/sparrow_splash_background");
    Ok(updated.into_bytes())
}

fn color_resources(color: &str) -> Vec<u8> {
    format!(
        "{MANAGED_MARKER}\n<resources>\n    <color name=\"{COLOR_NAME}\">{color}</color>\n</resources>\n"
    )
    .into_bytes()
}

fn api_31_styles(parent: &str) -> Vec<u8> {
    format!(
        "{MANAGED_MARKER}\n<resources>\n    <style name=\"LaunchTheme\" parent=\"{parent}\">\n        <item name=\"android:windowSplashScreenBackground\">@color/{COLOR_NAME}</item>\n        <item name=\"android:windowBackground\">@drawable/launch_background</item>\n    </style>\n</resources>\n"
    )
    .into_bytes()
}

fn platform_folder_present(root: &Path, folder: &str) -> bool {
    fs::symlink_metadata(root.join(folder))
        .is_ok_and(|metadata| metadata.file_type().is_dir())
}

fn platform_folder_summary(root: &Path) -> String {
    [
        ("Android", "android"),
        ("iOS", "ios"),
        ("Web", "web"),
        ("Windows", "windows"),
        ("macOS", "macos"),
        ("Linux", "linux"),
    ]
    .into_iter()
    .map(|(name, folder)| {
        format!(
            "{name} {}",
            if platform_folder_present(root, folder) {
                "present"
            } else {
                "absent"
            }
        )
    })
    .collect::<Vec<_>>()
    .join(", ")
}

fn new_backup_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{timestamp}-{}",
        NEXT_BACKUP_ID.fetch_add(1, Ordering::Relaxed)
    )
}

pub(super) fn load_splash_settings(
    root: &Path,
) -> Result<Option<SplashSettings>, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    let path = safe_project_path(&root, Path::new(SETTINGS))?;
    let Some(bytes) = read_regular_file_or_missing(&path)? else {
        return Ok(None);
    };
    let settings: SplashSettings =
        serde_json::from_slice(&bytes).map_err(|error| {
            format!("The saved splash settings are invalid: {error}")
        })?;
    if settings.version != 1 {
        return Err("The saved splash settings use an unsupported version.".into());
    }
    Ok(Some(settings))
}

pub(super) fn has_revertible_splash(root: &Path) -> bool {
    read_metadata(root)
        .is_ok_and(|metadata| !metadata.reverted && metadata.version == 1)
}

pub(super) fn revert_last_splash(root: &Path) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    let mut metadata = read_metadata(&root)?;
    if metadata.reverted || metadata.version != 1 {
        return Err("No reversible Sparrow splash change is available.".into());
    }
    metadata.reverted = true;
    let bytes = serde_json::to_vec_pretty(&metadata).map_err(|error| {
        format!("Could not update the splash backup record: {error}")
    })?;
    revert_project_changes(
        &root,
        Path::new(METADATA),
        Path::new(BACKUPS),
        &metadata.backup_id,
        &metadata.files,
        &metadata.created_directories,
        &bytes,
        "splash",
    )
}

fn read_metadata(root: &Path) -> Result<SplashBackupMetadata, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    let path = safe_project_path(&root, Path::new(METADATA))?;
    let bytes = read_regular_file_or_missing(&path)?
        .ok_or_else(|| "No saved splash backup is available.".to_string())?;
    let metadata: SplashBackupMetadata = serde_json::from_slice(&bytes)
        .map_err(|error| format!("The splash backup record is invalid: {error}"))?;
    Ok(metadata)
}

impl SplashPlan {
    pub(super) fn details(&self) -> String {
        let mut lines = self
            .files
            .iter()
            .map(|file| {
                format!(
                    "{}  ·  {}",
                    if file.before.is_some() {
                        "Replace"
                    } else {
                        "Create"
                    },
                    file.relative_path.display()
                )
            })
            .collect::<Vec<_>>();
        lines.extend(self.files.iter().map(|file| {
            format!(
                "Proposed contents — {}\n{}",
                file.relative_path.display(),
                String::from_utf8_lossy(&file.after)
            )
        }));
        lines.push(
            "Android 12+ uses the existing launcher icon; only its system background color is customized.".into(),
        );
        lines.push(
            "Build prerequisite: Android compile SDK 31 or newer; Sparrow does not change SDK settings.".into(),
        );
        lines.push(format!(
            "Detected platform folders: {}.",
            platform_folder_summary(&self.root)
        ));
        lines.push(
            "Only the verified default Android template and standard iOS LaunchScreen are supported; Web and desktop targets are not generated.".into(),
        );
        lines.push(
            "Android product flavors and iOS schemes are not detected or generated."
                .into(),
        );
        if self.files.iter().any(|file| {
            file.relative_path
                == Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard")
        }) {
            lines.push(
                "iOS uses the light color for every appearance; dark-mode colors and image artwork are not supported.".into(),
            );
        }
        lines.push(
            "Web, image artwork, separate Android splash icons, and flavor-specific projects are not supported yet.".into(),
        );
        lines.extend(self.drift.iter().map(|drift| {
            format!(
                "Warning: {} changed since Sparrow generated it.\n{}",
                drift.relative_path.display(),
                drift.diff
            )
        }));
        lines.join("\n")
    }

    pub(super) fn apply(&self) -> Result<(), String> {
        apply_project_changes(
            &self.root,
            Path::new(METADATA),
            Path::new(BACKUPS),
            &self.backup_id,
            &self.files,
            "splash",
            |files, created_directories| {
                serde_json::to_value(SplashBackupMetadata {
                    version: 1,
                    backup_id: self.backup_id.clone(),
                    reverted: false,
                    files,
                    created_directories,
                })
                .map_err(|error| {
                    format!("Could not record the splash backup: {error}")
                })
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project() -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        fs::write(root.join("pubspec.yaml"), "name: splash_probe\n").unwrap();
        let res = root.join("android/app/src/main/res");
        for directory in ["drawable", "drawable-v21", "values", "values-night"] {
            fs::create_dir_all(res.join(directory)).unwrap();
        }
        fs::write(
            res.join("drawable/launch_background.xml"),
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<layer-list xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <item android:drawable=\"@android:color/white\" />\n</layer-list>\n",
        )
        .unwrap();
        fs::write(
            res.join("drawable-v21/launch_background.xml"),
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<layer-list xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <item android:drawable=\"?android:colorBackground\" />\n</layer-list>\n",
        )
        .unwrap();
        for (directory, parent) in [
            ("values", "@android:style/Theme.Light.NoTitleBar"),
            ("values-night", "@android:style/Theme.Black.NoTitleBar"),
        ] {
            fs::write(
                res.join(directory).join("styles.xml"),
                format!(
                    "<resources><style name=\"LaunchTheme\" parent=\"{parent}\"><item name=\"android:windowBackground\">@drawable/launch_background</item></style></resources>\n"
                ),
            )
            .unwrap();
        }
        let ios = root.join("ios/Runner");
        fs::create_dir_all(ios.join("Base.lproj")).unwrap();
        fs::write(
            ios.join("Base.lproj/LaunchScreen.storyboard"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<document type=\"com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB\" version=\"3.0\" launchScreen=\"YES\"><scenes><scene><objects><viewController><view key=\"view\"><subviews><imageView image=\"LaunchImage\"></imageView></subviews><color key=\"backgroundColor\" red=\"1\" green=\"1\" blue=\"1\" alpha=\"1\" colorSpace=\"custom\" customColorSpace=\"sRGB\"/></view></viewController></objects></scene></scenes><resources><image name=\"LaunchImage\" width=\"168\" height=\"185\"/></resources></document>\n",
        )
        .unwrap();
        fs::write(
            ios.join("Info.plist"),
            "<plist><dict><key>UILaunchStoryboardName</key><string>LaunchScreen</string></dict></plist>\n",
        )
        .unwrap();
        project
    }

    #[test]
    fn preview_lists_android_legacy_and_android_12_background_outputs_without_writing()
     {
        let project = project();
        let root = project.path();
        let original = fs::read(
            root.join("android/app/src/main/res/drawable/launch_background.xml"),
        )
        .unwrap();

        let plan = preview_splash_plan(root, "#112233", "#445566").unwrap();
        let details = plan.details();

        assert!(details.contains("drawable/launch_background.xml"));
        assert!(details.contains("values-v31/styles.xml"));
        assert!(details.contains("windowSplashScreenBackground"));
        assert!(details.contains("Android 12+ uses the existing launcher icon"));
        assert!(details.contains("compile SDK 31 or newer"));
        assert!(details.contains("iOS uses the light color for every appearance"));
        assert!(details.contains("Web, image artwork"));
        assert_eq!(
            fs::read(
                root.join("android/app/src/main/res/drawable/launch_background.xml")
            )
            .unwrap(),
            original
        );
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn preview_includes_verified_ios_launch_storyboard_background() {
        let project = project();
        let plan =
            preview_splash_plan(project.path(), "#112233", "#445566").unwrap();

        let storyboard = plan.files.iter().find(|file| {
            file.relative_path
                == Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard")
        });
        let storyboard = storyboard.expect("iOS storyboard is part of the preview");
        let proposed = String::from_utf8_lossy(&storyboard.after);
        assert!(proposed.contains(IOS_MANAGED_MARKER));
        assert!(
            proposed
                .contains("red=\"0.066667\" green=\"0.133333\" blue=\"0.200000\"")
        );
        assert!(proposed.contains("imageView image=\"LaunchImage\""));
    }

    #[test]
    fn preview_rejects_a_custom_unmanaged_ios_background() {
        let project = project();
        let root = project.path();
        let storyboard = root.join("ios/Runner/Base.lproj/LaunchScreen.storyboard");
        let customized = fs::read_to_string(&storyboard).unwrap().replace(
            "red=\"1\" green=\"1\" blue=\"1\"",
            "red=\"0\" green=\"0\" blue=\"0\"",
        );
        fs::write(&storyboard, &customized).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(error.contains("not Sparrow-managed"));
        assert_eq!(fs::read_to_string(storyboard).unwrap(), customized);
    }

    #[test]
    fn android_only_project_remains_supported_without_ios_outputs() {
        let project = project();
        let root = project.path();
        fs::remove_dir_all(root.join("ios")).unwrap();

        let plan = preview_splash_plan(root, "#112233", "").unwrap();

        assert!(
            !plan
                .files
                .iter()
                .any(|file| { file.relative_path.starts_with("ios") })
        );
        assert!(plan.details().contains("Web, image artwork"));
    }

    #[test]
    fn preview_reports_detected_and_unsupported_platform_folders() {
        let project = project();
        let root = project.path();
        for folder in ["web", "windows", "linux"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }

        let details = preview_splash_plan(root, "#112233", "").unwrap().details();

        assert!(details.contains(
            "Detected platform folders: Android present, iOS present, Web present, Windows present, macOS absent, Linux present."
        ));
        assert!(details.contains(
            "Only the verified default Android template and standard iOS LaunchScreen are supported; Web and desktop targets are not generated."
        ));
        assert!(details.contains(
            "Android product flavors and iOS schemes are not detected or generated."
        ));
    }

    #[test]
    fn missing_android_target_error_includes_detected_platforms() {
        let project = project();
        let root = project.path();
        fs::remove_dir_all(root.join("android")).unwrap();
        fs::create_dir_all(root.join("web")).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(error.contains("Android platform folder is required"));
        assert!(error.contains("iOS present"));
        assert!(error.contains("Web present"));
        assert!(error.contains("does not add missing platforms"));
    }

    #[test]
    fn preview_rejects_non_opaque_or_malformed_colors() {
        let project = project();
        let result = preview_splash_plan(project.path(), "#11223344", "#445566");
        assert!(result.unwrap_err().contains("#RRGGBB"));
    }

    #[test]
    fn preview_refuses_to_replace_invalid_existing_splash_settings() {
        let project = project();
        let root = project.path();
        let settings = root.join(SETTINGS);
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(&settings, "user data\n").unwrap();

        let result = preview_splash_plan(root, "#112233", "");

        assert!(
            result
                .unwrap_err()
                .contains("saved splash settings are invalid")
        );
        assert_eq!(fs::read_to_string(settings).unwrap(), "user data\n");
    }

    #[test]
    fn apply_and_revert_restore_the_android_template_byte_for_byte() {
        let project = project();
        let root = project.path();
        let plan = preview_splash_plan(root, "#112233", "#445566").unwrap();
        let original = plan
            .files
            .iter()
            .map(|file| (file.relative_path.clone(), file.before.clone()))
            .collect::<Vec<_>>();

        plan.apply().unwrap();

        assert!(has_revertible_splash(root));
        assert_eq!(
            fs::read(root.join("android/app/src/main/res/values-v31/styles.xml"))
                .unwrap(),
            api_31_styles("@android:style/Theme.Light.NoTitleBar")
        );
        assert_eq!(
            load_splash_settings(root).unwrap().unwrap().dark_background,
            "#445566"
        );

        revert_last_splash(root).unwrap();

        assert!(!has_revertible_splash(root));
        for (relative, bytes) in original {
            match bytes {
                Some(bytes) => {
                    assert_eq!(fs::read(root.join(relative)).unwrap(), bytes)
                }
                None => assert!(!root.join(relative).exists()),
            }
        }
    }

    #[test]
    fn blank_dark_color_uses_light_and_repeated_generation_is_idempotent() {
        let project = project();
        let root = project.path();
        preview_splash_plan(root, "#aabbcc", "")
            .unwrap()
            .apply()
            .unwrap();
        let first = preview_splash_plan(root, "#AABBCC", "").unwrap();

        assert!(first.files.iter().all(|file| {
            fs::read(root.join(&file.relative_path)).unwrap().as_slice()
                == file.after.as_slice()
        }));
        assert_eq!(
            fs::read_to_string(root.join(
                "android/app/src/main/res/values-night/sparrow_splash_colors.xml"
            ))
            .unwrap()
            .contains("#AABBCC"),
            true
        );
        assert_eq!(
            load_splash_settings(root).unwrap().unwrap().dark_background,
            ""
        );
    }

    #[test]
    fn preview_reports_hand_edited_generated_xml_before_a_later_apply() {
        let project = project();
        let root = project.path();
        preview_splash_plan(root, "#112233", "#445566")
            .unwrap()
            .apply()
            .unwrap();
        let drawable =
            root.join("android/app/src/main/res/drawable/launch_background.xml");
        let mut edited = fs::read_to_string(&drawable).unwrap();
        edited.push_str("<!-- local customization -->\n");
        fs::write(&drawable, edited).unwrap();

        let details = preview_splash_plan(root, "#ABCDEF", "#123456")
            .unwrap()
            .details();

        assert!(details.contains("changed since Sparrow generated it"));
        assert!(details.contains("local customization"));
        assert!(details.contains("#ABCDEF"));
    }
}
