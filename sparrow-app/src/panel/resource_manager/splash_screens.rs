//! Reviewed splash background changes for Resource Manager.

use super::project_changes::{
    BackupEntry, GeneratedFileDrift, ProjectFileChange, apply_project_changes,
    preview_generated_file_drift, read_regular_file_or_missing,
    revert_project_changes, safe_project_path, text_diff,
};
use super::splash_preview::{SplashPreview, render_previews};
use image::{
    ImageFormat, Rgba, RgbaImage,
    imageops::{self, FilterType},
    io::{Limits, Reader},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt, fs,
    io::Cursor,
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
const IOS_IMAGE_MARKER: &str =
    "<!-- Sparrow splash screen: managed iOS image content mode -->";
const WEB_MANAGED_START: &str = "<!-- Sparrow splash screen: managed web start -->";
const WEB_MANAGED_END: &str = "<!-- Sparrow splash screen: managed web end -->";
pub(super) const WEB_SPLASH_IMAGE: &str = "web/sparrow_splash/splash.png";
const WEB_IMAGE_VW: u32 = 70;
const WEB_IMAGE_VH: u32 = 55;
const WEB_IMAGE_MAX_PX: u32 = 360;
const WEB_EDGE_PADDING_VH: u32 = 8;
const WEB_EDGE_PADDING_PX: u32 = 64;
pub(super) const WEB_LOADER_GAP: u32 = 20;
pub(super) const WEB_LOADER_DIAMETER: u32 = 28;
pub(super) const WEB_LOADER_BORDER: u32 = 3;
const LAUNCHER_ICON_MARKER: &str = "<!-- Sparrow splash screen: launcher icon -->";
pub(super) const IOS_LAUNCH_IMAGE_SET: &str =
    "ios/Runner/Assets.xcassets/LaunchImage.imageset";
// Flutter's template declares 168×185 pt; output pixels are points × 1x/2x/3x.
pub(super) const IOS_LAUNCH_IMAGES: [(&str, u32, u32); 3] = [
    ("LaunchImage.png", 168, 185),
    ("LaunchImage@2x.png", 336, 370),
    ("LaunchImage@3x.png", 504, 555),
];
const MAX_SPLASH_PNG_BYTES: u64 = 25 * 1024 * 1024;
const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";
const DEPRECATED_SPLASH_METADATA: &str =
    "io.flutter.embedding.android.SplashScreenDrawable";
const COLOR_NAME: &str = "sparrow_splash_background";
const SYSTEM_BACKGROUND_ATTRIBUTE: &str = "android:windowSplashScreenBackground";
static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(1);
type IosLaunchImagePlan = (
    Vec<ProjectFileChange>,
    Vec<u8>,
    Option<(PathBuf, [u8; 32])>,
    Vec<String>,
);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum WebSplashPlacement {
    Top,
    #[default]
    Center,
    Bottom,
}

impl WebSplashPlacement {
    pub(super) const ALL: [Self; 3] = [Self::Top, Self::Center, Self::Bottom];

    fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Center => "Center",
            Self::Bottom => "Bottom",
        }
    }
}

impl fmt::Display for WebSplashPlacement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct WebSplashLayout {
    pub(super) placement: WebSplashPlacement,
    pub(super) scale_percent: u8,
}

impl Default for WebSplashLayout {
    fn default() -> Self {
        Self {
            placement: WebSplashPlacement::Center,
            scale_percent: 100,
        }
    }
}

impl WebSplashLayout {
    pub(super) const SCALES: [u8; 4] = [25, 50, 75, 100];

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn image_limits(
        self,
        (width, height): (u32, u32),
    ) -> WebArtworkLimits {
        let scale = f64::from(self.scale_percent) / 100.0;
        let aspect_ratio = f64::from(width) / f64::from(height);
        WebArtworkLimits {
            source_px: f64::from(width) * scale,
            viewport_width_percent: f64::from(WEB_IMAGE_VW) * scale,
            max_px: f64::from(WEB_IMAGE_MAX_PX) * scale,
            // Express the height cap as a width so CSS can preserve the PNG ratio.
            viewport_height_percent: f64::from(WEB_IMAGE_VH) * scale * aspect_ratio,
        }
    }

    pub(super) fn edge_padding(self, viewport_height: u32) -> f64 {
        (f64::from(viewport_height) * f64::from(WEB_EDGE_PADDING_VH) / 100.0)
            .min(f64::from(WEB_EDGE_PADDING_PX))
    }

    fn frame_css(self, has_artwork: bool) -> String {
        let edge = match (self.placement, has_artwork) {
            (WebSplashPlacement::Top, true) => "start",
            (WebSplashPlacement::Bottom, true) => "end",
            _ => return "place-items:center;".into(),
        };
        format!(
            "place-items:{edge} center;box-sizing:border-box;padding-block:min({WEB_EDGE_PADDING_VH}vh,{WEB_EDGE_PADDING_PX}px);"
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct WebArtworkLimits {
    source_px: f64,
    viewport_width_percent: f64,
    max_px: f64,
    viewport_height_percent: f64,
}

impl WebArtworkLimits {
    pub(super) fn width_at(self, (width, height): (u32, u32)) -> f64 {
        self.source_px
            .min(self.viewport_width_percent * f64::from(width) / 100.0)
            .min(self.max_px)
            .min(self.viewport_height_percent * f64::from(height) / 100.0)
    }

    fn css(self) -> String {
        format!(
            "width:min({}px,{}vw,{}px,{}vh);height:auto;",
            self.source_px,
            self.viewport_width_percent,
            self.max_px,
            self.viewport_height_percent,
        )
    }
}

#[derive(Clone, Copy)]
enum LauncherIconLayer {
    Bitmap,
    Drawable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum SplashTarget {
    Android,
    Ios,
    Web,
}

impl SplashTarget {
    pub(super) const ALL: [Self; 3] = [Self::Android, Self::Ios, Self::Web];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Android => "Android",
            Self::Ios => "iOS",
            Self::Web => "Web",
        }
    }

    pub(super) fn present(self, root: &Path) -> bool {
        let folder = match self {
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Web => "web",
        };
        platform_folder_present(root, folder)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SplashSettings {
    version: u32,
    pub(super) light_background: String,
    pub(super) dark_background: String,
    #[serde(default)]
    pub(super) use_launcher_icon: bool,
    #[serde(default)]
    pub(super) ios_image_path: Option<String>,
    #[serde(default)]
    ios_image_managed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) targets: Option<Vec<SplashTarget>>,
    #[serde(default, skip_serializing_if = "WebSplashLayout::is_default")]
    pub(super) web_layout: WebSplashLayout,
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
    launcher_icon_manifest: Option<Vec<u8>>,
    ios_launch_image_catalog: Option<Vec<u8>>,
    source_image_snapshot: Option<(PathBuf, [u8; 32])>,
    warnings: Vec<String>,
    pub(super) previews: Vec<SplashPreview>,
}

enum IosImageSelection<'a> {
    #[cfg(test)]
    Saved,
    Explicit(Option<&'a Path>),
}

#[cfg(test)]
fn preview_splash_plan(
    root: &Path,
    light_color: &str,
    dark_color: &str,
) -> Result<SplashPlan, String> {
    preview_splash_plan_with_selection(
        root,
        light_color,
        dark_color,
        false,
        IosImageSelection::Saved,
        None,
        WebSplashLayout::default(),
    )
}

#[cfg(test)]
pub(super) fn preview_splash_plan_with_launcher_icon(
    root: &Path,
    light_color: &str,
    dark_color: &str,
    use_launcher_icon: bool,
) -> Result<SplashPlan, String> {
    preview_splash_plan_with_selection(
        root,
        light_color,
        dark_color,
        use_launcher_icon,
        IosImageSelection::Saved,
        None,
        WebSplashLayout::default(),
    )
}

#[cfg(test)]
fn preview_splash_plan_with_options(
    root: &Path,
    light_color: &str,
    dark_color: &str,
    use_launcher_icon: bool,
    ios_image_path: Option<&Path>,
) -> Result<SplashPlan, String> {
    preview_splash_plan_with_selection(
        root,
        light_color,
        dark_color,
        use_launcher_icon,
        IosImageSelection::Explicit(ios_image_path),
        None,
        WebSplashLayout::default(),
    )
}

pub(super) fn preview_splash_plan_for_targets(
    root: &Path,
    light_color: &str,
    dark_color: &str,
    use_launcher_icon: bool,
    ios_image_path: Option<&Path>,
    targets: &[SplashTarget],
    web_layout: WebSplashLayout,
) -> Result<SplashPlan, String> {
    preview_splash_plan_with_selection(
        root,
        light_color,
        dark_color,
        use_launcher_icon,
        IosImageSelection::Explicit(ios_image_path),
        Some(targets),
        web_layout,
    )
}

fn preview_splash_plan_with_selection(
    root: &Path,
    light_color: &str,
    dark_color: &str,
    use_launcher_icon: bool,
    image_selection: IosImageSelection<'_>,
    target_selection: Option<&[SplashTarget]>,
    web_layout: WebSplashLayout,
) -> Result<SplashPlan, String> {
    let light_color = validate_color(light_color)?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    if !root.join("pubspec.yaml").is_file() {
        return Err("Open a Flutter project with a pubspec.yaml file first.".into());
    }
    let detected = SplashTarget::ALL
        .into_iter()
        .filter(|target| target.present(&root))
        .collect::<Vec<_>>();
    if detected.is_empty() {
        return Err(format!(
            "A supported Android, iOS, or Web platform folder is required. Sparrow does not add missing platforms. Detected platform folders: {}.",
            platform_folder_summary(&root)
        ));
    }
    let selected = target_selection.unwrap_or(&detected);
    if selected.is_empty() {
        return Err("Select at least one platform to generate splash files.".into());
    }
    if let Some(target) = selected.iter().find(|target| !detected.contains(target)) {
        return Err(format!(
            "{} is missing from the project. Review the platform selection before previewing.",
            target.label()
        ));
    }
    let has_android = selected.contains(&SplashTarget::Android);
    let has_ios = selected.contains(&SplashTarget::Ios);
    let has_web = selected.contains(&SplashTarget::Web);
    if !WebSplashLayout::SCALES.contains(&web_layout.scale_percent) {
        return Err("Choose a Web artwork scale of 25%, 50%, 75%, or 100%.".into());
    }
    let dark_color = if (has_android || has_web) && !dark_color.trim().is_empty() {
        Some(validate_color(dark_color)?)
    } else {
        None
    };
    let previous_settings = load_splash_settings(&root)?;
    let ios_image_path = match image_selection {
        #[cfg(test)]
        IosImageSelection::Saved => previous_settings
            .as_ref()
            .and_then(|settings| settings.ios_image_path.as_deref())
            .map(PathBuf::from),
        IosImageSelection::Explicit(path) => path.map(Path::to_path_buf),
    };
    let allow_managed_image_replacement =
        previous_settings.as_ref().is_some_and(|settings| {
            settings.ios_image_managed || settings.ios_image_path.is_some()
        });
    let manages_ios_image = allow_managed_image_replacement
        && has_ios
        && splash_output_contains(
            &root,
            "ios/Runner/Base.lproj/LaunchScreen.storyboard",
            |text| text.contains(IOS_IMAGE_MARKER),
        )?;
    let manages_web_image = allow_managed_image_replacement
        && has_web
        && splash_output_contains(&root, "web/index.html", |text| {
            text.split_once(WEB_MANAGED_START)
                .and_then(|(_, remainder)| remainder.split_once(WEB_MANAGED_END))
                .is_some_and(|(managed, _)| {
                    managed.contains("src=\"sparrow_splash/splash.png\"")
                })
        })?;
    let (mut files, launcher_icon_manifest) = if has_android {
        android_splash_files(
            &root,
            &light_color,
            dark_color.as_deref().unwrap_or(&light_color),
            use_launcher_icon,
        )?
    } else {
        (Vec::new(), None)
    };

    let image_mode = if ios_image_path.is_some() {
        Some(true)
    } else if manages_ios_image {
        Some(false)
    } else {
        None
    };
    if image_mode == Some(true) && target_selection.is_none() && !has_ios && !has_web
    {
        return Err(
            "A centered splash image requires the standard Flutter iOS or Web platform folder; no files were changed.".into(),
        );
    }
    if has_ios {
        files.push(ios_background_file(&root, &light_color, image_mode)?);
    }
    let mut image_warnings = Vec::new();
    let mut ios_launch_image_catalog = None;
    let mut source_image_snapshot = None;
    if has_web {
        let mut artwork = None;
        if let Some(source_path) = ios_image_path.as_deref() {
            let (image_file, snapshot, dimensions) =
                web_splash_image_file(&root, source_path, manages_web_image)?;
            files.push(image_file);
            source_image_snapshot = Some(snapshot);
            artwork = Some(web_layout.image_limits(dimensions));
        } else if manages_web_image
            && let Some(image_file) = web_splash_image_removal(&root)? {
                files.push(image_file);
            }
        files.push(web_splash_file(
            &root,
            &light_color,
            dark_color.as_deref().unwrap_or(&light_color),
            web_layout,
            artwork,
        )?);
    }
    if has_ios
        && let Some(should_generate) = image_mode {
            let (image_files, catalog, source, warning) = ios_launch_image_files(
                &root,
                ios_image_path.as_deref(),
                should_generate,
                manages_ios_image,
                allow_managed_image_replacement,
            )?;
            files.extend(image_files);
            ios_launch_image_catalog = Some(catalog);
            if let Some(source) = source {
                if source_image_snapshot
                    .as_ref()
                    .is_some_and(|existing| existing != &source)
                {
                    return Err(
                        "The selected splash image changed while preparing the preview; preview again.".into(),
                    );
                }
                source_image_snapshot = Some(source);
            }
            image_warnings = warning;
        }

    let previews = render_previews(
        &files,
        &light_color,
        dark_color.as_deref().unwrap_or(&light_color),
        has_android,
        has_ios,
        has_web.then_some(web_layout),
    )?;
    let saved_dark_color = match dark_color {
        Some(color) => color,
        None if target_selection.is_some() && !has_android && !has_web => {
            previous_settings
                .as_ref()
                .map_or_else(String::new, |settings| {
                    settings.dark_background.clone()
                })
        }
        None => String::new(),
    };
    let settings = SplashSettings {
        version: 1,
        light_background: light_color,
        dark_background: saved_dark_color,
        use_launcher_icon,
        ios_image_path: source_image_snapshot
            .as_ref()
            .map(|(path, _)| path.to_string_lossy().into_owned())
            .or_else(|| {
                ios_image_path
                    .as_deref()
                    .map(|path| path.to_string_lossy().into_owned())
            }),
        ios_image_managed: allow_managed_image_replacement
            || source_image_snapshot.is_some(),
        targets: target_selection.map(|_| {
            SplashTarget::ALL
                .into_iter()
                .filter(|target| selected.contains(target))
                .collect()
        }),
        web_layout,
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
        launcher_icon_manifest,
        ios_launch_image_catalog,
        source_image_snapshot,
        warnings: image_warnings,
        previews,
    })
}

fn splash_output_contains(
    root: &Path,
    relative_path: &str,
    contains: impl FnOnce(&str) -> bool,
) -> Result<bool, String> {
    Ok(read_regular_file_or_missing(&safe_project_path(
        root,
        Path::new(relative_path),
    )?)?
    .as_deref()
    .and_then(|bytes| std::str::from_utf8(bytes).ok())
    .is_some_and(contains))
}

type AndroidSplashFiles = (Vec<ProjectFileChange>, Option<Vec<u8>>);

fn android_splash_files(
    root: &Path,
    light_color: &str,
    night_background: &str,
    use_launcher_icon: bool,
) -> Result<AndroidSplashFiles, String> {
    let resource_root = Path::new("android/app/src/main/res");
    let legacy_drawable = resource_root.join("drawable/launch_background.xml");
    let v21_drawable = resource_root.join("drawable-v21/launch_background.xml");
    let v23_drawable = resource_root.join("drawable-v23/launch_background.xml");
    let v31_drawable = resource_root.join("drawable-v31/launch_background.xml");
    let base_styles = resource_root.join("values/styles.xml");
    let night_styles = resource_root.join("values-night/styles.xml");
    let launcher_icon_manifest = if use_launcher_icon {
        Some(validate_project_launcher_icon(root)?)
    } else {
        None
    };
    validate_no_deprecated_splash_metadata(root)?;
    let legacy = required_file(root, &legacy_drawable)?;
    let v21 = required_file(root, &v21_drawable)?;
    validate_launch_theme(&required_file(root, &base_styles)?, "light")?;
    validate_launch_theme(&required_file(root, &night_styles)?, "dark")?;

    let mut files = vec![
        changed_file(
            root,
            legacy_drawable,
            update_layer_background(
                &legacy,
                "@android:color/white",
                use_launcher_icon,
                LauncherIconLayer::Bitmap,
            )?,
        )?,
        changed_file(
            root,
            v21_drawable,
            update_layer_background(
                &v21,
                "?android:colorBackground",
                use_launcher_icon,
                LauncherIconLayer::Bitmap,
            )?,
        )?,
    ];
    let v23_path = safe_project_path(root, &v23_drawable)?;
    let v23_existing = read_regular_file_or_missing(&v23_path)?;
    if use_launcher_icon || v23_existing.is_some() {
        let v23_source = v23_existing.as_deref().unwrap_or(&v21);
        files.push(changed_file(
            root,
            v23_drawable,
            update_layer_background(
                v23_source,
                "?android:colorBackground",
                use_launcher_icon,
                LauncherIconLayer::Drawable,
            )?,
        )?);
    }
    let v31_path = safe_project_path(root, &v31_drawable)?;
    let v31_existing = read_regular_file_or_missing(&v31_path)?;
    if use_launcher_icon || v31_existing.is_some() {
        let v31_source = v31_existing.as_deref().unwrap_or(&v21);
        files.push(changed_file(
            root,
            v31_drawable,
            update_layer_background(
                v31_source,
                "?android:colorBackground",
                false,
                LauncherIconLayer::Drawable,
            )?,
        )?);
    }

    let colors_path = resource_root.join("values/sparrow_splash_colors.xml");
    let night_colors_path =
        resource_root.join("values-night/sparrow_splash_colors.xml");
    files.push(changed_file(
        root,
        colors_path,
        color_resources(light_color),
    )?);
    files.push(changed_file(
        root,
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
        let before = read_regular_file_or_missing(&safe_project_path(root, &path)?)?;
        let after = match before.as_deref() {
            Some(bytes) => update_api_31_styles(bytes)
                .map_err(|error| format!("{}: {error}", path.display()))?,
            None => api_31_styles(parent),
        };
        files.push(ProjectFileChange {
            relative_path: path,
            before,
            after,
            delete: false,
        });
    }
    Ok((files, launcher_icon_manifest))
}

fn ios_background_file(
    root: &Path,
    light_color: &str,
    image_mode: Option<bool>,
) -> Result<ProjectFileChange, String> {
    let storyboard_path = Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard");
    let storyboard = required_ios_file(root, storyboard_path)?;
    let info_plist = required_ios_file(root, Path::new("ios/Runner/Info.plist"))?;
    validate_ios_launch_reference(&info_plist)?;
    let updated = update_ios_background(&storyboard, light_color, image_mode)?;
    changed_file(root, storyboard_path.to_path_buf(), updated)
}

fn web_splash_file(
    root: &Path,
    light_color: &str,
    dark_color: &str,
    layout: WebSplashLayout,
    artwork: Option<WebArtworkLimits>,
) -> Result<ProjectFileChange, String> {
    let relative_path = Path::new("web/index.html");
    let path = safe_project_path(root, relative_path)?;
    let bytes = read_regular_file_or_missing(&path)?.ok_or_else(|| {
        "The Web platform is present but web/index.html is missing; no files were changed."
            .to_string()
    })?;
    let html = std::str::from_utf8(&bytes).map_err(|_| {
        "web/index.html is not valid UTF-8; no files were changed.".to_string()
    })?;
    let updated =
        update_web_splash_block(html, light_color, dark_color, layout, artwork)?;
    changed_file(root, relative_path.to_path_buf(), updated.into_bytes())
}

type WebSplashImageFile = (ProjectFileChange, (PathBuf, [u8; 32]), (u32, u32));

fn web_splash_image_file(
    root: &Path,
    source_path: &Path,
    allow_managed_replacement: bool,
) -> Result<WebSplashImageFile, String> {
    let (image, canonical_path, digest, bytes) = read_splash_png(source_path)?;
    let relative_path = Path::new(WEB_SPLASH_IMAGE);
    let target = safe_project_path(root, relative_path)?;
    let before = read_regular_file_or_missing(&target)?;
    if before.is_some() && !allow_managed_replacement {
        return Err(
            "web/sparrow_splash/splash.png already exists and is not Sparrow-managed; it was left untouched."
                .into(),
        );
    }
    Ok((
        ProjectFileChange {
            relative_path: relative_path.to_path_buf(),
            before,
            after: bytes,
            delete: false,
        },
        (canonical_path, digest),
        image.dimensions(),
    ))
}

fn web_splash_image_removal(
    root: &Path,
) -> Result<Option<ProjectFileChange>, String> {
    let relative_path = Path::new(WEB_SPLASH_IMAGE);
    let target = safe_project_path(root, relative_path)?;
    let Some(before) = read_regular_file_or_missing(&target)? else {
        return Ok(None);
    };
    Ok(Some(ProjectFileChange {
        relative_path: relative_path.to_path_buf(),
        before: Some(before),
        after: Vec::new(),
        delete: true,
    }))
}

fn update_web_splash_block(
    html: &str,
    light_color: &str,
    dark_color: &str,
    layout: WebSplashLayout,
    artwork: Option<WebArtworkLimits>,
) -> Result<String, String> {
    let script_start = flutter_bootstrap_script_start(html)?;
    let body_start = html.find("<body").ok_or_else(|| {
        "web/index.html has no standard body element; it was left untouched."
            .to_string()
    })?;
    let body_open_end = html[body_start..]
        .find('>')
        .map(|offset| body_start + offset)
        .ok_or_else(|| {
            "web/index.html has a malformed body element; it was left untouched."
                .to_string()
        })?;
    let body_end = html.rfind("</body>").ok_or_else(|| {
        "web/index.html has no closing body element; it was left untouched."
            .to_string()
    })?;
    if script_start <= body_open_end || script_start >= body_end {
        return Err(
            "The Flutter bootstrap script must be inside the standard body element; web/index.html was left untouched."
                .into(),
        );
    }
    let starts = html.matches(WEB_MANAGED_START).count();
    let ends = html.matches(WEB_MANAGED_END).count();
    if starts > 1 || ends > 1 || starts != ends {
        return Err(
            "web/index.html has duplicate or incomplete Sparrow splash markers; it was left untouched."
                .into(),
        );
    }
    if starts == 0
        && [
            "id=\"sparrow-splash\"",
            "id='sparrow-splash'",
            "id=\"sparrow-splash-style\"",
            "id='sparrow-splash-style'",
        ]
        .iter()
        .any(|id| html.contains(id))
    {
        return Err(
            "web/index.html already uses a reserved Sparrow splash element ID; it was left untouched."
                .into(),
        );
    }

    let newline = if html.contains("\r\n") { "\r\n" } else { "\n" };
    let block = web_splash_block(light_color, dark_color, layout, artwork, newline);
    if starts == 1 {
        let start = html.find(WEB_MANAGED_START).unwrap();
        let end = html.find(WEB_MANAGED_END).unwrap() + WEB_MANAGED_END.len();
        if end <= start || end > script_start {
            return Err(
                "web/index.html has misordered Sparrow splash markers or places them after the Flutter bootstrap; it was left untouched."
                    .into(),
            );
        }
        let mut updated = String::with_capacity(html.len() + block.len());
        updated.push_str(&html[..start]);
        updated.push_str(&block);
        updated.push_str(&html[end..]);
        return Ok(updated);
    }

    let line_start = html[..script_start]
        .rfind('\n')
        .map_or(0, |offset| offset + 1);
    let indent = &html[line_start..script_start];
    if !indent.chars().all(char::is_whitespace) {
        return Err(
            "The Flutter bootstrap script is not on its own line; web/index.html was left untouched."
                .into(),
        );
    }
    let mut updated =
        String::with_capacity(html.len() + block.len() + newline.len());
    updated.push_str(&html[..line_start]);
    updated.push_str(&block);
    updated.push_str(newline);
    updated.push_str(indent);
    updated.push_str(&html[script_start..]);
    Ok(updated)
}

fn flutter_bootstrap_script_start(html: &str) -> Result<usize, String> {
    let mut script_start = 0;
    let mut search_from = 0;
    let mut matches = 0;
    while let Some(offset) = html[search_from..].find("<script") {
        let start = search_from + offset;
        let Some(tag_end) = html[start..].find('>') else {
            return Err(
                "web/index.html contains a malformed script tag; no files were changed.".into(),
            );
        };
        let tag_end = start + tag_end;
        if html[start..=tag_end].contains("flutter_bootstrap.js") {
            matches += 1;
            script_start = start;
        }
        search_from = tag_end + 1;
    }
    if matches != 1 {
        return Err(
            "Could not identify exactly one Flutter flutter_bootstrap.js script tag in web/index.html; no files were changed."
                .into(),
        );
    }
    Ok(script_start)
}

fn web_splash_block(
    light_color: &str,
    dark_color: &str,
    layout: WebSplashLayout,
    artwork: Option<WebArtworkLimits>,
    newline: &str,
) -> String {
    let frame_css = layout.frame_css(artwork.is_some());
    let (image_markup, image_css) = artwork.map_or_else(
        || ("", String::new()),
        |limits| {
            (
                "<img class=\"sparrow-splash-image\" src=\"sparrow_splash/splash.png\" alt=\"\">",
                format!("#sparrow-splash .sparrow-splash-image{{display:block;{}}}", limits.css()),
            )
        },
    );
    [
        WEB_MANAGED_START,
        "<style id=\"sparrow-splash-style\">",
        &format!(
            "html,body{{min-height:100%;margin:0;background-color:{light_color};}}"
        ),
        &format!(
            "#sparrow-splash{{position:fixed;inset:0;z-index:2147483647;display:grid;{frame_css}background-color:{light_color};transition:opacity 220ms ease,visibility 220ms ease;}}"
        ),
        &format!(
            "@media(prefers-color-scheme:dark){{html,body,#sparrow-splash{{background-color:{dark_color};}}}}"
        ),
        &format!("#sparrow-splash.sparrow-splash-hidden{{opacity:0;visibility:hidden;pointer-events:none;}}#sparrow-splash .sparrow-splash-content{{display:flex;flex-direction:column;align-items:center;gap:{WEB_LOADER_GAP}px;max-width:90vw;}}{image_css}#sparrow-splash .sparrow-splash-loader{{width:{WEB_LOADER_DIAMETER}px;height:{WEB_LOADER_DIAMETER}px;border:{WEB_LOADER_BORDER}px solid currentColor;border-top-color:transparent;border-radius:50%;animation:sparrow-splash-spin 900ms linear infinite;color:#333;}}@keyframes sparrow-splash-spin{{to{{transform:rotate(360deg);}}}}"),
        "@media(prefers-color-scheme:dark){#sparrow-splash .sparrow-splash-loader{color:#eee;}}@media(prefers-reduced-motion:reduce){#sparrow-splash{transition:none;}#sparrow-splash .sparrow-splash-loader{animation:none;border-top-color:currentColor;}}",
        "</style>",
        &format!("<div id=\"sparrow-splash\" role=\"status\" aria-label=\"Loading app\"><div class=\"sparrow-splash-content\">{image_markup}<div class=\"sparrow-splash-loader\" aria-hidden=\"true\"></div></div></div>"),
        "<script>(function(){var splash=document.getElementById('sparrow-splash');if(!splash)return;window.addEventListener('flutter-first-frame',function(){splash.classList.add('sparrow-splash-hidden');window.setTimeout(function(){splash.remove();},240);},{once:true});})();</script>",
        WEB_MANAGED_END,
    ]
    .join(newline)
}

fn ios_launch_image_files(
    root: &Path,
    source_path: Option<&Path>,
    generate: bool,
    allow_managed_replacement: bool,
    allow_cleared_slots: bool,
) -> Result<IosLaunchImagePlan, String> {
    let catalog_path = Path::new(IOS_LAUNCH_IMAGE_SET).join("Contents.json");
    let catalog = required_ios_file(root, &catalog_path)?;
    validate_ios_launch_image_catalog(&catalog)?;

    let (source, snapshot) = if generate {
        let source_path = source_path.ok_or_else(|| {
            "Choose a PNG launch image before generating iOS artwork.".to_string()
        })?;
        let (source, canonical_path, digest, _) = read_splash_png(source_path)?;
        (Some(source), Some((canonical_path, digest)))
    } else {
        (None, None)
    };

    let mut warnings = Vec::new();
    if let Some(source) = &source {
        let (width, height) = source.dimensions();
        let scale = (IOS_LAUNCH_IMAGES[2].1 as f64 / width as f64)
            .min(IOS_LAUNCH_IMAGES[2].2 as f64 / height as f64);
        if scale > 1.25 {
            warnings.push(format!(
                "The selected image is {width}×{height}; it will be upscaled by about {scale:.1}× for the largest iOS launch-image slot and may look soft."
            ));
        }
    }

    let mut files = Vec::with_capacity(IOS_LAUNCH_IMAGES.len());
    for (filename, width, height) in IOS_LAUNCH_IMAGES {
        let relative_path = Path::new(IOS_LAUNCH_IMAGE_SET).join(filename);
        let target = safe_project_path(root, &relative_path)?;
        let before = read_regular_file_or_missing(&target)?;
        if !allow_managed_replacement
            && let Some(bytes) = before.as_deref() {
                let cleared_dimensions =
                    allow_cleared_slots.then_some((width, height));
                validate_empty_flutter_launch_placeholder(
                    filename,
                    bytes,
                    cleared_dimensions,
                )?;
            }
        let image = source
            .as_ref()
            .map(|source| fit_launch_image(source, width, height))
            .unwrap_or_else(|| {
                RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]))
            });
        let mut encoded = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut encoded, ImageFormat::Png)
            .map_err(|error| {
                format!("Could not encode the iOS launch image {filename}: {error}")
            })?;
        files.push(ProjectFileChange {
            relative_path,
            before,
            after: encoded.into_inner(),
            delete: false,
        });
    }

    Ok((files, catalog, snapshot, warnings))
}

fn validate_ios_launch_image_catalog(bytes: &[u8]) -> Result<(), String> {
    let catalog: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| {
            format!("The iOS LaunchImage asset catalog is invalid JSON: {error}.")
        })?;
    let images = catalog
        .get("images")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| {
            "The iOS LaunchImage catalog has no images array.".to_string()
        })?;
    if images.len() != IOS_LAUNCH_IMAGES.len() {
        return Err(
            "The iOS LaunchImage catalog is customized; Sparrow left it untouched."
                .into(),
        );
    }
    for ((filename, _, _), image) in IOS_LAUNCH_IMAGES.iter().zip(images) {
        if image.get("idiom").and_then(serde_json::Value::as_str)
            != Some("universal")
            || image.get("filename").and_then(serde_json::Value::as_str)
                != Some(*filename)
            || image.get("scale").and_then(serde_json::Value::as_str)
                != Some(match *filename {
                    "LaunchImage.png" => "1x",
                    "LaunchImage@2x.png" => "2x",
                    _ => "3x",
                })
        {
            return Err(
                "The iOS LaunchImage catalog is customized; Sparrow left it untouched."
                    .into(),
            );
        }
    }
    Ok(())
}

fn read_splash_png(
    path: &Path,
) -> Result<(RgbaImage, PathBuf, [u8; 32], Vec<u8>), String> {
    let (canonical_path, bytes) = read_splash_source_bytes(path)?;
    let mut reader = Reader::new(Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .map_err(|error| format!("Could not inspect the selected PNG: {error}."))?;
    if reader.format() != Some(ImageFormat::Png) {
        return Err("Choose a PNG image for the splash artwork.".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let source = reader
        .decode()
        .map_err(|error| format!("Could not decode the splash PNG: {error}."))?
        .into_rgba8();
    if source.width() == 0 || source.height() == 0 {
        return Err("The selected splash PNG has no image pixels.".into());
    }
    let digest = Sha256::digest(&bytes).into();
    Ok((source, canonical_path, digest, bytes))
}

fn read_splash_source_bytes(path: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        format!("Could not inspect the selected splash image: {error}.")
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The selected splash image must be a regular PNG file.".into());
    }
    if metadata.len() > MAX_SPLASH_PNG_BYTES {
        return Err("The selected splash PNG must be 25 MiB or smaller.".into());
    }
    let canonical_path = path.canonicalize().map_err(|error| {
        format!("Could not resolve the selected splash image: {error}.")
    })?;
    let bytes = fs::read(&canonical_path).map_err(|error| {
        format!("Could not read the selected splash image: {error}.")
    })?;
    if bytes.len() as u64 > MAX_SPLASH_PNG_BYTES {
        return Err("The selected splash PNG must be 25 MiB or smaller.".into());
    }
    Ok((canonical_path, bytes))
}

fn validate_empty_flutter_launch_placeholder(
    filename: &str,
    bytes: &[u8],
    cleared_dimensions: Option<(u32, u32)>,
) -> Result<(), String> {
    let image = image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map_err(|_| {
            format!(
                "The iOS {filename} slot is not the verified empty Flutter placeholder; Sparrow left it untouched."
            )
        })?
        .into_rgba8();
    let allowed_size = image.dimensions() == (1, 1)
        || cleared_dimensions == Some(image.dimensions());
    if !allowed_size || image.pixels().any(|pixel| pixel.0[3] != 0) {
        return Err(format!(
            "The iOS {filename} slot already contains custom artwork; Sparrow left it untouched."
        ));
    }
    Ok(())
}

fn fit_launch_image(source: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    // Fit inside each density-scaled canvas; transparent padding prevents cropping.
    let (source_width, source_height) = source.dimensions();
    let scale = (width as f64 / source_width as f64)
        .min(height as f64 / source_height as f64);
    let content_width =
        ((source_width as f64 * scale).round() as u32).clamp(1, width);
    let content_height =
        ((source_height as f64 * scale).round() as u32).clamp(1, height);
    let resized = imageops::resize(
        source,
        content_width,
        content_height,
        FilterType::Lanczos3,
    );
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    imageops::overlay(
        &mut canvas,
        &resized,
        i64::from((width - content_width) / 2),
        i64::from((height - content_height) / 2),
    );
    canvas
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
    image_mode: Option<bool>,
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
        .as_chunks::<2>().0.iter()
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
    if let Some(include_image) = image_mode {
        updated = update_ios_image_content_mode(&updated, include_image)?;
    }
    Ok(updated.into_bytes())
}

fn update_ios_image_content_mode(
    text: &str,
    include_image: bool,
) -> Result<String, String> {
    let mut image_views = text.match_indices("<imageView ");
    let Some((image_view_start, _)) = image_views.next() else {
        return Err(
            "The iOS launch storyboard has no standard LaunchImage view.".into(),
        );
    };
    if image_views.next().is_some() {
        return Err(
            "The iOS launch storyboard has multiple image views; Sparrow left it untouched."
                .into(),
        );
    }
    let image_view_end = text[image_view_start..]
        .find('>')
        .map(|offset| image_view_start + offset)
        .ok_or_else(|| "The iOS launch image view is malformed.".to_string())?;
    let image_view = &text[image_view_start..=image_view_end];
    if !image_view.contains("image=\"LaunchImage\"")
        || !text.contains("firstAttribute=\"centerX\"")
        || !text.contains("firstAttribute=\"centerY\"")
    {
        return Err(
            "The iOS LaunchImage view is not the standard centered template view; Sparrow left it untouched."
                .into(),
        );
    }
    let marker_count = text.matches(IOS_IMAGE_MARKER).count();
    if marker_count > 1 {
        return Err(
            "The iOS launch storyboard has duplicate Sparrow image markers.".into(),
        );
    }
    let marker_before = text[..image_view_start]
        .trim_end()
        .ends_with(IOS_IMAGE_MARKER);
    if marker_count == 1 && !marker_before {
        return Err(
            "The iOS launch image marker moved from its template view; Sparrow left the storyboard untouched."
                .into(),
        );
    }

    let mode_attribute = "contentMode=\"";
    let mode_value_start = image_view
        .find(mode_attribute)
        .map(|offset| image_view_start + offset + mode_attribute.len());
    let current_mode = mode_value_start.and_then(|start| {
        text[start..=image_view_end]
            .find('"')
            .map(|end| &text[start..start + end])
    });
    if include_image {
        if marker_before {
            if current_mode != Some("scaleAspectFit") {
                return Err(
                    "The Sparrow-managed iOS image content mode was edited; restore it or Revert before previewing again."
                        .into(),
                );
            }
            return Ok(text.to_owned());
        }
        if current_mode != Some("center") {
            return Err(
                "The iOS LaunchImage content mode is customized; Sparrow left the storyboard untouched."
                    .into(),
            );
        }
        let mut updated = text.to_owned();
        let value_start =
            mode_value_start.expect("center content mode was validated");
        let value_end = value_start + current_mode.unwrap().len();
        updated.replace_range(value_start..value_end, "scaleAspectFit");
        let tag_start = updated
            .find("<imageView ")
            .expect("the image view was validated");
        let line_start = updated[..tag_start]
            .rfind('\n')
            .map_or(0, |offset| offset + 1);
        let prefix = updated[line_start..tag_start].to_owned();
        let marker = if prefix.chars().all(char::is_whitespace) {
            format!("{IOS_IMAGE_MARKER}\n{prefix}")
        } else {
            format!("\n{IOS_IMAGE_MARKER}\n")
        };
        updated.insert_str(tag_start, &marker);
        Ok(updated)
    } else {
        if !marker_before || current_mode != Some("scaleAspectFit") {
            return Err(
                "The iOS launch image is no longer Sparrow-managed; it was left untouched."
                    .into(),
            );
        }
        let mut updated = text.to_owned();
        let value_start =
            mode_value_start.expect("managed content mode was validated");
        let value_end = value_start + current_mode.unwrap().len();
        updated.replace_range(value_start..value_end, "center");
        let tag_start = updated
            .find("<imageView ")
            .expect("the image view was validated");
        let marker_start = updated[..tag_start]
            .rfind(IOS_IMAGE_MARKER)
            .expect("marker_before was validated");
        let marker_line_start = updated[..marker_start]
            .rfind('\n')
            .map_or(0, |offset| offset + 1);
        let indent = updated[marker_line_start..marker_start].to_owned();
        updated.replace_range(marker_line_start..tag_start, &indent);
        Ok(updated)
    }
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

fn validate_project_launcher_icon(root: &Path) -> Result<Vec<u8>, String> {
    let manifest =
        required_file(root, Path::new("android/app/src/main/AndroidManifest.xml"))?;
    let text = std::str::from_utf8(&manifest)
        .map_err(|_| "The Android manifest is not valid UTF-8.".to_string())?;
    if !text.contains("android:icon=\"@mipmap/ic_launcher\"") {
        return Err(
            "Using the project launcher icon requires the standard android:icon=\"@mipmap/ic_launcher\" reference; the manifest was left untouched.".into(),
        );
    }
    Ok(manifest)
}

fn validate_no_deprecated_splash_metadata(root: &Path) -> Result<(), String> {
    let manifest =
        required_file(root, Path::new("android/app/src/main/AndroidManifest.xml"))?;
    let text = std::str::from_utf8(&manifest)
        .map_err(|_| "The Android manifest is not valid UTF-8.".to_string())?;
    let document = roxmltree::Document::parse(text).map_err(|error| {
        format!("The Android manifest is not valid XML: {error}.")
    })?;
    if document.descendants().any(|node| {
        node.has_tag_name("meta-data")
            && node.attribute((ANDROID_NS, "name"))
                == Some(DEPRECATED_SPLASH_METADATA)
    }) {
        return Err(
            "The Android manifest contains deprecated Flutter SplashScreenDrawable metadata, which Flutter no longer uses and can cause a crash. Remove that meta-data manually, then preview again; AndroidManifest.xml was left untouched.".into(),
        );
    }
    Ok(())
}

fn changed_file(
    root: &Path,
    relative_path: PathBuf,
    after: Vec<u8>,
) -> Result<ProjectFileChange, String> {
    let path = safe_project_path(root, &relative_path)?;
    let before = read_regular_file_or_missing(&path)?;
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
        delete: false,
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
    use_launcher_icon: bool,
    icon_layer: LauncherIconLayer,
) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "An Android launch drawable is not valid UTF-8.".to_string())?;
    if !text.contains("<layer-list") {
        return Err(
            "An Android launch drawable is not a layer-list; no files were changed."
                .into(),
        );
    }
    if text.matches(LAUNCHER_ICON_MARKER).count() > 1 {
        return Err(
            "An Android launch drawable has duplicate Sparrow icon markers.".into(),
        );
    }
    let mut updated = text.to_owned();
    if let Some(marker_start) = updated.find(LAUNCHER_ICON_MARKER) {
        let line_start = updated[..marker_start]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let item_end = updated[marker_start..]
            .find("</item>")
            .map(|offset| marker_start + offset + "</item>".len())
            .or_else(|| {
                updated[marker_start..]
                    .find("/>")
                    .map(|offset| marker_start + offset + "/>".len())
            })
            .ok_or_else(|| {
                "The Sparrow launcher-icon layer is malformed; no files were changed.".to_string()
            })?;
        let line_end = updated[item_end..]
            .find('\n')
            .map_or(updated.len(), |offset| item_end + offset + 1);
        updated.replace_range(line_start..line_end, "");
    }
    let text = updated.as_str();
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
    let already_references_launcher_icon = text
        .contains("android:src=\"@mipmap/ic_launcher\"")
        || text.contains("android:drawable=\"@mipmap/ic_launcher\"");
    updated
        .replace_range(value_start..value_end, "@color/sparrow_splash_background");
    if use_launcher_icon {
        if already_references_launcher_icon {
            return Err(
                "The Android launch drawable already references the launcher icon outside Sparrow's managed layer; it was left untouched.".into(),
            );
        }
        let item_start = updated.find("<item").ok_or_else(|| {
            "An Android launch drawable has no background item.".to_string()
        })?;
        let item_end = updated[item_start..]
            .find("/>")
            .map(|offset| item_start + offset + 2)
            .ok_or_else(|| {
                "The Android launch background item is malformed.".to_string()
            })?;
        let icon_item = match icon_layer {
            LauncherIconLayer::Bitmap => {
                "<item>\n        <bitmap\n            android:gravity=\"center\"\n            android:src=\"@mipmap/ic_launcher\" />\n    </item>"
            }
            LauncherIconLayer::Drawable => {
                "<item\n        android:drawable=\"@mipmap/ic_launcher\"\n        android:gravity=\"center\" />"
            }
        };
        updated.insert_str(
            item_end,
            &format!("\n    {LAUNCHER_ICON_MARKER}\n    {icon_item}"),
        );
    }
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
        "{MANAGED_MARKER}\n<resources>\n    <style name=\"LaunchTheme\" parent=\"{parent}\">\n        <item name=\"{SYSTEM_BACKGROUND_ATTRIBUTE}\">@color/{COLOR_NAME}</item>\n        <item name=\"android:windowBackground\">@drawable/launch_background</item>\n    </style>\n</resources>\n"
    )
    .into_bytes()
}

fn update_api_31_styles(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let xml = std::str::from_utf8(bytes)
        .map_err(|_| "The version-qualified Android theme is not valid UTF-8.")?;
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| format!("Invalid Android theme XML: {error}"))?;
    let resources = document.root_element();
    if !resources.has_tag_name("resources") {
        return Err("Expected an Android resources file.".into());
    }
    let mut themes = resources.children().filter(|node| {
        node.has_tag_name("style") && node.attribute("name") == Some("LaunchTheme")
    });
    let style = themes
        .next()
        .ok_or("Expected a LaunchTheme in this file.")?;
    if themes.next().is_some() {
        return Err("The resources file defines more than one LaunchTheme.".into());
    }
    let mut items = style.children().filter(|node| {
        node.has_tag_name("item")
            && node.attribute("name") == Some(SYSTEM_BACKGROUND_ATTRIBUTE)
    });
    let mut updated = xml.to_owned();
    let value = format!("@color/{COLOR_NAME}");
    if let Some(item) = items.next() {
        if items.next().is_some() {
            return Err(
                "LaunchTheme defines the system splash background twice.".into()
            );
        }
        let range = item.range();
        let element = &xml[range.clone()];
        let Some((open, body)) = element.split_once('>') else {
            return Err("The system splash background item is malformed.".into());
        };
        let content = body
            .rsplit_once("</item")
            .map(|(content, _)| content)
            .ok_or("Expected a system splash background value inside the item.")?;
        if content.contains(['<', '>']) || content.trim().is_empty() {
            return Err("Expected a plain system splash background value.".into());
        }
        let start = range.start + open.len() + 1;
        updated.replace_range(
            start + content.len() - content.trim_start().len()
                ..start + content.trim_end().len(),
            &value,
        );
    } else {
        let range = style.range();
        let element = &xml[range.clone()];
        let line_end = if xml.contains("\r\n") { "\r\n" } else { "\n" };
        let indent = xml[..range.start]
            .rsplit_once('\n')
            .map_or("", |(_, tail)| tail);
        let indent = if indent.trim().is_empty() { indent } else { "" };
        let item = format!(
            "{line_end}{indent}    <item name=\"{SYSTEM_BACKGROUND_ATTRIBUTE}\">{value}</item>"
        );
        if let Some(close) = element.rfind("</style") {
            let start = element[..close]
                .trim_end_matches([' ', '\t', '\r', '\n'])
                .len();
            updated.insert_str(range.start + start, &item);
        } else if element.ends_with("/>") {
            updated.replace_range(
                range.end - 2..range.end,
                &format!(">{item}{line_end}{indent}</style>"),
            );
        } else {
            return Err("The LaunchTheme closing tag is malformed.".into());
        }
    }
    Ok(updated.into_bytes())
}

pub(super) fn platform_folder_present(root: &Path, folder: &str) -> bool {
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
        super::project_changes::ProjectChangeRestore {
            root: &root,
            metadata_relative: Path::new(METADATA),
            backup_directory: Path::new(BACKUPS),
            backup_id: &metadata.backup_id,
            entries: &metadata.files,
            created_directories: &metadata.created_directories,
            updated_metadata: &bytes,
            label: "splash",
        },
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
            if file.relative_path.extension().is_some_and(|ext| ext == "png") {
                format!(
                    "Proposed PNG output — {} ({} bytes; review the scale and image warnings below).",
                    file.relative_path.display(),
                    file.after.len()
                )
            } else if file.relative_path.ends_with("styles.xml")
                && let Some(before) = &file.before
            {
                text_diff(
                    &file.relative_path.to_string_lossy(),
                    &String::from_utf8_lossy(before),
                    &String::from_utf8_lossy(&file.after),
                )
            } else {
                format!(
                    "Proposed contents — {}\n{}",
                    file.relative_path.display(),
                    String::from_utf8_lossy(&file.after)
                )
            }
        }));
        if self
            .files
            .iter()
            .any(|file| file.relative_path.starts_with("android"))
        {
            lines.push(
            "Android 12+ changes the system background color and keeps any existing icon override. Android uses the project's launcher icon by default.".into(),
        );
            if self.launcher_icon_manifest.is_some() {
                lines.push(
                "Android 11 and earlier center the project's @mipmap/ic_launcher. APIs 21–22 use bitmap resources and APIs 23–30 use drawable resources. API 31+ uses the system splash icon. AndroidManifest.xml is unchanged.".into(),
            );
            }
            lines.push(
            "Build prerequisite: Android compile SDK 31 or newer; Sparrow does not change SDK settings.".into(),
        );
        }
        lines.push(format!(
            "Detected platform folders: {}.",
            platform_folder_summary(&self.root)
        ));
        lines.push(
            "Supported outputs are the standard Android template, standard iOS LaunchScreen, and Web index.html; Windows, macOS, and Linux have no standard Flutter native splash mechanism.".into(),
        );
        if self
            .files
            .iter()
            .any(|file| file.relative_path == Path::new("web/index.html"))
        {
            lines.push(
                "Web uses a managed HTML/CSS splash with light/dark colors, reduced-motion handling, and an optional centered PNG. It leaves the base-href and Flutter bootstrap script unchanged and dismisses on the Flutter engine's undocumented flutter-first-frame event; other Flutter versions need validation.".into(),
            );
        }
        lines.push(
            "Android product flavors and iOS schemes are not detected or generated."
                .into(),
        );
        if self.files.iter().any(|file| {
            file.relative_path
                == Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard")
        }) {
            lines.push(
                "Apple recommends a static launch screen that mirrors the first app screen and avoids text; this tool only changes the background and optional centered image. iOS uses the light color for every appearance; separate dark-mode colors are not supported.".into(),
            );
        }
        if self.ios_launch_image_catalog.is_some() {
            if self.source_image_snapshot.is_some() {
                lines.push(
                    "The selected PNG is centered and aspect-fit into the existing iOS LaunchImage 1x/2x/3x slots, preserving transparency; Contents.json is unchanged. Separate Android splash artwork is not generated.".into(),
                );
            } else {
                lines.push(
                    "The custom iOS launch image is being cleared to transparent template-sized assets; Revert restores the previous images and storyboard.".into(),
                );
            }
        }
        if self
            .files
            .iter()
            .any(|file| file.relative_path == Path::new("web/index.html"))
            && self.source_image_snapshot.is_some()
        {
            lines.push(
                "The selected PNG is copied to web/sparrow_splash/splash.png and displayed centered with contain sizing in the Web loading overlay; transparency is preserved.".into(),
            );
        }
        if self.files.iter().any(|file| {
            file.relative_path == Path::new(WEB_SPLASH_IMAGE) && file.delete
        }) {
            lines.push(
                "The managed Web splash image is being cleared; Revert restores the previous PNG and HTML reference.".into(),
            );
        }
        lines.push(
            "Separate Android splash artwork and flavor-specific projects are not supported yet.".into(),
        );
        lines.extend(
            self.warnings
                .iter()
                .map(|warning| format!("Warning: {warning}")),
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
        if let Some(expected_manifest) = &self.launcher_icon_manifest {
            let manifest_path = safe_project_path(
                &self.root,
                Path::new("android/app/src/main/AndroidManifest.xml"),
            )?;
            let current_manifest = read_regular_file_or_missing(&manifest_path)?;
            if current_manifest.as_deref() != Some(expected_manifest.as_slice()) {
                return Err(
                    "The Android manifest changed after preview; review the launcher icon reference and preview again.".into(),
                );
            }
        }
        if let Some(expected_catalog) = &self.ios_launch_image_catalog {
            let catalog_path = safe_project_path(
                &self.root,
                &Path::new(IOS_LAUNCH_IMAGE_SET).join("Contents.json"),
            )?;
            let current_catalog = read_regular_file_or_missing(&catalog_path)?;
            if current_catalog.as_deref() != Some(expected_catalog.as_slice()) {
                return Err(
                    "The iOS LaunchImage catalog changed after preview; review its slots and preview again.".into(),
                );
            }
        }
        if let Some((source_path, expected_digest)) = &self.source_image_snapshot {
            let (_, source_bytes) = read_splash_source_bytes(source_path)?;
            let current_digest: [u8; 32] = Sha256::digest(&source_bytes).into();
            if &current_digest != expected_digest {
                return Err(
                    "The selected splash PNG changed after preview; preview again to review the new image.".into(),
                );
            }
        }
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
            root.join("android/app/src/main/AndroidManifest.xml"),
            "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"><application android:icon=\"@mipmap/ic_launcher\" /></manifest>\n",
        )
        .unwrap();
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
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<document type=\"com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB\" version=\"3.0\" launchScreen=\"YES\"><scenes><scene><objects><viewController><view key=\"view\"><subviews><imageView image=\"LaunchImage\" contentMode=\"center\"></imageView></subviews><constraints><constraint firstAttribute=\"centerX\"/><constraint firstAttribute=\"centerY\"/></constraints><color key=\"backgroundColor\" red=\"1\" green=\"1\" blue=\"1\" alpha=\"1\" colorSpace=\"custom\" customColorSpace=\"sRGB\"/></view></viewController></objects></scene></scenes><resources><image name=\"LaunchImage\" width=\"168\" height=\"185\"/></resources></document>\n",
        )
        .unwrap();
        fs::write(
            ios.join("Info.plist"),
            "<plist><dict><key>UILaunchStoryboardName</key><string>LaunchScreen</string></dict></plist>\n",
        )
        .unwrap();
        project
    }

    fn web_project() -> tempfile::TempDir {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        fs::write(root.join("pubspec.yaml"), "name: splash_web_probe\n").unwrap();
        fs::create_dir_all(root.join("web")).unwrap();
        fs::write(
            root.join("web/index.html"),
            concat!(
                "<!DOCTYPE html>\n<html>\n<head>\n",
                "  <base href=\"$FLUTTER_BASE_HREF\">\n",
                "  <meta charset=\"UTF-8\">\n",
                "  <link rel=\"manifest\" href=\"manifest.json\">\n",
                "</head>\n<body>\n",
                "  <script src=\"flutter_bootstrap.js\" async></script>\n",
                "</body>\n</html>\n",
            ),
        )
        .unwrap();
        project
    }

    fn add_ios_launch_image_set(root: &Path) {
        let imageset = root.join("ios/Runner/Assets.xcassets/LaunchImage.imageset");
        fs::create_dir_all(&imageset).unwrap();
        fs::write(
            imageset.join("Contents.json"),
            r#"{"images":[{"idiom":"universal","filename":"LaunchImage.png","scale":"1x"},{"idiom":"universal","filename":"LaunchImage@2x.png","scale":"2x"},{"idiom":"universal","filename":"LaunchImage@3x.png","scale":"3x"}],"info":{"version":1,"author":"xcode"}}"#,
        )
        .unwrap();
        let mut placeholder = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([0, 0, 0, 0]),
        ))
        .write_to(&mut placeholder, image::ImageFormat::Png)
        .unwrap();
        for filename in [
            "LaunchImage.png",
            "LaunchImage@2x.png",
            "LaunchImage@3x.png",
        ] {
            fs::write(imageset.join(filename), placeholder.get_ref()).unwrap();
        }
    }

    fn write_launch_source(root: &Path) -> PathBuf {
        let source_path = root.join("launch-logo.png");
        let mut source_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            40,
            20,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut source_png, image::ImageFormat::Png)
        .unwrap();
        fs::write(&source_path, source_png.get_ref()).unwrap();
        source_path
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
        assert!(details.contains("keeps any existing icon override"));
        assert!(details.contains("compile SDK 31 or newer"));
        assert!(details.contains("iOS uses the light color for every appearance"));
        assert!(details.contains("Apple recommends a static launch screen that mirrors the first app screen and avoids text"));
        assert!(details.contains("Separate Android splash artwork"));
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
        assert!(plan.details().contains("Separate Android splash artwork"));
    }

    #[test]
    fn preview_reports_detected_and_unsupported_platform_folders() {
        let project = project();
        let root = project.path();
        for folder in ["web", "windows", "linux"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(
            root.join("web/index.html"),
            "<html><body>\n<script src=\"flutter_bootstrap.js\" async></script>\n</body></html>\n",
        )
        .unwrap();

        let details = preview_splash_plan(root, "#112233", "").unwrap().details();

        assert!(details.contains(
            "Detected platform folders: Android present, iOS present, Web present, Windows present, macOS absent, Linux present."
        ));
        assert!(details.contains(
            "Supported outputs are the standard Android template, standard iOS LaunchScreen, and Web index.html"
        ));
        assert!(details.contains(
            "Android product flavors and iOS schemes are not detected or generated."
        ));
    }

    #[test]
    fn web_only_splash_is_previewed_and_reversible_without_touching_bootstrap() {
        let project = web_project();
        let root = project.path();
        let index_path = root.join("web/index.html");
        let original = fs::read(&index_path).unwrap();

        let plan = preview_splash_plan(root, "#112233", "#445566").unwrap();
        let web_change = plan
            .files
            .iter()
            .find(|file| file.relative_path == Path::new("web/index.html"))
            .expect("Web index should be part of the preview");
        let proposed = String::from_utf8_lossy(&web_change.after);
        assert!(
            proposed.contains("<!-- Sparrow splash screen: managed web start -->")
        );
        assert!(
            proposed.contains("<!-- Sparrow splash screen: managed web end -->")
        );
        assert!(proposed.contains("flutter-first-frame"));
        assert!(proposed.contains("#112233"));
        assert!(proposed.contains("#445566"));
        assert!(proposed.contains("$FLUTTER_BASE_HREF"));
        assert_eq!(proposed.matches("flutter_bootstrap.js").count(), 1);
        assert!(
            plan.details()
                .contains("Web uses a managed HTML/CSS splash")
        );
        assert_eq!(fs::read(&index_path).unwrap(), original);

        plan.apply().unwrap();
        let applied = fs::read(&index_path).unwrap();
        let repeated = preview_splash_plan(root, "#112233", "#445566").unwrap();
        let repeated_index = repeated
            .files
            .iter()
            .find(|file| file.relative_path == Path::new("web/index.html"))
            .unwrap();
        assert_eq!(repeated_index.after, applied);

        revert_last_splash(root).unwrap();
        assert_eq!(fs::read(&index_path).unwrap(), original);
    }

    #[test]
    fn selected_android_splash_ignores_unchecked_templates_and_round_trips_settings()
    {
        let fixture = project();
        let root = fixture.path();
        let storyboard = root.join("ios/Runner/Base.lproj/LaunchScreen.storyboard");
        let index = root.join("web/index.html");
        fs::create_dir(root.join("web")).unwrap();
        fs::write(&storyboard, b"custom iOS launch screen").unwrap();
        fs::write(&index, b"custom Web start page").unwrap();

        let plan = preview_splash_plan_for_targets(
            root,
            "#112233",
            "#221133",
            false,
            None,
            &[SplashTarget::Android],
            WebSplashLayout::default(),
        )
        .unwrap();
        assert!(plan.files.iter().all(|file| {
            file.relative_path.starts_with("android")
                || file.relative_path == Path::new(SETTINGS)
        }));
        assert_eq!(plan.previews.len(), 2);
        assert!(load_splash_settings(root).unwrap().is_none());
        plan.apply().unwrap();
        assert_eq!(
            load_splash_settings(root).unwrap().unwrap().targets,
            Some(vec![SplashTarget::Android]),
        );
        revert_last_splash(root).unwrap();
        assert!(load_splash_settings(root).unwrap().is_none());
        assert_eq!(fs::read(&storyboard).unwrap(), b"custom iOS launch screen");
        assert_eq!(fs::read(&index).unwrap(), b"custom Web start page");
    }

    #[test]
    fn clearing_one_platform_keeps_other_managed_images_reversible() {
        let fixture = project();
        let root = fixture.path();
        let web = web_project();
        fs::create_dir(root.join("web")).unwrap();
        fs::copy(
            web.path().join("web/index.html"),
            root.join("web/index.html"),
        )
        .unwrap();
        add_ios_launch_image_set(root);
        let source = write_launch_source(root);
        let ios_image = root.join(IOS_LAUNCH_IMAGE_SET).join(IOS_LAUNCH_IMAGES[0].0);
        let web_image = root.join(WEB_SPLASH_IMAGE);
        let initial_ios_image = fs::read(&ios_image).unwrap();

        preview_splash_plan_for_targets(
            root,
            "#112233",
            "",
            false,
            Some(&source),
            &[SplashTarget::Ios, SplashTarget::Web],
            WebSplashLayout::default(),
        )
        .unwrap()
        .apply()
        .unwrap();
        let generated_ios_image = fs::read(&ios_image).unwrap();
        let generated_web_image = fs::read(&web_image).unwrap();
        assert_ne!(generated_ios_image, initial_ios_image);

        preview_splash_plan_for_targets(
            root,
            "#112233",
            "",
            false,
            None,
            &[SplashTarget::Web],
            WebSplashLayout::default(),
        )
        .unwrap()
        .apply()
        .unwrap();
        assert!(!web_image.exists());
        assert_eq!(fs::read(&ios_image).unwrap(), generated_ios_image);

        preview_splash_plan_for_targets(
            root,
            "#112233",
            "",
            false,
            None,
            &[SplashTarget::Ios],
            WebSplashLayout::default(),
        )
        .unwrap()
        .apply()
        .unwrap();
        assert!(!web_image.exists());
        let cleared = image::open(&ios_image).unwrap().to_rgba8();
        assert!(cleared.pixels().all(|pixel| pixel.0[3] == 0));
        revert_last_splash(root).unwrap();
        assert!(!web_image.exists());
        assert_eq!(fs::read(&ios_image).unwrap(), generated_ios_image);
        assert_eq!(generated_web_image, fs::read(source).unwrap());
    }

    #[test]
    fn web_artwork_scale_and_placement_match_the_preview_and_round_trip() {
        let web = web_project();
        let root = web.path();
        let original = fs::read(root.join("web/index.html")).unwrap();
        let source = root.join("logo.png");
        RgbaImage::from_pixel(320, 160, Rgba([255, 0, 0, 255]))
            .save(&source)
            .unwrap();
        let preview = |placement, scale_percent| {
            preview_splash_plan_for_targets(
                root,
                "#FFFFFF",
                "#000000",
                false,
                Some(&source),
                &[SplashTarget::Web],
                WebSplashLayout {
                    placement,
                    scale_percent,
                },
            )
            .unwrap()
        };
        let artwork_pixels = |plan: &SplashPlan| {
            let pixels = image::load_from_memory(&plan.previews[0].png)
                .unwrap()
                .to_rgba8();
            let red_pixels = pixels
                .enumerate_pixels()
                .filter(|(_, _, color)| color.0 == [255, 0, 0, 255])
                .collect::<Vec<_>>();
            let left = red_pixels.iter().map(|(x, _, _)| *x).min().unwrap();
            let right = red_pixels.iter().map(|(x, _, _)| *x).max().unwrap();
            let top = red_pixels.iter().map(|(_, y, _)| *y).min().unwrap();
            (right - left + 1, top)
        };
        let top = preview(WebSplashPlacement::Top, 100);
        let bottom = preview(WebSplashPlacement::Bottom, 50);
        let (top_width, top_y) = artwork_pixels(&top);
        let (bottom_width, bottom_y) = artwork_pixels(&bottom);
        assert_eq!((top_width, top_y), (45, 12));
        assert_eq!((bottom_width, bottom_y), (23, 110));
        let web_file = bottom
            .files
            .iter()
            .find(|file| file.relative_path == Path::new("web/index.html"))
            .unwrap();
        let output = std::str::from_utf8(&web_file.after).unwrap();
        assert!(output.contains("place-items:end center;box-sizing:border-box;padding-block:min(8vh,64px);"));
        assert!(output.contains(
            "display:block;width:min(160px,35vw,180px,55vh);height:auto;"
        ));
        assert!(
            output.contains("<script src=\"flutter_bootstrap.js\" async></script>")
        );
        assert_eq!(fs::read(root.join("web/index.html")).unwrap(), original);
        bottom.apply().unwrap();
        assert_eq!(
            fs::read(root.join("web/index.html")).unwrap(),
            web_file.after
        );
        assert_eq!(
            load_splash_settings(root).unwrap().unwrap().web_layout,
            WebSplashLayout {
                placement: WebSplashPlacement::Bottom,
                scale_percent: 50
            },
        );
        let repeated = preview(WebSplashPlacement::Bottom, 50);
        assert!(
            repeated
                .files
                .iter()
                .all(|file| file.before.as_ref() == Some(&file.after))
        );
        revert_last_splash(root).unwrap();
        assert_eq!(fs::read(root.join("web/index.html")).unwrap(), original);
        assert!(!root.join(WEB_SPLASH_IMAGE).exists());
        assert!(load_splash_settings(root).unwrap().is_none());
    }

    #[test]
    fn web_preview_refuses_missing_bootstrap_without_writing() {
        let project = web_project();
        let root = project.path();
        let index_path = root.join("web/index.html");
        let customized = fs::read_to_string(&index_path)
            .unwrap()
            .replace("flutter_bootstrap.js", "custom-loader.js");
        fs::write(&index_path, &customized).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(
            error.contains("exactly one Flutter flutter_bootstrap.js script tag")
        );
        assert_eq!(fs::read_to_string(index_path).unwrap(), customized);
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn web_preview_refuses_bootstrap_outside_body_without_writing() {
        let project = web_project();
        let root = project.path();
        let index_path = root.join("web/index.html");
        let customized = "<html><head><script src=\"flutter_bootstrap.js\"></script></head><body></body></html>";
        fs::write(&index_path, customized).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(error.contains("must be inside the standard body element"));
        assert_eq!(fs::read_to_string(index_path).unwrap(), customized);
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn web_preview_refuses_unmanaged_splash_ids_without_writing() {
        let project = web_project();
        let root = project.path();
        let index_path = root.join("web/index.html");
        let customized = fs::read_to_string(&index_path)
            .unwrap()
            .replace("<body>", "<body><div id=\"sparrow-splash\"></div>");
        fs::write(&index_path, &customized).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(error.contains("already uses a reserved Sparrow splash element ID"));
        assert_eq!(fs::read_to_string(index_path).unwrap(), customized);
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn web_splash_image_is_previewed_applied_and_reverted() {
        let project = web_project();
        let root = project.path();
        let source_project = tempfile::tempdir().unwrap();
        let source_path = write_launch_source(source_project.path());
        let index_path = root.join("web/index.html");
        let original_index = fs::read(&index_path).unwrap();
        let source_bytes = fs::read(&source_path).unwrap();

        let plan = preview_splash_plan_with_options(
            root,
            "#112233",
            "#445566",
            false,
            Some(&source_path),
        )
        .unwrap();
        let image_change = plan
            .files
            .iter()
            .find(|file| file.relative_path == Path::new(WEB_SPLASH_IMAGE))
            .expect("Web splash image should be part of the preview");
        assert_eq!(image_change.after, source_bytes);
        let index_change = plan
            .files
            .iter()
            .find(|file| file.relative_path == Path::new("web/index.html"))
            .unwrap();
        assert!(
            String::from_utf8_lossy(&index_change.after)
                .contains("src=\"sparrow_splash/splash.png\"")
        );
        assert_eq!(fs::read(&index_path).unwrap(), original_index);
        assert!(!root.join(WEB_SPLASH_IMAGE).exists());
        for (label, expected) in [
            ("Web light", [0x11, 0x22, 0x33, 255]),
            ("Web dark", [0x44, 0x55, 0x66, 255]),
        ] {
            let preview = plan
                .previews
                .iter()
                .find(|preview| preview.label == label)
                .unwrap();
            let pixels = image::load_from_memory(&preview.png).unwrap().into_rgba8();
            assert_eq!(pixels.dimensions(), preview.size);
            assert_eq!(pixels.get_pixel(0, 0).0, expected);
            assert!(pixels.pixels().any(|pixel| pixel.0 == [255, 0, 0, 255]));
        }
        assert!(
            plan.previews
                .iter()
                .all(|preview| preview.label.starts_with("Web"))
        );

        plan.apply().unwrap();
        assert_eq!(fs::read(root.join(WEB_SPLASH_IMAGE)).unwrap(), source_bytes);
        revert_last_splash(root).unwrap();

        assert_eq!(fs::read(index_path).unwrap(), original_index);
        assert!(!root.join(WEB_SPLASH_IMAGE).exists());
        assert!(!root.join("web/sparrow_splash").exists());
    }

    #[test]
    fn web_splash_clear_removes_managed_image_and_revert_restores_it() {
        let project = web_project();
        let root = project.path();
        let source_project = tempfile::tempdir().unwrap();
        let source_path = write_launch_source(source_project.path());
        let source_bytes = fs::read(&source_path).unwrap();

        preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap()
        .apply()
        .unwrap();
        let clear =
            preview_splash_plan_with_options(root, "#112233", "", false, None)
                .unwrap();
        let image_removal = clear
            .files
            .iter()
            .find(|file| file.relative_path == Path::new(WEB_SPLASH_IMAGE))
            .expect("Clearing should remove the managed Web image");
        assert!(image_removal.delete);

        clear.apply().unwrap();
        assert!(!root.join(WEB_SPLASH_IMAGE).exists());
        assert!(
            !fs::read_to_string(root.join("web/index.html"))
                .unwrap()
                .contains("sparrow_splash/splash.png")
        );
        revert_last_splash(root).unwrap();

        assert_eq!(fs::read(root.join(WEB_SPLASH_IMAGE)).unwrap(), source_bytes);
        assert!(
            fs::read_to_string(root.join("web/index.html"))
                .unwrap()
                .contains("sparrow_splash/splash.png")
        );
    }

    #[test]
    fn web_preview_refuses_unmanaged_splash_image_collision() {
        let project = web_project();
        let root = project.path();
        let source_project = tempfile::tempdir().unwrap();
        let source_path = write_launch_source(source_project.path());
        let target_path = root.join(WEB_SPLASH_IMAGE);
        fs::create_dir_all(target_path.parent().unwrap()).unwrap();
        fs::write(&target_path, b"user-owned image").unwrap();

        let error = preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap_err();

        assert!(error.contains("already exists and is not Sparrow-managed"));
        assert_eq!(fs::read(target_path).unwrap(), b"user-owned image");
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn missing_supported_targets_error_includes_detected_platforms() {
        let project = project();
        let root = project.path();
        fs::remove_dir_all(root.join("android")).unwrap();
        fs::remove_dir_all(root.join("ios")).unwrap();
        fs::create_dir_all(root.join("linux")).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(error.contains("Android, iOS, or Web platform folder is required"));
        assert!(error.contains("iOS absent"));
        assert!(error.contains("Web absent"));
        assert!(error.contains("Linux present"));
        assert!(error.contains("does not add missing platforms"));
    }

    #[test]
    fn ios_only_splash_applies_and_reverts_without_creating_android() {
        let project = project();
        let root = project.path();
        fs::remove_dir_all(root.join("android")).unwrap();
        let storyboard = root.join("ios/Runner/Base.lproj/LaunchScreen.storyboard");
        let original = fs::read(&storyboard).unwrap();
        let plan = preview_splash_plan_with_launcher_icon(
            root,
            "#112233",
            "irrelevant",
            true,
        )
        .unwrap();
        assert!(
            plan.files
                .iter()
                .all(|file| !file.relative_path.starts_with("android"))
        );
        assert!(!plan.details().contains("compile SDK 31"));
        assert_eq!(fs::read(&storyboard).unwrap(), original);
        plan.apply().unwrap();
        assert_ne!(fs::read(&storyboard).unwrap(), original);
        assert!(!root.join("android").exists());
        revert_last_splash(root).unwrap();
        assert_eq!(fs::read(&storyboard).unwrap(), original);
        assert!(!root.join("android").exists());
    }

    #[test]
    fn preview_refuses_deprecated_flutter_splash_metadata_without_writing() {
        let project = project();
        let root = project.path();
        let manifest = root.join("android/app/src/main/AndroidManifest.xml");
        let deprecated = concat!(
            "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">",
            "<application><activity>",
            "<meta-data android:name=\"io.flutter.embedding.android.SplashScreenDrawable\" ",
            "android:resource=\"@drawable/legacy_splash\" />",
            "</activity></application></manifest>\n",
        );
        fs::write(&manifest, deprecated).unwrap();

        let error = preview_splash_plan(root, "#112233", "").unwrap_err();

        assert!(error.contains("deprecated Flutter SplashScreenDrawable metadata"));
        assert!(error.contains("AndroidManifest.xml was left untouched"));
        assert_eq!(fs::read_to_string(manifest).unwrap(), deprecated);
        assert!(!root.join(".sparrow").exists());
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
    fn existing_android_12_themes_are_reviewed_and_reverted_without_losing_settings()
    {
        let project = project();
        let root = project.path();
        let res = root.join("android/app/src/main/res");
        let light_path = res.join("values-v31/styles.xml");
        let dark_path = res.join("values-night-v31/styles.xml");
        let light = concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n",
            "<resources>\r\n",
            "    <!-- Keep this comment and unrelated styles. -->\r\n",
            "    <style parent=\"@style/Custom\" name=\"LaunchTheme\">\r\n",
            "        <item name=\"android:windowSplashScreenAnimatedIcon\">@drawable/custom_icon</item>\r\n",
            "        <item name=\"android:windowSplashScreenBackground\">  @color/old  </item>\r\n",
            "        <item name=\"android:windowBackground\">@drawable/launch_background</item>\r\n",
            "    </style>\r\n",
            "    <style name=\"Unrelated\"/>\r\n",
            "</resources>\r\n",
        );
        let dark = "<resources>\n    <style name=\"LaunchTheme\" parent=\"@style/CustomDark\">\n        <!-- Keep dark overrides. -->\n    </style>\n</resources>\n";
        fs::create_dir_all(light_path.parent().unwrap()).unwrap();
        fs::create_dir_all(dark_path.parent().unwrap()).unwrap();
        fs::write(&light_path, light).unwrap();
        fs::write(&dark_path, dark).unwrap();

        let plan = preview_splash_plan(root, "#112233", "#445566").unwrap();
        assert!(plan.details().contains("--- current: android/"));
        assert!(plan.details().contains("@color/old"));
        assert_eq!(fs::read(&light_path).unwrap(), light.as_bytes());
        assert_eq!(fs::read(&dark_path).unwrap(), dark.as_bytes());

        plan.apply().unwrap();
        assert_eq!(
            fs::read(&light_path).unwrap(),
            light
                .replace("@color/old", "@color/sparrow_splash_background")
                .as_bytes(),
        );
        let item = "<item name=\"android:windowSplashScreenBackground\">@color/sparrow_splash_background</item>";
        assert_eq!(
            fs::read_to_string(&dark_path).unwrap(),
            dark.replace("    </style>", &format!("        {item}\n    </style>")),
        );
        revert_last_splash(root).unwrap();
        assert_eq!(fs::read(&light_path).unwrap(), light.as_bytes());
        assert_eq!(fs::read(&dark_path).unwrap(), dark.as_bytes());
    }

    #[test]
    fn existing_android_12_theme_rejects_ambiguous_background_items() {
        let xml = br#"<resources><style name="LaunchTheme">
            <item name="android:windowSplashScreenBackground">#123456</item>
            <item name="android:windowSplashScreenBackground">#654321</item>
        </style></resources>"#;
        assert!(update_api_31_styles(xml).unwrap_err().contains("twice"));
    }

    #[test]
    fn apply_and_revert_restore_the_android_template_byte_for_byte() {
        let project = project();
        let root = project.path();
        let manifest =
            fs::read(root.join("android/app/src/main/AndroidManifest.xml")).unwrap();
        let plan =
            preview_splash_plan_with_launcher_icon(root, "#112233", "#445566", true)
                .unwrap();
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
        assert!(
            load_splash_settings(root)
                .unwrap()
                .unwrap()
                .use_launcher_icon
        );
        assert_eq!(
            fs::read(root.join("android/app/src/main/AndroidManifest.xml")).unwrap(),
            manifest
        );

        revert_last_splash(root).unwrap();

        assert!(!has_revertible_splash(root));
        assert_eq!(
            fs::read(root.join("android/app/src/main/AndroidManifest.xml")).unwrap(),
            manifest
        );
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
    fn preview_adds_centered_project_launcher_icon_without_manifest_edits() {
        let project = project();
        let root = project.path();
        let manifest =
            fs::read(root.join("android/app/src/main/AndroidManifest.xml")).unwrap();

        let plan = preview_splash_plan_with_launcher_icon(root, "#112233", "", true)
            .unwrap();
        let drawables = plan
            .files
            .iter()
            .filter(|file| file.relative_path.ends_with("launch_background.xml"))
            .collect::<Vec<_>>();

        assert_eq!(drawables.len(), 4);
        for drawable in drawables {
            let proposed = String::from_utf8_lossy(&drawable.after);
            assert!(proposed.contains("@color/sparrow_splash_background"));
            if drawable
                .relative_path
                .starts_with("android/app/src/main/res/drawable-v31")
            {
                assert!(!proposed.contains(LAUNCHER_ICON_MARKER));
                assert!(!proposed.contains("@mipmap/ic_launcher"));
            } else {
                assert!(proposed.contains(LAUNCHER_ICON_MARKER));
                assert!(proposed.contains("android:gravity=\"center\""));
                assert!(
                    proposed.contains("android:src=\"@mipmap/ic_launcher\"")
                        || proposed
                            .contains("android:drawable=\"@mipmap/ic_launcher\"")
                );
                if drawable
                    .relative_path
                    .starts_with("android/app/src/main/res/drawable-v23")
                {
                    assert!(
                        proposed
                            .contains("android:drawable=\"@mipmap/ic_launcher\"")
                    );
                    assert!(!proposed.contains("<bitmap"));
                } else {
                    assert!(proposed.contains("<bitmap"));
                }
            }
        }
        assert!(plan.details().contains("APIs 21–22 use bitmap resources"));
        assert!(
            plan.details()
                .contains("API 31+ uses the system splash icon")
        );
        assert!(plan.files.iter().all(|file| {
            file.relative_path
                != Path::new("android/app/src/main/AndroidManifest.xml")
                && !String::from_utf8_lossy(&file.after)
                    .contains("SplashScreenDrawable")
        }));
        assert_eq!(
            fs::read(root.join("android/app/src/main/AndroidManifest.xml")).unwrap(),
            manifest
        );
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn disabling_launcher_icon_removes_only_the_sparrow_managed_layer() {
        let project = project();
        let root = project.path();
        preview_splash_plan_with_launcher_icon(root, "#112233", "", true)
            .unwrap()
            .apply()
            .unwrap();

        let plan = preview_splash_plan(root, "#112233", "").unwrap();
        for drawable in plan
            .files
            .iter()
            .filter(|file| file.relative_path.ends_with("launch_background.xml"))
        {
            let proposed = String::from_utf8_lossy(&drawable.after);
            assert!(!proposed.contains(LAUNCHER_ICON_MARKER));
            assert!(proposed.contains("@color/sparrow_splash_background"));
        }
        plan.apply().unwrap();

        let repeated = preview_splash_plan(root, "#112233", "").unwrap();
        assert!(repeated.files.iter().all(|file| {
            fs::read(root.join(&file.relative_path)).unwrap().as_slice()
                == file.after.as_slice()
        }));
    }

    #[test]
    fn launcher_icon_apply_refuses_a_manifest_changed_after_preview() {
        let project = project();
        let root = project.path();
        let plan = preview_splash_plan_with_launcher_icon(root, "#112233", "", true)
            .unwrap();
        fs::write(
            root.join("android/app/src/main/AndroidManifest.xml"),
            "<manifest><application android:icon=\"@mipmap/custom_icon\" /></manifest>\n",
        )
        .unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("manifest changed after preview"));
        assert!(!root.join(".sparrow/splash/last-backup.json").exists());
        assert!(
            !fs::read_to_string(
                root.join("android/app/src/main/res/drawable/launch_background.xml")
            )
            .unwrap()
            .contains(LAUNCHER_ICON_MARKER)
        );
    }

    #[test]
    fn launcher_icon_option_rejects_nonstandard_manifest_without_writing() {
        let project = project();
        let root = project.path();
        let manifest = root.join("android/app/src/main/AndroidManifest.xml");
        let customized = "<manifest><application android:icon=\"@mipmap/custom_icon\" /></manifest>\n";
        fs::write(&manifest, customized).unwrap();

        let error =
            preview_splash_plan_with_launcher_icon(root, "#112233", "", true)
                .unwrap_err();

        assert!(error.contains("standard android:icon=\"@mipmap/ic_launcher\""));
        assert_eq!(fs::read_to_string(manifest).unwrap(), customized);
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn launcher_icon_option_defaults_off_for_older_saved_settings() {
        let project = project();
        let root = project.path();
        let settings_path = root.join(SETTINGS);
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        fs::write(
            &settings_path,
            r##"{"version":1,"light_background":"#112233","dark_background":""}"##,
        )
        .unwrap();

        let settings = load_splash_settings(root).unwrap().unwrap();

        assert!(!settings.use_launcher_icon);
        assert!(settings.ios_image_path.is_none());
        assert_eq!(settings.web_layout, WebSplashLayout::default());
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

    #[test]
    fn preview_generates_centered_ios_launch_images_at_template_scale_sizes() {
        let project = project();
        let root = project.path();
        add_ios_launch_image_set(root);
        let source_path = write_launch_source(root);
        let settings_path = root.join(SETTINGS);
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        let settings = serde_json::json!({
            "version": 1,
            "light_background": "#112233",
            "dark_background": "",
            "use_launcher_icon": false,
            "ios_image_path": source_path,
        });
        let settings_bytes = serde_json::to_vec_pretty(&settings).unwrap();
        fs::write(&settings_path, &settings_bytes).unwrap();
        let contents_path = root
            .join("ios/Runner/Assets.xcassets/LaunchImage.imageset/Contents.json");
        let original_contents = fs::read(&contents_path).unwrap();

        let plan = preview_splash_plan(root, "#112233", "").unwrap();

        for (filename, width, height) in [
            ("LaunchImage.png", 168, 185),
            ("LaunchImage@2x.png", 336, 370),
            ("LaunchImage@3x.png", 504, 555),
        ] {
            let relative =
                Path::new("ios/Runner/Assets.xcassets/LaunchImage.imageset")
                    .join(filename);
            let file = plan
                .files
                .iter()
                .find(|file| file.relative_path == relative)
                .unwrap_or_else(|| panic!("missing planned image {filename}"));
            let image = image::load_from_memory(&file.after).unwrap().to_rgba8();
            assert_eq!(image.dimensions(), (width, height));
            assert_eq!(image.get_pixel(0, 0).0[3], 0);
            assert_eq!(image.get_pixel(width / 2, height / 2).0, [255, 0, 0, 255]);
        }
        let storyboard = plan.files.iter().find(|file| {
            file.relative_path
                == Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard")
        });
        let storyboard = String::from_utf8_lossy(&storyboard.unwrap().after);
        assert!(storyboard.contains("contentMode=\"scaleAspectFit\""));
        assert!(storyboard.contains(
            "<!-- Sparrow splash screen: managed iOS image content mode -->"
        ));
        assert!(plan.details().contains("will be upscaled"));
        let preview = plan
            .previews
            .iter()
            .find(|preview| preview.label == "iOS light")
            .unwrap();
        let preview = image::load_from_memory(&preview.png).unwrap().into_rgba8();
        assert_eq!(preview.get_pixel(0, 0).0, [0x11, 0x22, 0x33, 255]);
        assert_eq!(
            preview
                .get_pixel(preview.width() / 2, preview.height() / 2)
                .0,
            [255, 0, 0, 255]
        );
        assert!(!plan.files.iter().any(|file| {
            file.relative_path
                .ends_with("LaunchImage.imageset/Contents.json")
        }));
        assert_eq!(fs::read(contents_path).unwrap(), original_contents);
        assert_eq!(fs::read(settings_path).unwrap(), settings_bytes);
    }

    #[test]
    fn ios_launch_image_apply_and_revert_restore_every_file_byte_for_byte() {
        let project = project();
        let root = project.path();
        add_ios_launch_image_set(root);
        let source_path = write_launch_source(root);
        let storyboard_path =
            root.join("ios/Runner/Base.lproj/LaunchScreen.storyboard");
        let original_storyboard = fs::read(&storyboard_path).unwrap();
        let image_paths = IOS_LAUNCH_IMAGES
            .map(|(filename, _, _)| Path::new(IOS_LAUNCH_IMAGE_SET).join(filename));
        let original_images = image_paths
            .iter()
            .map(|path| fs::read(root.join(path)).unwrap())
            .collect::<Vec<_>>();

        preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap()
        .apply()
        .unwrap();
        assert!(
            String::from_utf8_lossy(&fs::read(&storyboard_path).unwrap())
                .contains("contentMode=\"scaleAspectFit\"")
        );

        revert_last_splash(root).unwrap();

        assert_eq!(fs::read(&storyboard_path).unwrap(), original_storyboard);
        for (path, original) in image_paths.iter().zip(original_images) {
            assert_eq!(fs::read(root.join(path)).unwrap(), original);
        }
        assert!(!root.join(SETTINGS).exists());
    }

    #[test]
    fn clearing_managed_ios_launch_image_restores_transparent_slots_and_mode() {
        let project = project();
        let root = project.path();
        add_ios_launch_image_set(root);
        let source_path = write_launch_source(root);
        preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap()
        .apply()
        .unwrap();

        let clear =
            preview_splash_plan_with_options(root, "#112233", "", false, None)
                .unwrap();
        let clear_images = clear
            .files
            .iter()
            .filter(|file| {
                file.relative_path.starts_with(IOS_LAUNCH_IMAGE_SET)
                    && file
                        .relative_path
                        .extension()
                        .is_some_and(|ext| ext == "png")
            })
            .collect::<Vec<_>>();
        assert_eq!(clear_images.len(), IOS_LAUNCH_IMAGES.len());
        for file in clear_images {
            let image = image::load_from_memory(&file.after).unwrap().to_rgba8();
            assert!(image.pixels().all(|pixel| pixel.0[3] == 0));
        }
        let storyboard = clear.files.iter().find(|file| {
            file.relative_path
                == Path::new("ios/Runner/Base.lproj/LaunchScreen.storyboard")
        });
        let storyboard = String::from_utf8_lossy(&storyboard.unwrap().after);
        assert!(storyboard.contains("contentMode=\"center\""));
        assert!(!storyboard.contains(IOS_IMAGE_MARKER));
        clear.apply().unwrap();

        let settings = load_splash_settings(root).unwrap().unwrap();
        assert!(settings.ios_image_path.is_none());
        assert!(settings.ios_image_managed);

        let replacement = preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        );
        assert!(replacement.is_ok());
    }

    #[test]
    fn ios_launch_image_refuses_custom_existing_assets_without_writing() {
        let project = project();
        let root = project.path();
        add_ios_launch_image_set(root);
        let source_path = write_launch_source(root);
        let custom_image_path =
            root.join(IOS_LAUNCH_IMAGE_SET).join("LaunchImage.png");
        let mut custom_png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut custom_png, image::ImageFormat::Png)
        .unwrap();
        fs::write(&custom_image_path, custom_png.get_ref()).unwrap();
        let original = fs::read(&custom_image_path).unwrap();

        let error = preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap_err();

        assert!(error.contains("already contains custom artwork"));
        assert_eq!(fs::read(custom_image_path).unwrap(), original);
        assert!(!root.join(".sparrow").exists());
    }

    #[test]
    fn ios_launch_preview_refuses_a_catalog_changed_before_apply() {
        let project = project();
        let root = project.path();
        add_ios_launch_image_set(root);
        let source_path = write_launch_source(root);
        let plan = preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap();
        let catalog_path = root.join(IOS_LAUNCH_IMAGE_SET).join("Contents.json");
        fs::write(&catalog_path, "{}\n").unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("catalog changed after preview"));
        assert!(!root.join(METADATA).exists());
    }

    #[test]
    fn ios_launch_preview_refuses_source_changes_before_apply() {
        let project = project();
        let root = project.path();
        add_ios_launch_image_set(root);
        let source_path = write_launch_source(root);
        let plan = preview_splash_plan_with_options(
            root,
            "#112233",
            "",
            false,
            Some(&source_path),
        )
        .unwrap();
        fs::write(&source_path, b"changed after preview").unwrap();

        let error = plan.apply().unwrap_err();

        assert!(
            error.contains("could not decode")
                || error.contains("changed after preview")
        );
        assert!(!root.join(METADATA).exists());
    }
}
