//! Flutter Android, Windows, Apple, Web and Linux icon generation with reversible project changes.

use super::project_changes::{
    BackupEntry, GeneratedFileDrift, ProjectChangeRestore, ProjectFileChange,
    apply_project_changes, preview_generated_file_drift,
    revert_project_changes, text_diff,
};
use image::{
    ImageFormat, Rgba, RgbaImage,
    imageops::{self, FilterType},
    io::{Limits, Reader},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Cursor,
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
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
const ANDROID_BACKGROUND_FILENAME: &str = "ic_launcher_background.png";
const MONOCHROME_FILENAME: &str = "ic_launcher_monochrome.png";
const ADAPTIVE_DIRECTORY: &str = "android/app/src/main/res/mipmap-anydpi-v26";
const WEB_MASKABLE_192_PATH: &str = "web/icons/Icon-maskable-192.png";
const WEB_OUTPUTS: [(&str, u32, bool); 5] = [
    ("web/icons/Icon-192.png", 192, false),
    ("web/icons/Icon-512.png", 512, false),
    (WEB_MASKABLE_192_PATH, 192, true),
    ("web/icons/Icon-maskable-512.png", 512, true),
    ("web/favicon.png", 16, false),
];
const WEB_ICON_DIRECTORY: &str = "web/icons";
const WEB_MASKABLE_CONTENT_PERCENT: u32 = 56;
const WINDOWS_ICON_PATH: &str = "windows/runner/resources/app_icon.ico";
const WINDOWS_ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
const LINUX_ICON_SIZES: [u32; 2] = [48, 256];
const LINUX_ICON_DIRECTORIES: [&str; 6] = [
    "linux/icons",
    "linux/icons/hicolor",
    "linux/icons/hicolor/48x48",
    "linux/icons/hicolor/48x48/apps",
    "linux/icons/hicolor/256x256",
    "linux/icons/hicolor/256x256/apps",
];
const IOS_APPICON_SET: &str = "ios/Runner/Assets.xcassets/AppIcon.appiconset";
const MACOS_APPICON_SET: &str = "macos/Runner/Assets.xcassets/AppIcon.appiconset";
const IOS_ICON_FILES: [&str; 15] = [
    "Icon-App-20x20@2x.png",
    "Icon-App-20x20@3x.png",
    "Icon-App-29x29@1x.png",
    "Icon-App-29x29@2x.png",
    "Icon-App-29x29@3x.png",
    "Icon-App-40x40@2x.png",
    "Icon-App-40x40@3x.png",
    "Icon-App-60x60@2x.png",
    "Icon-App-60x60@3x.png",
    "Icon-App-20x20@1x.png",
    "Icon-App-40x40@1x.png",
    "Icon-App-76x76@1x.png",
    "Icon-App-76x76@2x.png",
    "Icon-App-83.5x83.5@2x.png",
    "Icon-App-1024x1024@1x.png",
];
const MACOS_ICON_FILES: [&str; 7] = [
    "app_icon_16.png",
    "app_icon_32.png",
    "app_icon_64.png",
    "app_icon_128.png",
    "app_icon_256.png",
    "app_icon_512.png",
    "app_icon_1024.png",
];
const BACKUP_METADATA: &str = ".sparrow/launcher-icons/last-backup.json";
const BACKUP_DIRECTORY: &str = ".sparrow/launcher-icons/backups";
static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LauncherTarget {
    Android,
    Ios,
    Macos,
    Web,
    Windows,
    Linux,
}

impl LauncherTarget {
    pub(super) const ALL: [Self; 6] = [
        Self::Android,
        Self::Ios,
        Self::Macos,
        Self::Web,
        Self::Windows,
        Self::Linux,
    ];

    fn directory(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Macos => "macos",
            Self::Web => "web",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Android => "Android",
            Self::Ios => "iOS",
            Self::Macos => "macOS",
            Self::Web => "Web",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }

    pub(super) fn present(self, root: &Path) -> bool {
        std::fs::symlink_metadata(root.join(self.directory()))
            .is_ok_and(|metadata| metadata.is_dir())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) enum AndroidMonochrome<'a> {
    #[default]
    Off,
    Derived,
    Custom(&'a Path),
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AndroidAdaptiveOptions<'a> {
    pub(super) foreground: Option<&'a Path>,
    pub(super) background: Option<&'a Path>,
    pub(super) background_color: &'a str,
    pub(super) monochrome: AndroidMonochrome<'a>,
}

struct AndroidIconLayers<'a> {
    foreground: &'a RgbaImage,
    background_image: Option<&'a RgbaImage>,
    background_color: [u8; 3],
    monochrome: Option<&'a RgbaImage>,
}

impl AndroidIconLayers<'_> {
    fn needs_background_resource(&self) -> bool {
        self.background_image.is_some() || self.background_color != [255; 3]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LinuxIconTarget {
    application_id: String,
    desktop_executable: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) struct LauncherIconPlan {
    root: PathBuf,
    backup_id: String,
    files: Vec<PlannedFile>,
    warnings: Vec<String>,
    drift: Vec<GeneratedFileDrift>,
    android_outputs: bool,
    android_monochrome: bool,
    android_background: bool,
    windows_outputs: bool,
    linux_target: Option<LinuxIconTarget>,
    ios_catalog: Option<AppleCatalogSnapshot>,
    macos_catalog: Option<AppleCatalogSnapshot>,
    web_background: Option<[u8; 3]>,
    pub(super) mask_previews: Vec<LauncherMaskPreview>,
    pub(super) context_previews: Vec<LauncherContextPreview>,
}

#[derive(Clone, Debug)]
pub(super) struct LauncherMaskPreview {
    pub(super) target: &'static str,
    pub(super) samples: Vec<(&'static str, Arc<[u8]>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LauncherContext {
    HomeScreen,
    Desktop,
    BrowserTab,
}

#[derive(Clone, Debug)]
pub(super) struct LauncherContextPreview {
    pub(super) title: &'static str,
    pub(super) context: LauncherContext,
    pub(super) artwork: Arc<[u8]>,
}

#[derive(Clone, Debug)]
struct PlannedFile {
    relative_path: PathBuf,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
    size: Option<u32>,
}

#[derive(Clone, Debug)]
struct AppleCatalogSnapshot {
    contents: Vec<u8>,
    project_settings: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BackupMetadata {
    version: u32,
    backup_id: String,
    reverted: bool,
    files: Vec<BackupEntry>,
    #[serde(default)]
    created_directories: Vec<String>,
    #[serde(default)]
    android_outputs: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    android_monochrome: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    android_background: bool,
    #[serde(default)]
    ios_outputs: bool,
    #[serde(default)]
    macos_outputs: bool,
    #[serde(default)]
    web_outputs: bool,
    #[serde(default)]
    windows_outputs: bool,
    #[serde(default)]
    linux_application_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    linux_desktop_entry: bool,
}

#[cfg(test)]
fn preview_android_icon_plan(
    root: &Path,
    source: &Path,
) -> Result<LauncherIconPlan, String> {
    preview_launcher_icon_plan(root, source, true)
}

#[cfg(test)]
fn preview_launcher_icon_plan(
    root: &Path,
    source: &Path,
    remove_ios_alpha: bool,
) -> Result<LauncherIconPlan, String> {
    preview_launcher_icon_plan_for_targets(
        root,
        source,
        remove_ios_alpha,
        &LauncherTarget::ALL,
        AndroidAdaptiveOptions::default(),
    )
}

pub(super) fn preview_launcher_icon_plan_for_targets(
    root: &Path,
    source: &Path,
    remove_ios_alpha: bool,
    targets: &[LauncherTarget],
    adaptive: AndroidAdaptiveOptions<'_>,
) -> Result<LauncherIconPlan, String> {
    if targets.is_empty() {
        return Err("Select at least one launcher icon target.".into());
    }
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;

    let source = decode_icon_png(source)?;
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

    let android_outputs = targets.contains(&LauncherTarget::Android)
        && android_icon_target_available(&root, &mut warnings);
    let windows_output = targets
        .contains(&LauncherTarget::Windows)
        .then(|| windows_icon_target_available(&root, &mut warnings))
        .flatten();
    if windows_output.is_some() {
        warnings.push(
            "The standard Windows Runner.rc references app_icon.ico; a multi-resolution ICO will be generated without changing Runner.rc.".into(),
        );
    }
    let linux_target = targets
        .contains(&LauncherTarget::Linux)
        .then(|| linux_icon_target_available(&root, &mut warnings))
        .flatten();

    let (ios_catalog, ios_files) = if targets.contains(&LauncherTarget::Ios) {
        apple_icon_outputs(&root, "ios", &source, remove_ios_alpha, &mut warnings)?
    } else {
        (None, Vec::new())
    };
    let (macos_catalog, macos_files) = if targets.contains(&LauncherTarget::Macos) {
        apple_icon_outputs(&root, "macos", &source, false, &mut warnings)?
    } else {
        (None, Vec::new())
    };

    let web_background = targets
        .contains(&LauncherTarget::Web)
        .then(|| web_icon_background(&root, &mut warnings))
        .flatten();
    if let Some([red, green, blue]) = web_background {
        warnings.push(format!(
            "Web maskable icons use the manifest background #{red:02X}{green:02X}{blue:02X} and a conservative 56% square safe inset."
        ));
    }
    let mut files = Vec::new();
    let mut android_monochrome = false;
    let mut android_background = false;
    if android_outputs {
        let foreground = adaptive.foreground.map(decode_icon_png).transpose()?;
        let foreground = foreground.as_ref().unwrap_or(&source);
        if adaptive.foreground.is_some()
            && foreground.pixels().all(|pixel| pixel[3] == 0)
        {
            return Err("The adaptive foreground is fully transparent. Choose visible artwork.".into());
        }
        let background_image =
            adaptive.background.map(decode_icon_png).transpose()?;
        let background_color = match adaptive.background_color.trim() {
            "" => [255; 3],
            color => parse_opaque_hex_color(color).ok_or_else(|| {
                "Enter the Android background color as #RRGGBB, or clear it for white.".to_string()
            })?,
        };
        let custom_monochrome = match adaptive.monochrome {
            AndroidMonochrome::Custom(path) => Some(decode_icon_png(path)?),
            _ => None,
        };
        let monochrome = match adaptive.monochrome {
            AndroidMonochrome::Derived => Some(foreground),
            _ => custom_monochrome.as_ref(),
        };
        if let Some(image) = monochrome {
            if image.pixels().all(|pixel| pixel[3] == 0) {
                return Err("The monochrome image is fully transparent. Choose a visible silhouette.".into());
            }
            if image.pixels().all(|pixel| pixel[3] == 255) {
                warnings.push("The monochrome source is opaque. The themed icon will have a solid silhouette. Use a PNG with a transparent background to preserve the symbol.".into());
            }
        }
        let layers = AndroidIconLayers {
            foreground,
            background_image: background_image.as_ref(),
            background_color,
            monochrome,
        };
        android_monochrome = layers.monochrome.is_some();
        android_background = layers.needs_background_resource();
        if adaptive.foreground.is_none() && !android_background {
            warnings.push("The adaptive icon uses this PNG as a derived 66dp-safe-zone foreground over white.".into());
        }
        if let Some(background) = layers.background_image
            && background.width() != background.height()
        {
            warnings.push("The adaptive background is not square. Sparrow centers the image over the chosen solid color without cropping.".into());
        }
        files.extend(android_icon_files(&root, &source, &layers)?);
    }
    if let Some(relative_path) = windows_output.as_ref() {
        let target = safe_project_path(&root, relative_path)?;
        let before = read_regular_file_or_missing(&target)?;
        files.push(PlannedFile {
            relative_path: relative_path.clone(),
            before,
            after: windows_icon_file(&source)?,
            size: None,
        });
    }
    if let Some(target) = &linux_target {
        files.extend(linux_icon_files(&root, target, &source)?);
    }
    files.extend(ios_files);
    files.extend(macos_files);

    if let Some(background) = web_background {
        // The manifest safe zone is a centered circle 80% of the icon width. A square
        // whose side is 56% has a diagonal below that diameter, keeping every corner
        // of a square source inside the guaranteed circle (80% / sqrt(2) ≈ 56.57%).
        for (path, size, maskable) in WEB_OUTPUTS {
            let relative_path = PathBuf::from(path);
            let target = safe_project_path(&root, &relative_path)?;
            let before = read_regular_file_or_missing(&target)?;
            let pixels = if maskable {
                let content_size = size * WEB_MASKABLE_CONTENT_PERCENT / 100;
                render_contained_on_background(
                    &source,
                    size,
                    content_size,
                    Rgba([background[0], background[1], background[2], 255]),
                )
            } else {
                render_square(&source, size)
            };
            let mut bytes = Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(pixels)
                .write_to(&mut bytes, ImageFormat::Png)
                .map_err(|error| {
                    format!("Could not encode the {size}×{size} Web icon: {error}")
                })?;
            files.push(PlannedFile {
                relative_path,
                before,
                after: bytes.into_inner(),
                size: Some(size),
            });
        }
    }

    if files.is_empty() {
        return Err(if warnings.is_empty() {
            "No supported Android, Windows, iOS, macOS, Flutter Web or standard Linux icon target was found in this project.".into()
        } else {
            format!(
                "No supported launcher icon targets were found. {}",
                warnings.join(" ")
            )
        });
    }

    let transaction_files = files
        .iter()
        .map(|file| ProjectFileChange {
            relative_path: file.relative_path.clone(),
            before: file.before.clone(),
            after: file.after.clone(),
            delete: false,
        })
        .collect::<Vec<_>>();
    let drift = preview_generated_file_drift(
        &root,
        Path::new(BACKUP_METADATA),
        &transaction_files,
    )?;

    let mask_previews = preview_masks(&files, &source)?;
    let context_previews = preview_contexts(
        &files,
        &mask_previews,
        linux_target
            .as_ref()
            .map(|target| target.application_id.as_str()),
    )?;
    Ok(LauncherIconPlan {
        root,
        backup_id: new_backup_id(),
        files,
        warnings,
        drift,
        android_outputs,
        android_monochrome,
        android_background,
        windows_outputs: windows_output.is_some(),
        linux_target,
        ios_catalog,
        macos_catalog,
        web_background,
        mask_previews,
        context_previews,
    })
}

fn decode_icon_png(source: &Path) -> Result<RgbaImage, String> {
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
    reader
        .decode()
        .map(|image| image.into_rgba8())
        .map_err(|error| format!("Could not decode the launcher icon PNG: {error}"))
}

fn preview_masks(
    files: &[PlannedFile],
    source: &RgbaImage,
) -> Result<Vec<LauncherMaskPreview>, String> {
    let mut previews = Vec::new();
    if let Some(foreground) = files.iter().find(|file| {
        file.relative_path
            .ends_with("mipmap-xxxhdpi/ic_launcher_foreground.png")
    }) {
        previews.push(adaptive_mask_samples(
            "Android adaptive",
            foreground,
            Rgba([255; 4]),
            files.iter().find(|file| {
                file.relative_path.ends_with(
                    Path::new("mipmap-xxxhdpi").join(ANDROID_BACKGROUND_FILENAME),
                )
            }),
            None,
        )?);
        if let Some(monochrome) = files.iter().find(|file| {
            file.relative_path
                .ends_with(Path::new("mipmap-xxxhdpi").join(MONOCHROME_FILENAME))
        }) {
            previews.push(adaptive_mask_samples(
                "Android themed (sample colors)",
                monochrome,
                Rgba([218, 229, 255, 255]),
                None,
                Some([37, 62, 100]),
            )?);
        }
    }
    if let Some(web) = files
        .iter()
        .find(|file| file.relative_path == Path::new(WEB_MASKABLE_192_PATH))
    {
        let pixels = image::load_from_memory(&web.after)
            .map_err(|err| err.to_string())?
            .into_rgba8();
        previews.push(mask_samples("Web maskable", &pixels)?);
    }
    if previews.is_empty() {
        previews.push(mask_samples("Source artwork", &render_square(source, 64))?);
    }
    Ok(previews)
}

fn adaptive_mask_samples(
    label: &'static str,
    layer: &PlannedFile,
    background_color: Rgba<u8>,
    background: Option<&PlannedFile>,
    tint: Option<[u8; 3]>,
) -> Result<LauncherMaskPreview, String> {
    let layer = image::load_from_memory(&layer.after)
        .map_err(|err| err.to_string())?
        .into_rgba8();
    // Android reserves 18dp on each side of the 108dp layer.
    let margin = layer.width() / 6;
    let viewport = layer.width() - 2 * margin;
    let mut layer =
        imageops::crop_imm(&layer, margin, margin, viewport, viewport).to_image();
    if let Some([red, green, blue]) = tint {
        for pixel in layer.pixels_mut() {
            *pixel = Rgba([red, green, blue, pixel[3]]);
        }
    }
    let mut composite = match background {
        Some(file) => {
            let background = image::load_from_memory(&file.after)
                .map_err(|error| error.to_string())?
                .into_rgba8();
            imageops::crop_imm(&background, margin, margin, viewport, viewport)
                .to_image()
        }
        None => RgbaImage::from_pixel(viewport, viewport, background_color),
    };
    imageops::overlay(&mut composite, &layer, 0, 0);
    mask_samples(label, &composite)
}

fn preview_contexts(
    files: &[PlannedFile],
    masks: &[LauncherMaskPreview],
    linux_application_id: Option<&str>,
) -> Result<Vec<LauncherContextPreview>, String> {
    let mut previews = Vec::new();
    for (title, target) in [
        ("Android Home Screen", "Android adaptive"),
        (
            "Android Home Screen · Themed",
            "Android themed (sample colors)",
        ),
        ("Web shortcut", "Web maskable"),
    ] {
        if let Some((_, artwork)) = masks
            .iter()
            .find(|preview| preview.target == target)
            .and_then(|preview| {
                preview.samples.iter().find(|(shape, _)| *shape == "Circle")
            })
        {
            previews.push(LauncherContextPreview {
                title,
                context: LauncherContext::HomeScreen,
                artwork: Arc::clone(artwork),
            });
        }
    }
    let mut append_output = |title, context, path: &Path| -> Result<(), String> {
        if let Some(file) = files.iter().find(|file| file.relative_path == path) {
            let pixels = image::load_from_memory(&file.after)
                .map_err(|error| {
                    format!("Could not read the {title} icon for preview: {error}")
                })?
                .into_rgba8();
            let artwork = if context == LauncherContext::HomeScreen {
                mask_sample(
                    &imageops::resize(&pixels, 64, 64, FilterType::Lanczos3),
                    rounded_mask,
                )?
            } else {
                let pixels = if context == LauncherContext::BrowserTab {
                    pixels
                } else {
                    imageops::resize(&pixels, 64, 64, FilterType::Lanczos3)
                };
                preview_png(pixels)?
            };
            previews.push(LauncherContextPreview {
                title,
                context,
                artwork,
            });
        }
        Ok(())
    };
    append_output(
        "iOS Home Screen",
        LauncherContext::HomeScreen,
        &Path::new(IOS_APPICON_SET).join("Icon-App-1024x1024@1x.png"),
    )?;
    append_output(
        "macOS launcher",
        LauncherContext::Desktop,
        &Path::new(MACOS_APPICON_SET).join("app_icon_128.png"),
    )?;
    append_output(
        "Windows launcher",
        LauncherContext::Desktop,
        Path::new(WINDOWS_ICON_PATH),
    )?;
    if let Some(application_id) = linux_application_id {
        append_output(
            "Linux launcher",
            LauncherContext::Desktop,
            &Path::new("linux/icons/hicolor/48x48/apps")
                .join(format!("{application_id}.png")),
        )?;
    }
    append_output(
        "Browser tab",
        LauncherContext::BrowserTab,
        Path::new("web/favicon.png"),
    )?;
    Ok(previews)
}

fn rounded_mask(x: f64, y: f64) -> bool {
    (x - 0.6).max(0.0).hypot((y - 0.6).max(0.0)) <= 0.4
}

fn mask_samples(
    target: &'static str,
    source: &RgbaImage,
) -> Result<LauncherMaskPreview, String> {
    let image = imageops::resize(source, 64, 64, FilterType::Lanczos3);
    type Mask = fn(f64, f64) -> bool;
    let masks: [(&str, Mask); 4] = [
        ("Square", |_, _| true),
        ("Rounded", rounded_mask),
        ("Squircle", |x, y| x.powi(4) + y.powi(4) <= 1.0),
        ("Circle", |x, y| x.hypot(y) <= 1.0),
    ];
    let samples = masks
        .into_iter()
        .map(|(label, contains)| Ok((label, mask_sample(&image, contains)?)))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(LauncherMaskPreview { target, samples })
}

fn mask_sample(
    image: &RgbaImage,
    contains: fn(f64, f64) -> bool,
) -> Result<Arc<[u8]>, String> {
    let size = image.width();
    let pixels = RgbaImage::from_fn(size, size, |x, y| {
        let mut pixel = *image.get_pixel(x, y);
        let mut coverage = 0;
        for dy in [0.25, 0.75] {
            for dx in [0.25, 0.75] {
                let x = (2.0 * (f64::from(x) + dx) / f64::from(size) - 1.0).abs();
                let y = (2.0 * (f64::from(y) + dy) / f64::from(size) - 1.0).abs();
                coverage += u16::from(contains(x, y));
            }
        }
        pixel[3] = (u16::from(pixel[3]) * coverage / 4) as u8;
        pixel
    });
    preview_png(pixels)
}

fn preview_png(pixels: RgbaImage) -> Result<Arc<[u8]>, String> {
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error| {
            format!("Could not encode the launcher preview: {error}")
        })?;
    Ok(Arc::from(png.into_inner()))
}

impl LauncherIconPlan {
    pub(super) fn details(&self) -> String {
        let mut lines = self
            .files
            .iter()
            .map(|file| {
                let kind = match file
                    .relative_path
                    .extension()
                    .and_then(|ext| ext.to_str())
                {
                    Some("ico") => "multi-resolution ICO (16–256 px)".into(),
                    Some("xml") => "adaptive icon XML".into(),
                    Some("desktop") => "desktop launcher".into(),
                    _ => file
                        .size
                        .map(|size| format!("{size}×{size} PNG"))
                        .unwrap_or_else(|| "generated file".into()),
                };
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
        if let Some(desktop) = self.files.iter().find(|file| {
            file.relative_path
                .extension()
                .is_some_and(|extension| extension == "desktop")
        }) {
            let current = desktop
                .before
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let proposed = String::from_utf8_lossy(&desktop.after);
            lines.push(text_diff(
                &desktop.relative_path.to_string_lossy(),
                &current,
                &proposed,
            ));
        }
        lines.extend(self.drift.iter().map(|drift| {
            format!(
                "Warning: {} changed since Sparrow generated it.\n{}",
                drift.relative_path.display(),
                drift.diff
            )
        }));
        lines.extend(
            self.warnings
                .iter()
                .map(|warning| format!("Warning: {warning}")),
        );
        lines.join("\n")
    }

    pub(super) fn apply(&self) -> Result<(), String> {
        if self.android_outputs {
            validate_android_project(&self.root)?;
        }
        if self.windows_outputs {
            validate_windows_project(&self.root)?;
        }
        if let Some(target) = &self.linux_target {
            validate_linux_project(&self.root, target)?;
        }
        if let Some(snapshot) = &self.ios_catalog {
            validate_apple_catalog_snapshot(&self.root, "ios", snapshot)?;
        }
        if let Some(snapshot) = &self.macos_catalog {
            validate_apple_catalog_snapshot(&self.root, "macos", snapshot)?;
        }
        if self.web_background.is_some() {
            let mut warnings = Vec::new();
            if web_icon_background(&self.root, &mut warnings) != self.web_background
            {
                return Err(
                    "Flutter Web icon references or background changed after the preview. Preview the icon changes again before applying.".into(),
                );
            }
        }
        for file in &self.files {
            let target = safe_project_path(&self.root, &file.relative_path)?;
            if read_regular_file_or_missing(&target)? != file.before {
                return Err(format!(
                    "{} changed after the preview. Preview the icon changes again before applying.",
                    file.relative_path.display()
                ));
            }
        }

        let files = self
            .files
            .iter()
            .map(|file| ProjectFileChange {
                relative_path: file.relative_path.clone(),
                before: file.before.clone(),
                after: file.after.clone(),
                delete: false,
            })
            .collect::<Vec<_>>();
        apply_project_changes(
            &self.root,
            Path::new(BACKUP_METADATA),
            Path::new(BACKUP_DIRECTORY),
            &self.backup_id,
            &files,
            "icon",
            |files, created_directories| {
                let linux_desktop_entry = self
                    .linux_target
                    .as_ref()
                    .is_some_and(|target| target.desktop_executable.is_some());
                let metadata = BackupMetadata {
                    version: if linux_desktop_entry {
                        9
                    } else if self.android_background {
                        8
                    } else if self.android_monochrome {
                        7
                    } else {
                        6
                    },
                    backup_id: self.backup_id.clone(),
                    reverted: false,
                    files,
                    created_directories,
                    android_outputs: self.android_outputs,
                    android_monochrome: self.android_monochrome,
                    android_background: self.android_background,
                    ios_outputs: self.ios_catalog.is_some(),
                    macos_outputs: self.macos_catalog.is_some(),
                    web_outputs: self
                        .files
                        .iter()
                        .any(|file| file.relative_path.starts_with("web")),
                    windows_outputs: self.windows_outputs,
                    linux_application_id: self
                        .linux_target
                        .as_ref()
                        .map(|target| target.application_id.clone()),
                    linux_desktop_entry,
                };
                serde_json::to_value(metadata).map_err(|error| {
                    format!("Could not record the icon backup: {error}")
                })
            },
        )
    }
}

pub(super) fn has_revertible_launcher_icons(root: &Path) -> bool {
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

#[cfg(test)]
fn has_revertible_android_icons(root: &Path) -> bool {
    has_revertible_launcher_icons(root)
}

pub(super) fn revert_last_launcher_icons(root: &Path) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open the Flutter project: {error}"))?;
    let metadata_path = safe_project_path(&root, Path::new(BACKUP_METADATA))?;
    let bytes = fs::read(&metadata_path).map_err(|error| {
        format!("No saved launcher icon backup is available: {error}")
    })?;
    let mut metadata: BackupMetadata =
        serde_json::from_slice(&bytes).map_err(|error| {
            format!("The launcher icon backup record is invalid: {error}")
        })?;
    validate_backup_entries(&metadata)?;
    if metadata.version < 4 || metadata.android_outputs {
        validate_android_project(&root)?;
    }
    if metadata.version >= 5 && metadata.windows_outputs {
        validate_windows_project(&root)?;
    }
    metadata.reverted = true;
    let bytes = serde_json::to_vec_pretty(&metadata).map_err(|error| {
        format!("Could not update the icon backup record: {error}")
    })?;
    revert_project_changes(
        ProjectChangeRestore {
            root: &root,
            metadata_relative: Path::new(BACKUP_METADATA),
            backup_directory: Path::new(BACKUP_DIRECTORY),
            backup_id: &metadata.backup_id,
            entries: &metadata.files,
            created_directories: &metadata.created_directories,
            updated_metadata: &bytes,
            label: "icon",
        },
    )
}

#[cfg(test)]
fn revert_last_android_icons(root: &Path) -> Result<(), String> {
    revert_last_launcher_icons(root)
}

fn validate_android_project(root: &Path) -> Result<(), String> {
    let manifest = safe_project_path(
        root,
        Path::new("android/app/src/main/AndroidManifest.xml"),
    )?;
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
        let relative = Path::new("android/app/src/main/res").join(density);
        let directory = safe_project_path(root, &relative)?;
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

fn android_icon_target_available(root: &Path, warnings: &mut Vec<String>) -> bool {
    let directory = root.join("android");
    match fs::symlink_metadata(&directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            warnings.push(
                "Android icon generation skipped because the android path is not a regular directory.".into(),
            );
            return false;
        }
        Err(error) => {
            warnings.push(format!(
                "Android icon generation skipped because android could not be inspected: {error}"
            ));
            return false;
        }
        Ok(_) => {}
    }
    match validate_android_project(root) {
        Ok(()) => true,
        Err(error) => {
            warnings.push(format!("Android icon generation skipped: {error}"));
            false
        }
    }
}

fn windows_icon_target_available(
    root: &Path,
    warnings: &mut Vec<String>,
) -> Option<PathBuf> {
    let directory = root.join("windows");
    match fs::symlink_metadata(&directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            warnings.push(
                "Windows icon generation skipped because the windows path is not a regular directory.".into(),
            );
            return None;
        }
        Err(error) => {
            warnings.push(format!(
                "Windows icon generation skipped because windows could not be inspected: {error}"
            ));
            return None;
        }
        Ok(_) => {}
    }

    let runner_path = match safe_project_path(
        root,
        Path::new("windows/runner/Runner.rc"),
    ) {
        Ok(path) => path,
        Err(error) => {
            warnings.push(format!(
                "Windows icon generation skipped because Runner.rc is not a safe standard target: {error}"
            ));
            return None;
        }
    };
    let runner = match fs::read_to_string(runner_path) {
        Ok(runner) => runner,
        Err(error) => {
            warnings.push(format!(
                "Windows icon generation skipped because Runner.rc could not be read: {error}"
            ));
            return None;
        }
    };
    if !has_standard_windows_icon_reference(&runner) {
        warnings.push(
            "Windows icon generation skipped because Runner.rc does not reference the standard resources/app_icon.ico target.".into(),
        );
        return None;
    }

    let relative_path = PathBuf::from(WINDOWS_ICON_PATH);
    let target = match safe_project_path(root, &relative_path) {
        Ok(path) => path,
        Err(error) => {
            warnings.push(format!(
                "Windows icon generation skipped because the standard icon file is unsafe: {error}"
            ));
            return None;
        }
    };
    match fs::symlink_metadata(target) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            warnings.push(
                "Windows icon generation skipped because app_icon.ico is not a regular file.".into(),
            );
            None
        }
        Ok(_) => Some(relative_path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Some(relative_path)
        }
        Err(error) => {
            warnings.push(format!(
                "Windows icon generation skipped because app_icon.ico could not be inspected: {error}"
            ));
            None
        }
    }
}

fn has_standard_windows_icon_reference(runner: &str) -> bool {
    runner.lines().any(|line| {
        let line = line.split("//").next().unwrap_or_default();
        let mut fields = line.split_whitespace();
        let Some(resource_id) = fields.next() else {
            return false;
        };
        let Some(resource_type) = fields.next() else {
            return false;
        };
        let Some(filename) = fields.next() else {
            return false;
        };
        let filename = filename
            .trim_matches('"')
            .replace("\\\\", "/")
            .replace('\\', "/");
        resource_id.eq_ignore_ascii_case("IDI_APP_ICON")
            && resource_type.eq_ignore_ascii_case("ICON")
            && filename.eq_ignore_ascii_case("resources/app_icon.ico")
    })
}

fn validate_windows_project(root: &Path) -> Result<(), String> {
    let mut warnings = Vec::new();
    windows_icon_target_available(root, &mut warnings).ok_or_else(|| {
        if warnings.is_empty() {
            "This project has no standard Windows app icon target.".into()
        } else {
            warnings.join(" ")
        }
    })?;
    Ok(())
}

fn linux_icon_target_available(
    root: &Path,
    warnings: &mut Vec<String>,
) -> Option<LinuxIconTarget> {
    let linux_directory = root.join("linux");
    match fs::symlink_metadata(&linux_directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            warnings.push(
                "Linux icon export skipped because the linux path is not a regular directory."
                    .into(),
            );
            return None;
        }
        Err(error) => {
            warnings.push(format!(
                "Linux icon export skipped because linux could not be inspected: {error}"
            ));
            return None;
        }
        Ok(_) => {}
    }

    let cmake_path = match safe_project_path(root, Path::new("linux/CMakeLists.txt"))
    {
        Ok(path) => path,
        Err(error) => {
            warnings.push(format!(
                "Linux icon export skipped because CMakeLists.txt could not be inspected: {error}"
            ));
            return None;
        }
    };
    let bytes = match read_regular_file_or_missing(&cmake_path) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            warnings.push(
                "Linux icon export skipped because linux/CMakeLists.txt is missing."
                    .into(),
            );
            return None;
        }
        Err(error) => {
            warnings.push(format!(
                "Linux icon export skipped because CMakeLists.txt could not be read: {error}"
            ));
            return None;
        }
    };
    let Ok(cmake) = std::str::from_utf8(&bytes) else {
        warnings.push(
            "Linux icon export skipped because linux/CMakeLists.txt is not valid UTF-8.".into(),
        );
        return None;
    };
    let Some(application_id) = parse_linux_cmake_setting(cmake, "APPLICATION_ID")
        .filter(|value| is_safe_linux_application_id(value))
    else {
        warnings.push(
            "Linux icon export skipped because linux/CMakeLists.txt does not declare one safe standard set(APPLICATION_ID \"…\") value.".into(),
        );
        return None;
    };

    let desktop_executable = parse_linux_cmake_setting(cmake, "BINARY_NAME")
        .filter(|name| is_safe_desktop_executable(name))
        .filter(|_| is_desktop_application_id(application_id))
        .map(str::to_owned);
    if let Some(executable) = &desktop_executable {
        warnings.push(format!(
            "For manual Freedesktop installation, copy linux/icons/hicolor into the installation’s icons directory and linux/icons/{application_id}.desktop into applications. Install the Flutter bundle together and make {executable} available on the desktop session’s PATH."
        ));
    } else {
        warnings.push(format!(
            "For manual Freedesktop installation, copy linux/icons/hicolor into the installation’s icons directory and use Icon={application_id} in your desktop entry. Creating a desktop entry requires a reverse-DNS APPLICATION_ID and one safe quoted BINARY_NAME."
        ));
    }
    Some(LinuxIconTarget {
        application_id: application_id.to_string(),
        desktop_executable,
    })
}

fn parse_linux_cmake_setting<'a>(cmake: &'a str, setting: &str) -> Option<&'a str> {
    let mut assignments = cmake.lines().filter_map(|line| {
        let (command, arguments) = line.trim().split_once('(')?;
        if !command.trim_end().eq_ignore_ascii_case("set") {
            return None;
        }
        let value = arguments.trim_start().strip_prefix(setting)?;
        value
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
            .then_some(value)
    });
    let assignment = assignments.next()?.trim();
    if assignments.next().is_some() {
        return None;
    }
    assignment
        .strip_suffix(')')?
        .trim()
        .strip_prefix('"')?
        .strip_suffix('"')
}

fn is_desktop_application_id(application_id: &str) -> bool {
    is_safe_linux_application_id(application_id)
        && application_id.contains('.')
        && application_id
            .split('.')
            .all(|part| !part.as_bytes()[0].is_ascii_digit())
}

fn is_safe_desktop_executable(executable: &str) -> bool {
    executable.len() <= 255
        && executable.as_bytes().first().is_some_and(|character| {
            character.is_ascii_alphanumeric() || *character == b'_'
        })
        && executable.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
        })
}

fn linux_desktop_path(application_id: &str) -> PathBuf {
    Path::new("linux/icons").join(format!("{application_id}.desktop"))
}

fn is_safe_linux_application_id(application_id: &str) -> bool {
    !application_id.is_empty()
        && application_id.len() <= 255
        && application_id.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
                })
        })
}

fn validate_linux_project(
    root: &Path,
    expected_target: &LinuxIconTarget,
) -> Result<(), String> {
    let mut warnings = Vec::new();
    let target = linux_icon_target_available(root, &mut warnings).ok_or_else(|| {
        format!(
            "The Linux application ID could not be validated after the preview. {}",
            warnings.join(" ")
        )
    })?;
    if &target != expected_target {
        return Err(
            "The Linux APPLICATION_ID or BINARY_NAME changed after the preview. Preview the icon changes again before applying.".into(),
        );
    }
    Ok(())
}

fn linux_icon_files(
    root: &Path,
    linux_target: &LinuxIconTarget,
    source: &RgbaImage,
) -> Result<Vec<PlannedFile>, String> {
    let application_id = &linux_target.application_id;
    let filename = format!("{application_id}.png");
    let mut files = Vec::with_capacity(LINUX_ICON_SIZES.len() + 1);
    for size in LINUX_ICON_SIZES {
        let relative_path = Path::new("linux/icons/hicolor")
            .join(format!("{size}x{size}"))
            .join("apps")
            .join(&filename);
        let target = safe_project_path(root, &relative_path)?;
        let before = read_regular_file_or_missing(&target)?;
        let pixels = render_square(source, size);
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, ImageFormat::Png)
            .map_err(|error| {
                format!("Could not encode the {size}×{size} Linux icon: {error}")
            })?;
        files.push(PlannedFile {
            relative_path,
            before,
            after: bytes.into_inner(),
            size: Some(size),
        });
    }
    if let Some(executable) = &linux_target.desktop_executable {
        let relative_path = linux_desktop_path(application_id);
        let after = format!(
            "[Desktop Entry]\nType=Application\nName={executable}\nExec={executable}\nTryExec={executable}\nIcon={application_id}\nTerminal=false\n"
        ).into_bytes();
        let before = read_safe_project_file(root, &relative_path)?;
        files.push(PlannedFile {
            relative_path,
            before,
            after,
            size: None,
        });
    }
    Ok(files)
}

fn windows_icon_file(source: &RgbaImage) -> Result<Vec<u8>, String> {
    let frames = WINDOWS_ICON_SIZES
        .into_iter()
        .map(|size| {
            let image = render_square(source, size);
            image::codecs::ico::IcoFrame::as_png(
                image.as_raw(),
                size,
                size,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|error| {
                format!(
                    "Could not encode the {size}×{size} Windows icon frame: {error}"
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut output = Cursor::new(Vec::new());
    image::codecs::ico::IcoEncoder::new(&mut output)
        .encode_images(&frames)
        .map_err(|error| {
            format!("Could not encode the multi-resolution Windows ICO: {error}")
        })?;
    Ok(output.into_inner())
}

fn android_icon_files(
    root: &Path,
    source: &RgbaImage,
    layers: &AndroidIconLayers<'_>,
) -> Result<Vec<PlannedFile>, String> {
    let mut files = Vec::new();
    for (density, size) in OUTPUTS {
        files.push(android_png(
            root,
            density,
            "ic_launcher.png",
            render_square(source, size),
        )?);
    }

    for (density, size, safe_size) in ADAPTIVE_OUTPUTS {
        files.push(android_png(
            root,
            density,
            "ic_launcher_foreground.png",
            render_contained(layers.foreground, size, safe_size),
        )?);
    }
    if let Some(monochrome) = layers.monochrome {
        for (density, size, safe_size) in ADAPTIVE_OUTPUTS {
            let mut pixels = render_contained(monochrome, size, safe_size);
            for pixel in pixels.pixels_mut() {
                *pixel = Rgba([255, 255, 255, pixel[3]]);
            }
            files.push(android_png(root, density, MONOCHROME_FILENAME, pixels)?);
        }
    }
    let background_drawable = if layers.needs_background_resource() {
        let [red, green, blue] = layers.background_color;
        let fill = Rgba([red, green, blue, 255]);
        for (density, size, _) in ADAPTIVE_OUTPUTS {
            let pixels = match layers.background_image {
                Some(image) => {
                    render_contained_on_background(image, size, size, fill)
                }
                None => RgbaImage::from_pixel(size, size, fill),
            };
            files.push(android_png(
                root,
                density,
                ANDROID_BACKGROUND_FILENAME,
                pixels,
            )?);
        }
        "@mipmap/ic_launcher_background"
    } else {
        "@android:color/white"
    };

    let monochrome_element = if layers.monochrome.is_some() {
        "    <monochrome android:drawable=\"@mipmap/ic_launcher_monochrome\" />\n"
    } else {
        ""
    };
    let relative_path = PathBuf::from(ADAPTIVE_XML_PATH);
    let target = safe_project_path(root, &relative_path)?;
    let before = read_regular_file_or_missing(&target)?;
    files.push(PlannedFile {
        relative_path,
        before,
        after: format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<adaptive-icon xmlns:android=\"{ANDROID_NS}\">\n    <background android:drawable=\"{background_drawable}\" />\n    <foreground android:drawable=\"@mipmap/ic_launcher_foreground\" />\n{monochrome_element}</adaptive-icon>\n"
        )
        .into_bytes(),
        size: None,
    });
    Ok(files)
}

fn android_png(
    root: &Path,
    density: &str,
    filename: &str,
    pixels: RgbaImage,
) -> Result<PlannedFile, String> {
    let relative_path = Path::new("android/app/src/main/res")
        .join(density)
        .join(filename);
    let target = safe_project_path(root, &relative_path)?;
    let before = read_regular_file_or_missing(&target)?;
    let size = pixels.width();
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(|error| {
            format!(
                "Could not encode the {size}×{size} Android icon {filename}: {error}"
            )
        })?;
    Ok(PlannedFile {
        relative_path,
        before,
        after: bytes.into_inner(),
        size: Some(size),
    })
}

fn apple_icon_outputs(
    root: &Path,
    platform: &str,
    source: &RgbaImage,
    remove_ios_alpha: bool,
    warnings: &mut Vec<String>,
) -> Result<(Option<AppleCatalogSnapshot>, Vec<PlannedFile>), String> {
    let (catalog, project_file, expected_files, platform_name) = match platform {
        "ios" => (
            IOS_APPICON_SET,
            "ios/Runner.xcodeproj/project.pbxproj",
            &IOS_ICON_FILES[..],
            "iOS",
        ),
        "macos" => (
            MACOS_APPICON_SET,
            "macos/Runner.xcodeproj/project.pbxproj",
            &MACOS_ICON_FILES[..],
            "macOS",
        ),
        _ => return Err(format!("Unsupported Apple icon platform: {platform}")),
    };
    let platform_directory = root.join(platform);
    match fs::symlink_metadata(&platform_directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((None, Vec::new()));
        }
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            warnings.push(format!(
                "{platform_name} icon generation skipped because the {platform} path is not a regular directory."
            ));
            return Ok((None, Vec::new()));
        }
        Err(error) => {
            warnings.push(format!(
                "{platform_name} icon generation skipped because its platform directory could not be inspected: {error}"
            ));
            return Ok((None, Vec::new()));
        }
        Ok(_) => {}
    }

    let catalog_directory = match safe_project_path(root, Path::new(catalog)) {
        Ok(path) => path,
        Err(error) => {
            warnings.push(format!(
                "{platform_name} icon generation skipped because its AppIcon catalog is unsafe: {error}"
            ));
            return Ok((None, Vec::new()));
        }
    };
    match fs::symlink_metadata(&catalog_directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        _ => {
            warnings.push(format!(
                "{platform_name} icon generation skipped because the standard AppIcon catalog was not found."
            ));
            return Ok((None, Vec::new()));
        }
    }
    let contents_path = Path::new(catalog).join("Contents.json");
    let contents = match read_safe_project_file(root, &contents_path) {
        Ok(Some(bytes)) => bytes,
        _ => {
            warnings.push(format!(
                "{platform_name} icon generation skipped because AppIcon/Contents.json could not be read."
            ));
            return Ok((None, Vec::new()));
        }
    };
    let project_settings = match read_safe_project_file(
        root,
        Path::new(project_file),
    ) {
        Ok(Some(bytes)) => bytes,
        _ => {
            warnings.push(format!(
                "{platform_name} icon generation skipped because the Xcode Runner project settings could not be read."
            ));
            return Ok((None, Vec::new()));
        }
    };
    let settings_text = String::from_utf8_lossy(&project_settings);
    let setting_lines = settings_text
        .lines()
        .filter(|line| line.contains("ASSETCATALOG_COMPILER_APPICON_NAME"))
        .collect::<Vec<_>>();
    if setting_lines.is_empty()
        || setting_lines
            .iter()
            .any(|line| !line.trim_end().ends_with("= AppIcon;"))
    {
        warnings.push(format!(
            "{platform_name} icon generation skipped because Runner does not select the standard AppIcon catalog."
        ));
        return Ok((None, Vec::new()));
    }

    let dimensions = match parse_apple_catalog_dimensions(
        &contents,
        platform,
        expected_files,
    ) {
        Ok(dimensions) => dimensions,
        Err(reason) => {
            warnings.push(format!(
                "{platform_name} icon generation skipped: custom {platform_name} AppIcon catalogs are not supported (nonstandard: {reason})."
            ));
            return Ok((None, Vec::new()));
        }
    };
    if platform == "ios" {
        if remove_ios_alpha {
            warnings.push(
                "iOS icons are flattened onto white to remove transparency; turn off Remove iOS transparency to preserve alpha.".into(),
            );
        } else {
            warnings.push(
                "iOS icon transparency is preserved; verify opaque icons are used for App Store submission.".into(),
            );
        }
    }

    let mut files = Vec::with_capacity(expected_files.len());
    for filename in expected_files {
        let size = dimensions
            .iter()
            .find(|(name, _)| name == filename)
            .map(|(_, size)| *size)
            .ok_or_else(|| {
                format!("The {platform_name} AppIcon entry {filename} is missing.")
            })?;
        let relative_path = Path::new(catalog).join(filename);
        let target = match safe_project_path(root, &relative_path) {
            Ok(target) => target,
            Err(error) => {
                warnings.push(format!(
                    "{platform_name} icon generation skipped because an AppIcon output path is unsafe: {error}"
                ));
                return Ok((None, Vec::new()));
            }
        };
        let before = match read_regular_file_or_missing(&target) {
            Ok(before) => before,
            Err(error) => {
                warnings.push(format!(
                    "{platform_name} icon generation skipped because an AppIcon output could not be inspected: {error}"
                ));
                return Ok((None, Vec::new()));
            }
        };
        let pixels = if platform == "ios" && remove_ios_alpha {
            render_contained_on_background(
                source,
                size,
                size,
                Rgba([255, 255, 255, 255]),
            )
        } else {
            render_square(source, size)
        };
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut bytes, ImageFormat::Png)
            .map_err(|error| {
                format!("Could not encode the {size}×{size} {platform_name} icon: {error}")
            })?;
        files.push(PlannedFile {
            relative_path,
            before,
            after: bytes.into_inner(),
            size: Some(size),
        });
    }

    Ok((
        Some(AppleCatalogSnapshot {
            contents,
            project_settings,
        }),
        files,
    ))
}

fn parse_apple_catalog_dimensions(
    contents: &[u8],
    platform: &str,
    expected_files: &[&str],
) -> Result<Vec<(String, u32)>, String> {
    let manifest: serde_json::Value = serde_json::from_slice(contents)
        .map_err(|_| "Contents.json is not valid JSON".to_string())?;
    let images = manifest
        .get("images")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "the images list is missing".to_string())?;
    let mut sizes = Vec::<(String, u32)>::new();
    for image in images {
        let filename = image
            .get("filename")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "an image entry has no filename".to_string())?;
        if !expected_files.contains(&filename) {
            return Err(format!("unrecognized image filename {filename}"));
        }
        if Path::new(filename).components().count() != 1
            || !filename.ends_with(".png")
        {
            return Err(format!("unsafe image filename {filename}"));
        }
        let idiom = image
            .get("idiom")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("{filename} has no idiom"))?;
        let valid_idiom = if platform == "ios" {
            matches!(idiom, "iphone" | "ipad" | "ios-marketing")
        } else {
            idiom == "mac"
        };
        if !valid_idiom {
            return Err(format!("{filename} uses unsupported idiom {idiom}"));
        }
        let point_size = image
            .get("size")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("{filename} has no point size"))?;
        let (width, height) = point_size
            .split_once('x')
            .ok_or_else(|| format!("{filename} has an invalid point size"))?;
        let width = width
            .parse::<f64>()
            .map_err(|_| format!("{filename} has an invalid point width"))?;
        let height = height
            .parse::<f64>()
            .map_err(|_| format!("{filename} has an invalid point height"))?;
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || width != height
        {
            return Err(format!("{filename} is not a positive square size"));
        }
        let scale = image
            .get("scale")
            .and_then(serde_json::Value::as_str)
            .and_then(|scale| scale.strip_suffix('x'))
            .and_then(|scale| scale.parse::<f64>().ok())
            .ok_or_else(|| format!("{filename} has an invalid scale"))?;
        let pixel_size = width * scale;
        let rounded_size = pixel_size.round();
        if !scale.is_finite()
            || scale <= 0.0
            || !pixel_size.is_finite()
            || (pixel_size - rounded_size).abs() > 0.000_001
            || !(1.0..=2048.0).contains(&rounded_size)
        {
            return Err(format!("{filename} has an unsupported pixel size"));
        }
        let pixel_size = rounded_size as u32;
        if let Some((_, previous_size)) =
            sizes.iter().find(|(previous, _)| previous == filename)
        {
            if *previous_size != pixel_size {
                return Err(format!("{filename} is declared at conflicting sizes"));
            }
        } else {
            sizes.push((filename.to_string(), pixel_size));
        }
    }
    for filename in expected_files {
        if !sizes.iter().any(|(name, _)| name == filename) {
            return Err(format!("the {filename} image entry is missing"));
        }
    }
    Ok(sizes)
}

fn read_safe_project_file(
    root: &Path,
    relative: &Path,
) -> Result<Option<Vec<u8>>, String> {
    let path = safe_project_path(root, relative)?;
    read_regular_file_or_missing(&path)
}

fn validate_apple_catalog_snapshot(
    root: &Path,
    platform: &str,
    snapshot: &AppleCatalogSnapshot,
) -> Result<(), String> {
    let (catalog, project_file, platform_name) = match platform {
        "ios" => (
            IOS_APPICON_SET,
            "ios/Runner.xcodeproj/project.pbxproj",
            "iOS",
        ),
        "macos" => (
            MACOS_APPICON_SET,
            "macos/Runner.xcodeproj/project.pbxproj",
            "macOS",
        ),
        _ => return Err(format!("Unsupported Apple icon platform: {platform}")),
    };
    let contents_path = Path::new(catalog).join("Contents.json");
    let contents = read_safe_project_file(root, &contents_path)?;
    let project_settings = read_safe_project_file(root, Path::new(project_file))?;
    if contents.as_deref() != Some(snapshot.contents.as_slice())
        || project_settings.as_deref() != Some(snapshot.project_settings.as_slice())
    {
        return Err(format!(
            "The {platform_name} AppIcon catalog changed after the preview, or Runner settings changed. Preview the icon changes again before applying."
        ));
    }
    Ok(())
}

fn web_icon_background(root: &Path, warnings: &mut Vec<String>) -> Option<[u8; 3]> {
    let web_directory = root.join("web");
    match fs::symlink_metadata(&web_directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
            warnings.push(
                "Web icon generation skipped because the web directory is not a regular directory.".into(),
            );
            return None;
        }
        Err(error) => {
            warnings.push(format!(
                "Web icon generation skipped because the web directory could not be inspected: {error}"
            ));
            return None;
        }
        Ok(_) => {}
    }

    let read_web_file = |relative: &str| {
        safe_project_path(root, Path::new(relative))
            .and_then(|path| read_regular_file_or_missing(&path))
    };
    let manifest = match read_web_file("web/manifest.json") {
        Ok(Some(bytes)) => bytes,
        _ => {
            warnings.push(
                "Web icon generation skipped because the standard Flutter web manifest or icon references were not found.".into(),
            );
            return None;
        }
    };
    let index = match read_web_file("web/index.html") {
        Ok(Some(bytes)) => bytes,
        _ => {
            warnings.push(
                "Web icon generation skipped because the standard Flutter web manifest or icon references were not found.".into(),
            );
            return None;
        }
    };
    let manifest: serde_json::Value = match serde_json::from_slice(&manifest) {
        Ok(manifest) => manifest,
        Err(_) => {
            warnings.push(
                "Web icon generation skipped because web/manifest.json is not valid JSON.".into(),
            );
            return None;
        }
    };
    let index = String::from_utf8_lossy(&index);
    if !web_manifest_references_template_icons(&manifest)
        || !index.contains("rel=\"apple-touch-icon\"")
        || !index.contains("href=\"icons/Icon-192.png\"")
        || !index.contains("rel=\"icon\"")
        || !index.contains("href=\"favicon.png\"")
    {
        warnings.push(
            "Web icon generation skipped because this project uses custom web icon references; no web files were changed.".into(),
        );
        return None;
    }

    manifest
        .get("background_color")
        .and_then(serde_json::Value::as_str)
        .and_then(parse_opaque_hex_color)
        .or_else(|| {
            warnings.push(
                "Web icon generation skipped because web/manifest.json has no supported opaque hex background_color.".into(),
            );
            None
        })
}

fn web_manifest_references_template_icons(manifest: &serde_json::Value) -> bool {
    let Some(icons) = manifest.get("icons").and_then(serde_json::Value::as_array)
    else {
        return false;
    };
    WEB_OUTPUTS.iter().all(|(path, _, maskable)| {
        if *path == "web/favicon.png" {
            return true;
        }
        let manifest_path = path.strip_prefix("web/").unwrap_or(path);
        icons.iter().any(|icon| {
            if icon.get("src").and_then(serde_json::Value::as_str)
                != Some(manifest_path)
            {
                return false;
            }
            let purposes = icon
                .get("purpose")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("any");
            purposes
                .split_ascii_whitespace()
                .any(|purpose| purpose == if *maskable { "maskable" } else { "any" })
        })
    })
}

fn parse_opaque_hex_color(color: &str) -> Option<[u8; 3]> {
    let hex = color.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ])
}

fn render_square(source: &RgbaImage, size: u32) -> RgbaImage {
    render_contained(source, size, size)
}

fn render_contained(
    source: &RgbaImage,
    canvas_size: u32,
    content_size: u32,
) -> RgbaImage {
    render_contained_on_background(
        source,
        canvas_size,
        content_size,
        Rgba([0, 0, 0, 0]),
    )
}

fn render_contained_on_background(
    source: &RgbaImage,
    canvas_size: u32,
    content_size: u32,
    background: Rgba<u8>,
) -> RgbaImage {
    let (width, height) = source.dimensions();
    let scale = (content_size as f64 / width as f64)
        .min(content_size as f64 / height as f64);
    let width = ((width as f64 * scale).round() as u32).clamp(1, content_size);
    let height = ((height as f64 * scale).round() as u32).clamp(1, content_size);
    let resized = imageops::resize(source, width, height, FilterType::Lanczos3);
    let mut canvas = RgbaImage::from_pixel(canvas_size, canvas_size, background);
    let x = (canvas_size - width) / 2;
    let y = (canvas_size - height) / 2;
    imageops::overlay(&mut canvas, &resized, i64::from(x), i64::from(y));
    if background.0[3] == 255 {
        for pixel in canvas.pixels_mut() {
            pixel.0[3] = 255;
        }
    }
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

fn backup_root(root: &Path, backup_id: &str) -> Result<PathBuf, String> {
    if backup_id.is_empty()
        || !backup_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("The launcher icon backup id is invalid.".into());
    }
    safe_project_path(root, &Path::new(BACKUP_DIRECTORY).join(backup_id))
}

#[cfg(test)]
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
    if !matches!(metadata.version, 1..=9)
        || metadata.reverted
    {
        return Err("There is no unreverted launcher icon change to restore.".into());
    }
    if metadata.version < 4
        && (metadata.android_outputs
            || metadata.ios_outputs
            || metadata.macos_outputs)
    {
        return Err(
            "The launcher icon backup record has unexpected platform output flags."
                .into(),
        );
    }
    if metadata.version < 5 && metadata.windows_outputs {
        return Err(
            "The launcher icon backup record has an unexpected Windows output flag."
                .into(),
        );
    }
    if metadata.version < 6 && metadata.linux_application_id.is_some() {
        return Err(
            "The launcher icon backup record has an unexpected Linux application ID.".into(),
        );
    }
    if metadata
        .linux_application_id
        .as_deref()
        .is_some_and(|application_id| !is_safe_linux_application_id(application_id))
    {
        return Err(
            "The launcher icon backup record has an invalid Linux application ID."
                .into(),
        );
    }
    if metadata.linux_desktop_entry
        && (metadata.version < 9
            || !metadata
                .linux_application_id
                .as_deref()
                .is_some_and(is_desktop_application_id))
    {
        return Err(
            "The launcher icon backup has an unexpected Linux desktop entry.".into(),
        );
    }
    if metadata.android_monochrome
        && (metadata.version < 7 || !metadata.android_outputs)
    {
        return Err(
            "The launcher icon backup record has an unexpected monochrome layer."
                .into(),
        );
    }
    if metadata.android_background
        && (metadata.version < 8 || !metadata.android_outputs)
    {
        return Err(
            "The launcher icon backup record has an unexpected adaptive background."
                .into(),
        );
    }
    let has_android_outputs = metadata.version < 4 || metadata.android_outputs;
    let mut expected = Vec::new();
    if has_android_outputs {
        expected.extend(OUTPUTS.iter().map(|(density, _)| {
            PathBuf::from("android/app/src/main/res")
                .join(density)
                .join("ic_launcher.png")
        }));
        if metadata.version >= 2 {
            expected.extend(ADAPTIVE_OUTPUTS.iter().map(|(density, _, _)| {
                PathBuf::from("android/app/src/main/res")
                    .join(density)
                    .join("ic_launcher_foreground.png")
            }));
            if metadata.android_monochrome {
                expected.extend(ADAPTIVE_OUTPUTS.iter().map(|(density, _, _)| {
                    PathBuf::from("android/app/src/main/res")
                        .join(density)
                        .join(MONOCHROME_FILENAME)
                }));
            }
            if metadata.android_background {
                expected.extend(ADAPTIVE_OUTPUTS.iter().map(|(density, _, _)| {
                    PathBuf::from("android/app/src/main/res")
                        .join(density)
                        .join(ANDROID_BACKGROUND_FILENAME)
                }));
            }
            expected.push(PathBuf::from(ADAPTIVE_XML_PATH));
        }
    }
    if metadata.version >= 5 && metadata.windows_outputs {
        expected.push(PathBuf::from(WINDOWS_ICON_PATH));
    }
    if let Some(application_id) = &metadata.linux_application_id {
        expected.extend(LINUX_ICON_SIZES.iter().map(|size| {
            Path::new("linux/icons/hicolor")
                .join(format!("{size}x{size}"))
                .join("apps")
                .join(format!("{application_id}.png"))
        }));
        if metadata.linux_desktop_entry {
            expected.push(linux_desktop_path(application_id));
        }
    }
    if metadata.version == 3 && metadata.web_outputs {
        expected.extend(WEB_OUTPUTS.iter().map(|(path, _, _)| PathBuf::from(path)));
    } else if metadata.version < 3 && metadata.web_outputs {
        return Err(
            "The launcher icon backup record has an unexpected Web output flag."
                .into(),
        );
    }
    if metadata.version >= 4 {
        if metadata.ios_outputs {
            expected.extend(
                IOS_ICON_FILES
                    .iter()
                    .map(|filename| Path::new(IOS_APPICON_SET).join(filename)),
            );
        }
        if metadata.macos_outputs {
            expected.extend(
                MACOS_ICON_FILES
                    .iter()
                    .map(|filename| Path::new(MACOS_APPICON_SET).join(filename)),
            );
        }
        if metadata.web_outputs {
            expected
                .extend(WEB_OUTPUTS.iter().map(|(path, _, _)| PathBuf::from(path)));
        }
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
    let allows_adaptive_directory = metadata.version >= 2 && has_android_outputs;
    let allows_web_directory = metadata.version >= 3 && metadata.web_outputs;
    let allows_linux_directories =
        metadata.version >= 6 && metadata.linux_application_id.is_some();
    if metadata.created_directories.len() > 8
        || metadata
            .created_directories
            .iter()
            .enumerate()
            .any(|(index, path)| {
                ((path != ADAPTIVE_DIRECTORY || !allows_adaptive_directory)
                    && (path != WEB_ICON_DIRECTORY || !allows_web_directory)
                    && (!allows_linux_directories
                        || !LINUX_ICON_DIRECTORIES.contains(&path.as_str())))
                    || metadata.created_directories[..index].contains(path)
            })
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

    fn project_with_linux() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::create_dir_all(root.join("linux")).unwrap();
        fs::write(
            root.join("linux/CMakeLists.txt"),
            "set(BINARY_NAME \"sparrow_probe\")\nset(APPLICATION_ID \"com.example.sparrow_probe\")\n",
        )
        .unwrap();
        directory
    }

    fn project_with_windows() -> tempfile::TempDir {
        let directory = project();
        let root = directory.path();
        let resources = root.join("windows/runner/resources");
        fs::create_dir_all(&resources).unwrap();
        fs::write(
            root.join("windows/runner/Runner.rc"),
            "IDI_APP_ICON ICON \"resources\\\\app_icon.ico\"\n",
        )
        .unwrap();
        fs::write(resources.join("app_icon.ico"), b"previous windows icon").unwrap();
        directory
    }

    fn project_with_web() -> tempfile::TempDir {
        let directory = project();
        let root = directory.path();
        fs::create_dir_all(root.join("web/icons")).unwrap();
        fs::write(
            root.join("web/manifest.json"),
            r##"{
  "background_color": "#0175C2",
  "icons": [
    {"src":"icons/Icon-192.png","sizes":"192x192","type":"image/png"},
    {"src":"icons/Icon-512.png","sizes":"512x512","type":"image/png"},
    {"src":"icons/Icon-maskable-192.png","sizes":"192x192","type":"image/png","purpose":"maskable"},
    {"src":"icons/Icon-maskable-512.png","sizes":"512x512","type":"image/png","purpose":"maskable"}
  ]
}"##,
        )
        .unwrap();
        fs::write(
            root.join("web/index.html"),
            r#"<link rel="apple-touch-icon" href="icons/Icon-192.png">
<link rel="icon" type="image/png" href="favicon.png"/>"#,
        )
        .unwrap();
        directory
    }

    const IOS_ICON_CATALOG: [(&str, &str, &str, &str); 19] = [
        ("Icon-App-20x20@2x.png", "20x20", "2x", "iphone"),
        ("Icon-App-20x20@3x.png", "20x20", "3x", "iphone"),
        ("Icon-App-29x29@1x.png", "29x29", "1x", "iphone"),
        ("Icon-App-29x29@2x.png", "29x29", "2x", "iphone"),
        ("Icon-App-29x29@3x.png", "29x29", "3x", "iphone"),
        ("Icon-App-40x40@2x.png", "40x40", "2x", "iphone"),
        ("Icon-App-40x40@3x.png", "40x40", "3x", "iphone"),
        ("Icon-App-60x60@2x.png", "60x60", "2x", "iphone"),
        ("Icon-App-60x60@3x.png", "60x60", "3x", "iphone"),
        ("Icon-App-20x20@1x.png", "20x20", "1x", "ipad"),
        ("Icon-App-20x20@2x.png", "20x20", "2x", "ipad"),
        ("Icon-App-29x29@1x.png", "29x29", "1x", "ipad"),
        ("Icon-App-29x29@2x.png", "29x29", "2x", "ipad"),
        ("Icon-App-40x40@1x.png", "40x40", "1x", "ipad"),
        ("Icon-App-40x40@2x.png", "40x40", "2x", "ipad"),
        ("Icon-App-76x76@1x.png", "76x76", "1x", "ipad"),
        ("Icon-App-76x76@2x.png", "76x76", "2x", "ipad"),
        ("Icon-App-83.5x83.5@2x.png", "83.5x83.5", "2x", "ipad"),
        (
            "Icon-App-1024x1024@1x.png",
            "1024x1024",
            "1x",
            "ios-marketing",
        ),
    ];

    const MACOS_ICON_CATALOG: [(&str, &str, &str, &str); 10] = [
        ("app_icon_16.png", "16x16", "1x", "mac"),
        ("app_icon_32.png", "16x16", "2x", "mac"),
        ("app_icon_32.png", "32x32", "1x", "mac"),
        ("app_icon_64.png", "32x32", "2x", "mac"),
        ("app_icon_128.png", "128x128", "1x", "mac"),
        ("app_icon_256.png", "128x128", "2x", "mac"),
        ("app_icon_256.png", "256x256", "1x", "mac"),
        ("app_icon_512.png", "256x256", "2x", "mac"),
        ("app_icon_512.png", "512x512", "1x", "mac"),
        ("app_icon_1024.png", "512x512", "2x", "mac"),
    ];

    fn write_apple_catalog(
        root: &Path,
        platform: &str,
        entries: &[(&str, &str, &str, &str)],
    ) {
        let project_path = root.join(format!("{platform}/Runner.xcodeproj"));
        fs::create_dir_all(&project_path).unwrap();
        fs::write(
            project_path.join("project.pbxproj"),
            "ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;\nASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;\nASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;\n",
        )
        .unwrap();
        let catalog = root
            .join(platform)
            .join("Runner/Assets.xcassets/AppIcon.appiconset");
        fs::create_dir_all(&catalog).unwrap();
        let images = entries
            .iter()
            .map(|(filename, size, scale, idiom)| {
                serde_json::json!({
                    "filename": filename,
                    "size": size,
                    "scale": scale,
                    "idiom": idiom,
                })
            })
            .collect::<Vec<_>>();
        let contents = serde_json::json!({
            "images": images,
            "info": {"version": 1, "author": "xcode"},
        });
        fs::write(
            catalog.join("Contents.json"),
            serde_json::to_vec_pretty(&contents).unwrap(),
        )
        .unwrap();
    }

    fn project_with_apple() -> tempfile::TempDir {
        let directory = project();
        write_apple_catalog(directory.path(), "ios", &IOS_ICON_CATALOG);
        write_apple_catalog(directory.path(), "macos", &MACOS_ICON_CATALOG);
        directory
    }

    fn project_with_apple_only() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        write_apple_catalog(directory.path(), "ios", &IOS_ICON_CATALOG);
        directory
    }

    fn alpha_source_png(directory: &Path) -> PathBuf {
        let path = directory.join("alpha-source.png");
        RgbaImage::from_pixel(1024, 1024, Rgba([40, 100, 180, 128]))
            .save(&path)
            .unwrap();
        path
    }

    #[test]
    fn preview_warns_and_shows_diffs_for_hand_edited_generated_files() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 64, 64);
        preview_launcher_icon_plan(root, &source, true)
            .unwrap()
            .apply()
            .unwrap();

        let edited_png = output_path(root, "mipmap-mdpi");
        fs::write(&edited_png, b"user-edited image bytes").unwrap();
        let edited_xml = root.join(ADAPTIVE_XML_PATH);
        fs::write(&edited_xml, b"<resources><!-- keep my edit --></resources>")
            .unwrap();

        let details = preview_launcher_icon_plan(root, &source, true)
            .unwrap()
            .details();

        assert!(details.contains("changed since Sparrow generated it"));
        assert!(details.contains("mipmap-mdpi/ic_launcher.png"));
        assert!(details.contains("Binary diff unavailable"));
        assert!(details.contains("mipmap-anydpi-v26/ic_launcher.xml"));
        assert!(details.contains("--- current"));
        assert!(details.contains("+++ proposed"));
        assert!(details.contains("keep my edit"));
    }

    #[test]
    fn windows_icon_plan_generates_multi_resolution_ico_and_reverts_exactly() {
        let project = project_with_windows();
        let root = project.path();
        fs::remove_dir_all(root.join("android")).unwrap();
        let source = source_png(root, 1024, 1024);
        let target = root.join(WINDOWS_ICON_PATH);
        let original_icon = fs::read(&target).unwrap();
        let runner_path = root.join("windows/runner/Runner.rc");
        let original_runner = fs::read(&runner_path).unwrap();
        let plan = preview_launcher_icon_plan(root, &source, true).unwrap();
        assert!(plan.details().contains("multi-resolution ICO (16–256 px)"));
        assert!(
            plan.files
                .iter()
                .any(|file| file.relative_path == Path::new(WINDOWS_ICON_PATH))
        );

        plan.apply().unwrap();

        let icon = fs::read(&target).unwrap();
        assert_eq!(
            u16::from_le_bytes([icon[4], icon[5]]) as usize,
            WINDOWS_ICON_SIZES.len()
        );
        assert_eq!(fs::read(&runner_path).unwrap(), original_runner);
        for (index, size) in WINDOWS_ICON_SIZES.into_iter().enumerate() {
            let entry = 6 + index * 16;
            let dimensions = (
                if icon[entry] == 0 {
                    256
                } else {
                    u32::from(icon[entry])
                },
                if icon[entry + 1] == 0 {
                    256
                } else {
                    u32::from(icon[entry + 1])
                },
            );
            assert_eq!(dimensions, (size, size));
            let length =
                u32::from_le_bytes(icon[entry + 8..entry + 12].try_into().unwrap())
                    as usize;
            let offset =
                u32::from_le_bytes(icon[entry + 12..entry + 16].try_into().unwrap())
                    as usize;
            assert_eq!(
                image::load_from_memory(&icon[offset..offset + length])
                    .unwrap()
                    .dimensions(),
                (size, size)
            );
        }

        revert_last_launcher_icons(root).unwrap();
        assert_eq!(fs::read(&target).unwrap(), original_icon);
    }

    #[test]
    fn windows_icon_preview_skips_custom_runner_reference() {
        let project = project_with_windows();
        let root = project.path();
        fs::write(
            root.join("windows/runner/Runner.rc"),
            "IDI_APP_ICON ICON \"resources\\\\custom.ico\"\n",
        )
        .unwrap();
        let source = source_png(root, 1024, 1024);

        let plan = preview_launcher_icon_plan(root, &source, true).unwrap();

        assert!(plan.details().contains("Runner.rc does not reference"));
        assert!(
            !plan
                .files
                .iter()
                .any(|file| file.relative_path == Path::new(WINDOWS_ICON_PATH))
        );
    }

    #[test]
    fn windows_icon_apply_refuses_a_runner_change_after_preview() {
        let project = project_with_windows();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let target = root.join(WINDOWS_ICON_PATH);
        let original_icon = fs::read(&target).unwrap();
        let plan = preview_launcher_icon_plan(root, &source, true).unwrap();
        fs::write(
            root.join("windows/runner/Runner.rc"),
            "IDI_APP_ICON ICON \"resources\\\\custom.ico\"\n",
        )
        .unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("Runner.rc does not reference"));
        assert_eq!(fs::read(&target).unwrap(), original_icon);
        assert!(!root.join(BACKUP_METADATA).exists());
    }

    #[test]
    fn windows_icon_revert_refuses_a_runner_change_after_apply() {
        let project = project_with_windows();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let target = root.join(WINDOWS_ICON_PATH);
        preview_launcher_icon_plan(root, &source, true)
            .unwrap()
            .apply()
            .unwrap();
        let generated_icon = fs::read(&target).unwrap();
        fs::write(
            root.join("windows/runner/Runner.rc"),
            "IDI_APP_ICON ICON \"resources\\\\custom.ico\"\n",
        )
        .unwrap();

        let error = revert_last_launcher_icons(root).unwrap_err();

        assert!(error.contains("Runner.rc does not reference"));
        assert_eq!(fs::read(&target).unwrap(), generated_icon);
    }

    #[test]
    fn version_four_icon_backup_stays_revertible_without_windows_flag() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        preview_launcher_icon_plan(root, &source, true)
            .unwrap()
            .apply()
            .unwrap();
        let metadata_path = root.join(BACKUP_METADATA);
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(&metadata_path).unwrap()).unwrap();
        metadata["version"] = 4.into();
        metadata.as_object_mut().unwrap().remove("windows_outputs");
        fs::write(&metadata_path, serde_json::to_vec(&metadata).unwrap()).unwrap();

        revert_last_launcher_icons(root).unwrap();

        assert!(
            OUTPUTS
                .iter()
                .all(|(density, _)| !output_path(root, density).exists())
        );
    }

    #[test]
    fn apple_template_catalog_outputs_are_previewed_without_rewriting_catalogs() {
        let project = project_with_apple();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let ios_contents = fs::read(
            root.join("ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json"),
        )
        .unwrap();
        let macos_contents =
            fs::read(root.join(
                "macos/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json",
            ))
            .unwrap();

        let plan = preview_android_icon_plan(root, &source).unwrap();

        assert_eq!(plan.files.len(), 33);
        assert_eq!(
            plan.files
                .iter()
                .filter(|file| file.relative_path.starts_with("ios/"))
                .count(),
            15
        );
        assert_eq!(
            plan.files
                .iter()
                .filter(|file| file.relative_path.starts_with("macos/"))
                .count(),
            7
        );
        for (filename, points, scale, _) in IOS_ICON_CATALOG {
            let size = (points.split_once('x').unwrap().0.parse::<f64>().unwrap()
                * scale.strip_suffix('x').unwrap().parse::<f64>().unwrap())
                as u32;
            let path = Path::new(IOS_APPICON_SET).join(filename);
            let file = plan
                .files
                .iter()
                .find(|file| file.relative_path == path)
                .unwrap();
            assert_eq!(
                image::load_from_memory(&file.after).unwrap().dimensions(),
                (size, size),
                "incorrect catalog-derived dimensions for {}",
                path.display()
            );
        }
        for (filename, points, scale, _) in MACOS_ICON_CATALOG {
            let size = (points.split_once('x').unwrap().0.parse::<f64>().unwrap()
                * scale.strip_suffix('x').unwrap().parse::<f64>().unwrap())
                as u32;
            let path = Path::new(MACOS_APPICON_SET).join(filename);
            let file = plan
                .files
                .iter()
                .find(|file| file.relative_path == path)
                .unwrap();
            assert_eq!(
                image::load_from_memory(&file.after).unwrap().dimensions(),
                (size, size),
                "incorrect catalog-derived dimensions for {}",
                path.display()
            );
        }
        for (path, dimensions) in [
            (
                "ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-83.5x83.5@2x.png",
                167,
            ),
            (
                "ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-1024x1024@1x.png",
                1024,
            ),
            (
                "macos/Runner/Assets.xcassets/AppIcon.appiconset/app_icon_16.png",
                16,
            ),
            (
                "macos/Runner/Assets.xcassets/AppIcon.appiconset/app_icon_1024.png",
                1024,
            ),
        ] {
            let file = plan
                .files
                .iter()
                .find(|file| file.relative_path.as_path() == Path::new(path))
                .unwrap();
            assert_eq!(
                image::load_from_memory(&file.after).unwrap().dimensions(),
                (dimensions, dimensions),
                "incorrect dimensions for {path}"
            );
            assert!(!root.join(path).exists());
        }
        assert_eq!(
            fs::read(root.join(
                "ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json"
            ))
            .unwrap(),
            ios_contents
        );
        assert_eq!(
            fs::read(root.join(
                "macos/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json"
            ))
            .unwrap(),
            macos_contents
        );
    }

    #[test]
    fn custom_apple_catalog_is_skipped_without_blocking_android_outputs() {
        let project = project_with_apple();
        let root = project.path();
        let catalog =
            root.join("ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json");
        let contents = fs::read_to_string(&catalog).unwrap();
        fs::write(
            &catalog,
            contents.replace("Icon-App-20x20@2x.png", "custom-app-icon.png"),
        )
        .unwrap();
        let source = source_png(root, 1024, 1024);

        let plan = preview_android_icon_plan(root, &source).unwrap();

        assert_eq!(plan.files.len(), 18);
        assert!(plan.details().contains("custom iOS AppIcon catalog"));
        assert!(
            plan.files
                .iter()
                .all(|file| !file.relative_path.starts_with("ios/"))
        );
    }

    #[test]
    fn custom_apple_build_setting_skips_only_that_platform() {
        let project = project_with_apple();
        let root = project.path();
        let settings_path = root.join("ios/Runner.xcodeproj/project.pbxproj");
        let settings = fs::read_to_string(&settings_path).unwrap();
        fs::write(
            &settings_path,
            settings.replace("= AppIcon;", "= CustomAppIcon;"),
        )
        .unwrap();
        let source = source_png(root, 1024, 1024);

        let plan = preview_android_icon_plan(root, &source).unwrap();

        assert_eq!(plan.files.len(), 18);
        assert!(
            plan.details()
                .contains("Runner does not select the standard AppIcon catalog")
        );
        assert!(
            plan.files
                .iter()
                .all(|file| !file.relative_path.starts_with("ios/"))
        );
        assert!(
            plan.files
                .iter()
                .any(|file| file.relative_path.starts_with("macos/"))
        );
    }

    #[test]
    fn unsafe_apple_output_skips_that_platform_without_blocking_others() {
        let project = project_with_apple();
        let root = project.path();
        let unsafe_output = root.join(
            "ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-20x20@2x.png",
        );
        fs::create_dir(&unsafe_output).unwrap();
        let source = source_png(root, 1024, 1024);

        let plan = preview_android_icon_plan(root, &source).unwrap();

        assert_eq!(plan.files.len(), 18);
        assert!(plan.details().contains("iOS icon generation skipped because an AppIcon output could not be inspected"));
        assert!(unsafe_output.is_dir());
        assert!(
            plan.files
                .iter()
                .all(|file| !file.relative_path.starts_with("ios/"))
        );
        assert!(
            plan.files
                .iter()
                .any(|file| file.relative_path.starts_with("macos/"))
        );
    }

    #[test]
    fn apply_refuses_apple_catalog_changes_after_preview() {
        let project = project_with_apple();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let plan = preview_android_icon_plan(root, &source).unwrap();
        let catalog =
            root.join("ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json");
        let contents = fs::read_to_string(&catalog).unwrap();
        fs::write(
            &catalog,
            contents.replace("\"author\": \"xcode\"", "\"author\": \"custom\""),
        )
        .unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("iOS AppIcon catalog changed after the preview"));
        assert!(!output_path(root, "mipmap-mdpi").exists());
        assert!(!root
            .join("ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-20x20@2x.png")
            .exists());
    }

    #[test]
    fn apply_and_revert_restore_apple_icons_and_preserve_catalog_bytes() {
        let project = project_with_apple();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let existing_icon = root.join(
            "ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-20x20@2x.png",
        );
        let original_icon = b"previous iOS icon";
        fs::write(&existing_icon, original_icon).unwrap();
        let contents_path =
            root.join("ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json");
        let original_contents = fs::read(&contents_path).unwrap();

        preview_android_icon_plan(root, &source)
            .unwrap()
            .apply()
            .unwrap();

        assert_eq!(image::image_dimensions(&existing_icon).unwrap(), (40, 40));
        assert!(
            root.join(
                "macos/Runner/Assets.xcassets/AppIcon.appiconset/app_icon_1024.png"
            )
            .exists()
        );
        revert_last_android_icons(root).unwrap();

        assert_eq!(fs::read(existing_icon).unwrap(), original_icon);
        assert_eq!(fs::read(contents_path).unwrap(), original_contents);
        assert!(!root
            .join("ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-1024x1024@1x.png")
            .exists());
        assert!(!root
            .join("macos/Runner/Assets.xcassets/AppIcon.appiconset/app_icon_1024.png")
            .exists());
    }

    #[test]
    fn revert_refuses_to_overwrite_an_edited_apple_icon() {
        let project = project_with_apple();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        preview_android_icon_plan(root, &source)
            .unwrap()
            .apply()
            .unwrap();
        let changed_icon = root.join(
            "ios/Runner/Assets.xcassets/AppIcon.appiconset/Icon-App-60x60@3x.png",
        );
        fs::write(&changed_icon, b"user edit").unwrap();

        let error = revert_last_android_icons(root).unwrap_err();

        assert!(error.contains("changed after icon generation"));
        assert_eq!(fs::read(changed_icon).unwrap(), b"user edit");
        assert!(output_path(root, "mipmap-mdpi").exists());
    }

    #[test]
    fn ios_only_project_can_preview_apple_icons_without_android_support() {
        let project = project_with_apple_only();
        let source = source_png(project.path(), 1024, 1024);

        let plan = preview_android_icon_plan(project.path(), &source);

        assert!(plan.is_ok(), "Apple-only project was rejected: {plan:?}");
        assert_eq!(plan.unwrap().files.len(), 15);
    }

    #[test]
    fn macos_only_project_can_preview_icons_without_android_support() {
        let project = tempfile::tempdir().unwrap();
        write_apple_catalog(project.path(), "macos", &MACOS_ICON_CATALOG);
        let source = source_png(project.path(), 1024, 1024);

        let plan = preview_launcher_icon_plan(project.path(), &source, true);

        assert!(plan.is_ok(), "macOS-only project was rejected: {plan:?}");
        assert_eq!(plan.unwrap().files.len(), 7);
    }

    #[test]
    fn ios_alpha_is_removed_by_default_and_can_be_preserved() {
        let project = project_with_apple_only();
        let source = alpha_source_png(project.path());
        let plan = preview_android_icon_plan(project.path(), &source).unwrap();
        let ios_icon = plan
            .files
            .iter()
            .find(|file| file.relative_path.ends_with("Icon-App-20x20@2x.png"))
            .unwrap();

        assert_eq!(
            image::load_from_memory(&ios_icon.after)
                .unwrap()
                .into_rgba8()
                .get_pixel(20, 20)
                .0[3],
            255
        );
        let preserved =
            preview_launcher_icon_plan(project.path(), &source, false).unwrap();
        let preserved_icon = preserved
            .files
            .iter()
            .find(|file| file.relative_path.ends_with("Icon-App-20x20@2x.png"))
            .unwrap();
        let preserved_alpha = image::load_from_memory(&preserved_icon.after)
            .unwrap()
            .into_rgba8()
            .get_pixel(20, 20)
            .0[3];
        assert!((127..=128).contains(&preserved_alpha));
        assert!(
            preserved
                .details()
                .contains("iOS icon transparency is preserved")
        );
    }

    fn source_png(directory: &Path, width: u32, height: u32) -> PathBuf {
        let path = directory.join("source.png");
        RgbaImage::from_pixel(width, height, Rgba([40, 100, 180, 255]))
            .save(&path)
            .unwrap();
        path
    }

    #[test]
    fn linux_hicolor_icons_are_previewed_and_reverted_without_runner_edits() {
        let project = project_with_linux();
        let source = source_png(project.path(), 600, 400);
        let cmake_path = project.path().join("linux/CMakeLists.txt");
        let original_cmake = fs::read(&cmake_path).unwrap();
        let paths = [
            "linux/icons/hicolor/48x48/apps/com.example.sparrow_probe.png",
            "linux/icons/hicolor/256x256/apps/com.example.sparrow_probe.png",
        ];

        let plan =
            preview_launcher_icon_plan(project.path(), &source, true).unwrap();

        assert_eq!(plan.files.len(), 3);
        assert!(plan.details().contains("manual Freedesktop installation"));
        for (path, size) in paths.into_iter().zip([48, 256]) {
            assert!(plan.details().contains(path));
            assert!(!project.path().join(path).exists());
            let image = image::load_from_memory(
                &plan
                    .files
                    .iter()
                    .find(|file| file.relative_path == Path::new(path))
                    .unwrap()
                    .after,
            )
            .unwrap();
            assert_eq!(image.dimensions(), (size, size));
        }

        let entry = project
            .path()
            .join("linux/icons/com.example.sparrow_probe.desktop");
        assert!(!entry.exists());
        assert!(plan.details().contains("+Exec=sparrow_probe"));
        assert!(plan.details().contains("+Icon=com.example.sparrow_probe"));
        plan.apply().unwrap();
        assert_eq!(
            fs::read_to_string(&entry).unwrap(),
            "[Desktop Entry]\nType=Application\nName=sparrow_probe\nExec=sparrow_probe\nTryExec=sparrow_probe\nIcon=com.example.sparrow_probe\nTerminal=false\n",
        );
        assert_eq!(fs::read(&cmake_path).unwrap(), original_cmake);
        assert!(paths.iter().all(|path| project.path().join(path).is_file()));

        revert_last_launcher_icons(project.path()).unwrap();

        assert_eq!(fs::read(&cmake_path).unwrap(), original_cmake);
        assert!(paths.iter().all(|path| !project.path().join(path).exists()));
        assert!(!entry.exists());
        assert!(!project.path().join("linux/icons").exists());
    }

    #[test]
    fn linux_application_id_changes_invalidate_icon_preview() {
        let project = project_with_linux();
        let source = source_png(project.path(), 1024, 1024);
        let plan =
            preview_launcher_icon_plan(project.path(), &source, true).unwrap();
        fs::write(
            project.path().join("linux/CMakeLists.txt"),
            "set(APPLICATION_ID \"com.example.changed\")\n",
        )
        .unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("changed after the preview"));
        assert!(
            !project
                .path()
                .join("linux/icons/hicolor/48x48/apps/com.example.sparrow_probe.png")
                .exists()
        );
    }

    #[test]
    fn linux_desktop_preview_tracks_the_binary_and_restores_an_existing_entry() {
        let project = project_with_linux();
        let root = project.path();
        let source = source_png(root, 64, 64);
        let cmake = root.join("linux/CMakeLists.txt");
        let original_cmake = fs::read(&cmake).unwrap();
        let entry = root.join("linux/icons/com.example.sparrow_probe.desktop");
        let original_entry =
            b"[Desktop Entry]\r\nName=My existing app\r\nExec=my-wrapper\r\n";
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        fs::write(&entry, original_entry).unwrap();
        let plan = preview_launcher_icon_plan(root, &source, true).unwrap();
        assert!(plan.details().contains("-Exec=my-wrapper"));
        assert!(plan.details().contains("+TryExec=sparrow_probe"));
        assert_eq!(fs::read(&entry).unwrap(), original_entry);

        fs::write(&cmake, "set(BINARY_NAME \"new_binary\")\nset(APPLICATION_ID \"com.example.sparrow_probe\")\n").unwrap();
        assert!(plan.apply().unwrap_err().contains("BINARY_NAME changed"));
        assert_eq!(fs::read(&entry).unwrap(), original_entry);
        fs::write(&cmake, original_cmake).unwrap();

        plan.apply().unwrap();
        assert!(
            fs::read_to_string(&entry)
                .unwrap()
                .contains("Exec=sparrow_probe")
        );
        let second_preview =
            preview_launcher_icon_plan(root, &source, true).unwrap();
        for (before, after) in plan.files.iter().zip(&second_preview.files) {
            assert_eq!(before.after, after.after);
        }
        revert_last_launcher_icons(root).unwrap();
        assert_eq!(fs::read(&entry).unwrap(), original_entry);
    }

    #[test]
    fn linux_icon_export_omits_the_desktop_entry_for_unsafe_or_ambiguous_settings() {
        let project = project_with_linux();
        let root = project.path();
        let source = source_png(root, 64, 64);
        for declarations in [
            "set(BINARY_NAME \"bad %U\")\nset(APPLICATION_ID \"com.example.app\")\n",
            "set(BINARY_NAME \"probe\")\nSET ( BINARY_NAME \"other\")\nset(APPLICATION_ID \"com.example.app\")\n",
            "set(BINARY_NAME \"probe\")\nset(APPLICATION_ID \"com.9example.app\")\n",
        ] {
            fs::write(root.join("linux/CMakeLists.txt"), declarations).unwrap();
            let plan = preview_launcher_icon_plan(root, &source, true).unwrap();
            assert_eq!(plan.files.len(), 2);
            assert!(plan.details().contains("one safe quoted BINARY_NAME"));
            assert!(plan.files.iter().all(|file| file.size.is_some()));
        }
    }

    #[test]
    fn linux_icon_revert_refuses_a_user_edited_export() {
        let project = project_with_linux();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        preview_launcher_icon_plan(root, &source, true)
            .unwrap()
            .apply()
            .unwrap();
        let edited = root
            .join("linux/icons/hicolor/48x48/apps/com.example.sparrow_probe.png");
        fs::write(&edited, b"user-edited icon").unwrap();

        let error = revert_last_launcher_icons(root).unwrap_err();

        assert!(error.contains("changed after icon generation"));
        assert_eq!(fs::read(&edited).unwrap(), b"user-edited icon");
        assert!(
            root.join(
                "linux/icons/hicolor/256x256/apps/com.example.sparrow_probe.png"
            )
            .is_file()
        );
    }

    #[test]
    fn unsafe_linux_application_ids_are_skipped() {
        let project = project_with_linux();
        fs::write(
            project.path().join("linux/CMakeLists.txt"),
            "set(APPLICATION_ID \"com.example/escape\")\n",
        )
        .unwrap();
        let source = source_png(project.path(), 1024, 1024);

        let error =
            preview_launcher_icon_plan(project.path(), &source, true).unwrap_err();

        assert!(error.contains("Linux icon export skipped"));
        assert!(!project.path().join("linux/icons").exists());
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
    fn standard_web_template_outputs_are_previewed_with_safe_maskable_icons() {
        let project = project_with_web();
        let source = source_png(project.path(), 1024, 1024);
        let plan = preview_android_icon_plan(project.path(), &source).unwrap();
        let web_paths = [
            "web/icons/Icon-192.png",
            "web/icons/Icon-512.png",
            "web/icons/Icon-maskable-192.png",
            "web/icons/Icon-maskable-512.png",
            "web/favicon.png",
        ];

        assert_eq!(plan.files.len(), 16);
        for path in web_paths {
            assert!(plan.details().contains(path), "preview should list {path}");
            assert!(!project.path().join(path).exists());
        }
        for file in plan
            .files
            .iter()
            .filter(|file| file.relative_path.starts_with("web"))
        {
            let image = image::load_from_memory(&file.after).unwrap().into_rgba8();
            assert_eq!(image.width(), image.height());
            if file.relative_path.ends_with("Icon-maskable-192.png") {
                assert_eq!(image.dimensions(), (192, 192));
                assert_eq!(image.get_pixel(0, 0).0, [1, 117, 194, 255]);
                assert_eq!(image.get_pixel(35, 96).0, [1, 117, 194, 255]);
                assert_eq!(image.get_pixel(50, 96).0, [40, 100, 180, 255]);
            } else if file.relative_path.ends_with("Icon-maskable-512.png") {
                assert_eq!(image.dimensions(), (512, 512));
                assert_eq!(image.get_pixel(0, 0).0, [1, 117, 194, 255]);
                assert_eq!(image.get_pixel(106, 256).0, [1, 117, 194, 255]);
                assert_eq!(image.get_pixel(125, 256).0, [40, 100, 180, 255]);
            } else if file.relative_path.ends_with("Icon-192.png") {
                assert_eq!(image.dimensions(), (192, 192));
            } else if file.relative_path.ends_with("Icon-512.png") {
                assert_eq!(image.dimensions(), (512, 512));
            } else {
                assert_eq!(image.dimensions(), (16, 16));
            }
        }
    }

    #[test]
    fn custom_web_icon_references_skip_web_outputs_without_blocking_android() {
        let project = project_with_web();
        let manifest_path = project.path().join("web/manifest.json");
        let original_manifest = fs::read_to_string(&manifest_path).unwrap();
        fs::write(
            &manifest_path,
            original_manifest.replace("icons/Icon-192.png", "icons/custom.png"),
        )
        .unwrap();
        let source = source_png(project.path(), 1024, 1024);

        let plan = preview_android_icon_plan(project.path(), &source).unwrap();

        assert_eq!(plan.files.len(), 11);
        assert!(plan.details().contains("Web icon generation skipped"));
        assert!(
            plan.files
                .iter()
                .all(|file| !file.relative_path.starts_with("web"))
        );
    }

    #[test]
    fn unsupported_web_background_skips_web_outputs_without_blocking_android() {
        let project = project_with_web();
        let manifest_path = project.path().join("web/manifest.json");
        let manifest = fs::read_to_string(&manifest_path).unwrap();
        fs::write(&manifest_path, manifest.replace("#0175C2", "white")).unwrap();
        let source = source_png(project.path(), 1024, 1024);

        let plan = preview_android_icon_plan(project.path(), &source).unwrap();

        assert_eq!(plan.files.len(), 11);
        assert!(
            plan.details()
                .contains("no supported opaque hex background_color")
        );
        assert!(
            plan.files
                .iter()
                .all(|file| !file.relative_path.starts_with("web"))
        );
    }

    #[test]
    fn apply_refuses_web_references_changed_after_preview() {
        let project = project_with_web();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let plan = preview_android_icon_plan(root, &source).unwrap();
        let index_path = root.join("web/index.html");
        let index = fs::read_to_string(&index_path).unwrap();
        fs::write(
            &index_path,
            index.replace("favicon.png", "custom-favicon.png"),
        )
        .unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("Web icon references or background changed"));
        assert!(!output_path(root, "mipmap-mdpi").exists());
        assert!(!root.join("web/icons/Icon-192.png").exists());
    }

    #[test]
    fn apply_refuses_web_background_changed_after_preview() {
        let project = project_with_web();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let plan = preview_android_icon_plan(root, &source).unwrap();
        let manifest_path = root.join("web/manifest.json");
        let manifest = fs::read_to_string(&manifest_path).unwrap();
        fs::write(&manifest_path, manifest.replace("#0175C2", "#FFFFFF")).unwrap();

        let error = plan.apply().unwrap_err();

        assert!(error.contains("Web icon references or background changed"));
        assert!(!output_path(root, "mipmap-mdpi").exists());
        assert!(!root.join("web/icons/Icon-192.png").exists());
    }

    #[test]
    fn apply_and_revert_restore_web_icon_files_and_existing_manifest_bytes() {
        let project = project_with_web();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        let existing_icon = root.join("web/icons/Icon-192.png");
        let original_icon = b"existing web icon";
        let original_manifest = fs::read(root.join("web/manifest.json")).unwrap();
        fs::write(&existing_icon, original_icon).unwrap();

        preview_android_icon_plan(root, &source)
            .unwrap()
            .apply()
            .unwrap();

        assert_eq!(image::image_dimensions(&existing_icon).unwrap(), (192, 192));
        assert!(root.join("web/icons/Icon-maskable-512.png").exists());
        assert!(root.join("web/favicon.png").exists());
        revert_last_android_icons(root).unwrap();

        assert_eq!(fs::read(existing_icon).unwrap(), original_icon);
        assert_eq!(
            fs::read(root.join("web/manifest.json")).unwrap(),
            original_manifest
        );
        assert!(!root.join("web/icons/Icon-512.png").exists());
        assert!(!root.join("web/icons/Icon-maskable-512.png").exists());
        assert!(!root.join("web/favicon.png").exists());
    }

    #[test]
    fn revert_refuses_to_overwrite_a_web_icon_changed_after_generation() {
        let project = project_with_web();
        let root = project.path();
        let source = source_png(root, 1024, 1024);
        preview_android_icon_plan(root, &source)
            .unwrap()
            .apply()
            .unwrap();
        let changed_icon = root.join("web/icons/Icon-512.png");
        fs::write(&changed_icon, b"user edit").unwrap();

        let error = revert_last_android_icons(root).unwrap_err();

        assert!(
            error.contains("web/icons/Icon-512.png changed after icon generation")
        );
        assert_eq!(fs::read(changed_icon).unwrap(), b"user edit");
        assert!(
            root.join("android/app/src/main/res/mipmap-mdpi/ic_launcher.png")
                .exists()
        );
    }

    #[test]
    fn launcher_selection_applies_and_reverts_only_selected_targets() {
        let project = project_with_web();
        let root = project.path();
        let source = source_png(root, 256, 256);
        assert!(LauncherTarget::Android.present(root));
        assert!(LauncherTarget::Web.present(root));
        assert!(!LauncherTarget::Windows.present(root));
        assert!(
            preview_launcher_icon_plan_for_targets(
                root,
                &source,
                true,
                &[],
                AndroidAdaptiveOptions::default()
            )
            .is_err()
        );
        let android =
            root.join("android/app/src/main/res/mipmap-mdpi/ic_launcher.png");
        std::fs::write(&android, b"existing Android icon").unwrap();
        let old_android = std::fs::read(&android).unwrap();
        let web = root.join("web/icons/Icon-192.png");
        let old_web = std::fs::read(&web).ok();

        let plan = preview_launcher_icon_plan_for_targets(
            root,
            &source,
            true,
            &[LauncherTarget::Web],
            AndroidAdaptiveOptions::default(),
        )
        .unwrap();
        assert_eq!(plan.files.len(), WEB_OUTPUTS.len());
        assert_eq!(
            plan.context_previews
                .iter()
                .map(|preview| preview.title)
                .collect::<Vec<_>>(),
            ["Web shortcut", "Browser tab"],
        );
        assert!(
            plan.files
                .iter()
                .all(|file| file.relative_path.starts_with("web"))
        );
        assert_eq!(std::fs::read(&web).ok(), old_web);
        plan.apply().unwrap();
        assert_ne!(std::fs::read(&web).ok(), old_web);
        assert_eq!(std::fs::read(&android).unwrap(), old_android);
        revert_last_launcher_icons(root).unwrap();
        assert_eq!(std::fs::read(&web).ok(), old_web);
        assert_eq!(std::fs::read(&android).unwrap(), old_android);
    }

    #[test]
    fn launcher_contexts_use_planned_artwork_for_each_supported_target() {
        let project = project_with_web();
        let root = project.path();
        write_apple_catalog(root, "ios", &IOS_ICON_CATALOG);
        write_apple_catalog(root, "macos", &MACOS_ICON_CATALOG);
        fs::create_dir_all(root.join("windows/runner/resources")).unwrap();
        fs::write(
            root.join("windows/runner/Runner.rc"),
            "IDI_APP_ICON ICON \"resources\\app_icon.ico\"\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("linux")).unwrap();
        fs::write(
            root.join("linux/CMakeLists.txt"),
            "set(APPLICATION_ID \"dev.sparrow.preview\")\n",
        )
        .unwrap();
        let source = root.join("preview.png");
        RgbaImage::from_pixel(64, 64, Rgba([40, 100, 180, 128]))
            .save(&source)
            .unwrap();

        let plan = preview_launcher_icon_plan_for_targets(
            root,
            &source,
            true,
            &LauncherTarget::ALL,
            AndroidAdaptiveOptions {
                monochrome: AndroidMonochrome::Derived,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(plan.context_previews.len(), 8);
        let context = |title| {
            let preview = plan
                .context_previews
                .iter()
                .find(|preview| preview.title == title)
                .unwrap();
            (
                preview.context,
                image::load_from_memory(&preview.artwork)
                    .unwrap()
                    .into_rgba8(),
            )
        };
        for (title, mask_target) in [
            ("Android Home Screen", "Android adaptive"),
            (
                "Android Home Screen · Themed",
                "Android themed (sample colors)",
            ),
            ("Web shortcut", "Web maskable"),
        ] {
            let (surface, pixels) = context(title);
            assert_eq!(surface, LauncherContext::HomeScreen);
            let mask = plan
                .mask_previews
                .iter()
                .find(|row| row.target == mask_target)
                .unwrap()
                .samples
                .iter()
                .find(|(shape, _)| *shape == "Circle")
                .unwrap();
            assert_eq!(
                pixels,
                image::load_from_memory(&mask.1).unwrap().into_rgba8()
            );
        }

        let (surface, ios) = context("iOS Home Screen");
        assert_eq!(surface, LauncherContext::HomeScreen);
        assert_eq!(ios.get_pixel(0, 0)[3], 0);
        assert_eq!(ios.get_pixel(32, 32)[3], 255);
        for title in ["macOS launcher", "Windows launcher", "Linux launcher"] {
            let (surface, pixels) = context(title);
            assert_eq!(surface, LauncherContext::Desktop);
            assert_eq!(pixels.dimensions(), (64, 64));
            assert_eq!(*pixels.get_pixel(32, 32), Rgba([40, 100, 180, 128]));
        }
        let (surface, favicon) = context("Browser tab");
        assert_eq!(surface, LauncherContext::BrowserTab);
        assert_eq!(favicon.dimensions(), (16, 16));
        let file = plan
            .files
            .iter()
            .find(|file| file.relative_path == Path::new("web/favicon.png"))
            .unwrap();
        assert_eq!(
            favicon,
            image::load_from_memory(&file.after).unwrap().into_rgba8()
        );
        assert!(!root.join(ADAPTIVE_XML_PATH).exists());
    }

    #[test]
    fn mask_previews_use_generated_adaptive_and_web_artwork() {
        let project = project_with_web();
        let source = source_png(project.path(), 256, 256);
        let plan = preview_android_icon_plan(project.path(), &source).unwrap();

        assert_eq!(
            plan.mask_previews
                .iter()
                .map(|preview| preview.target)
                .collect::<Vec<_>>(),
            ["Android adaptive", "Web maskable"]
        );
        for preview in plan.mask_previews {
            let sample = |index: usize| {
                image::load_from_memory(&preview.samples[index].1)
                    .unwrap()
                    .into_rgba8()
            };
            let square = sample(0);
            assert_eq!(square.dimensions(), (64, 64));
            assert_eq!(square.get_pixel(0, 0)[3], 255);
            assert_eq!(*square.get_pixel(32, 32), Rgba([40, 100, 180, 255]));
            for index in 1..=3 {
                let masked = sample(index);
                assert_eq!(masked.get_pixel(0, 0)[3], 0);
                assert_eq!(masked.get_pixel(32, 32), square.get_pixel(32, 32));
            }
        }
    }

    #[test]
    fn android_themed_icons_preserve_alpha_and_revert_all_density_outputs() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 64, 64);
        let custom = root.join("silhouette.png");
        RgbaImage::from_pixel(64, 64, Rgba([25, 95, 185, 128]))
            .save(&custom)
            .unwrap();
        let previous_layer = root
            .join("android/app/src/main/res/mipmap-mdpi")
            .join(MONOCHROME_FILENAME);
        fs::write(&previous_layer, b"previous mdpi layer").unwrap();

        let preview = |mode| {
            preview_launcher_icon_plan_for_targets(
                root,
                &source,
                true,
                &[LauncherTarget::Android],
                AndroidAdaptiveOptions {
                    monochrome: mode,
                    ..Default::default()
                },
            )
            .unwrap()
        };

        let derived = preview(AndroidMonochrome::Derived);
        assert!(
            derived
                .warnings
                .iter()
                .any(|warning| warning.contains("opaque"))
        );
        let plan = preview(AndroidMonochrome::Custom(&custom));
        assert!(
            plan.mask_previews
                .iter()
                .any(|preview| preview.target.starts_with("Android themed"))
        );
        for (density, size, _) in ADAPTIVE_OUTPUTS {
            let path = Path::new("android/app/src/main/res")
                .join(density)
                .join(MONOCHROME_FILENAME);
            let layer = plan
                .files
                .iter()
                .find(|file| file.relative_path == path)
                .unwrap();
            let pixels = image::load_from_memory(&layer.after).unwrap().into_rgba8();
            assert_eq!(pixels.dimensions(), (size, size));
            assert_eq!(pixels.get_pixel(0, 0)[3], 0);
            assert_eq!(
                *pixels.get_pixel(size / 2, size / 2),
                Rgba([255, 255, 255, 128])
            );
            let derived_layer = derived
                .files
                .iter()
                .find(|file| file.relative_path == path)
                .unwrap();
            let derived_pixels = image::load_from_memory(&derived_layer.after)
                .unwrap()
                .into_rgba8();
            assert_eq!(derived_pixels.get_pixel(size / 2, size / 2)[3], 255);
        }

        let xml_path = root.join(ADAPTIVE_XML_PATH);
        assert!(!xml_path.exists());
        assert_eq!(fs::read(&previous_layer).unwrap(), b"previous mdpi layer");
        plan.apply().unwrap();
        let xml = fs::read_to_string(&xml_path).unwrap();
        let document = roxmltree::Document::parse(&xml).unwrap();
        let monochrome = document
            .root_element()
            .children()
            .find(|node| node.has_tag_name("monochrome"))
            .unwrap();
        assert_eq!(
            monochrome.attribute((ANDROID_NS, "drawable")),
            Some("@mipmap/ic_launcher_monochrome")
        );
        let repeated = preview(AndroidMonochrome::Custom(&custom));
        for (original, repeat) in plan.files.iter().zip(&repeated.files) {
            assert_eq!(repeat.relative_path, original.relative_path);
            assert_eq!(repeat.after, original.after);
        }

        revert_last_launcher_icons(root).unwrap();
        assert_eq!(fs::read(&previous_layer).unwrap(), b"previous mdpi layer");
        assert!(!xml_path.exists());
        for file in plan.files.iter().filter(|file| file.before.is_none()) {
            assert!(!root.join(&file.relative_path).exists());
        }
    }

    #[test]
    fn custom_adaptive_layers_preserve_other_outputs_and_revert() {
        let project = project();
        let root = project.path();
        let source = source_png(root, 64, 64);
        let foreground = root.join("foreground.png");
        RgbaImage::from_pixel(64, 64, Rgba([14, 110, 210, 128]))
            .save(&foreground)
            .unwrap();
        let background = root.join("background.png");
        RgbaImage::from_pixel(64, 32, Rgba([37, 100, 180, 255]))
            .save(&background)
            .unwrap();
        let background_path = root
            .join("android/app/src/main/res/mipmap-mdpi")
            .join(ANDROID_BACKGROUND_FILENAME);
        fs::write(&background_path, b"previous background bytes").unwrap();

        let preview = |adaptive| {
            preview_launcher_icon_plan_for_targets(
                root,
                &source,
                true,
                &[LauncherTarget::Android],
                adaptive,
            )
        };
        let plan = preview(AndroidAdaptiveOptions {
            foreground: Some(&foreground),
            background: Some(&background),
            background_color: "#182fd3",
            monochrome: AndroidMonochrome::Derived,
        })
        .unwrap();
        let pixels = |density: &str, filename: &str| {
            let path = Path::new("android/app/src/main/res")
                .join(density)
                .join(filename);
            let file = plan
                .files
                .iter()
                .find(|file| file.relative_path == path)
                .unwrap();
            image::load_from_memory(&file.after).unwrap().into_rgba8()
        };
        for (density, size, _) in ADAPTIVE_OUTPUTS {
            let foreground = pixels(density, "ic_launcher_foreground.png");
            let background = pixels(density, ANDROID_BACKGROUND_FILENAME);
            let monochrome = pixels(density, MONOCHROME_FILENAME);
            let center = size / 2;
            assert_eq!(foreground.dimensions(), (size, size));
            assert_eq!(background.dimensions(), (size, size));
            assert_eq!(monochrome.dimensions(), (size, size));
            assert_eq!(foreground.get_pixel(0, 0)[3], 0);
            assert_eq!(
                *foreground.get_pixel(center, center),
                Rgba([14, 110, 210, 128])
            );
            assert_eq!(
                *background.get_pixel(center, center),
                Rgba([37, 100, 180, 255])
            );
            assert_eq!(*background.get_pixel(0, 0), Rgba([24, 47, 211, 255]));
            assert_eq!(
                *monochrome.get_pixel(center, center),
                Rgba([255, 255, 255, 128])
            );
        }
        let legacy = pixels("mipmap-mdpi", "ic_launcher.png");
        assert_eq!(*legacy.get_pixel(24, 24), Rgba([40, 100, 180, 255]));
        let sample = image::load_from_memory(&plan.mask_previews[0].samples[0].1)
            .unwrap()
            .into_rgba8();
        assert_eq!(*sample.get_pixel(0, 0), Rgba([24, 47, 211, 255]));
        assert_ne!(sample.get_pixel(32, 32), sample.get_pixel(0, 0));

        let color_only = preview(AndroidAdaptiveOptions {
            background_color: "#182FD3",
            ..Default::default()
        })
        .unwrap();
        let solid = color_only
            .files
            .iter()
            .find(|file| {
                file.relative_path.ends_with(
                    Path::new("mipmap-mdpi").join(ANDROID_BACKGROUND_FILENAME),
                )
            })
            .unwrap();
        let solid = image::load_from_memory(&solid.after).unwrap().into_rgba8();
        assert!(
            solid
                .pixels()
                .all(|pixel| *pixel == Rgba([24, 47, 211, 255]))
        );
        let invalid = preview(AndroidAdaptiveOptions {
            background_color: "#aébcd",
            ..Default::default()
        })
        .unwrap_err();
        assert!(invalid.contains("#RRGGBB"));

        let xml_path = root.join(ADAPTIVE_XML_PATH);
        assert!(!xml_path.exists());
        assert_eq!(
            fs::read(&background_path).unwrap(),
            b"previous background bytes"
        );
        plan.apply().unwrap();
        let xml = fs::read_to_string(&xml_path).unwrap();
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let background = doc
            .root_element()
            .children()
            .find(|node| node.has_tag_name("background"))
            .unwrap();
        assert_eq!(
            background.attribute((ANDROID_NS, "drawable")),
            Some("@mipmap/ic_launcher_background")
        );
        revert_last_launcher_icons(root).unwrap();
        assert_eq!(
            fs::read(&background_path).unwrap(),
            b"previous background bytes"
        );
        for file in plan.files.iter().filter(|file| file.before.is_none()) {
            assert!(!root.join(&file.relative_path).exists());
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

    #[test]
    fn android_web_backup_versions_two_and_three_remain_supported() {
        for (version, web_outputs) in [(2, false), (3, false), (3, true)] {
            let mut paths = OUTPUTS
                .iter()
                .map(|(density, _)| {
                    PathBuf::from("android/app/src/main/res")
                        .join(density)
                        .join("ic_launcher.png")
                })
                .collect::<Vec<_>>();
            paths.extend(ADAPTIVE_OUTPUTS.iter().map(|(density, _, _)| {
                PathBuf::from("android/app/src/main/res")
                    .join(density)
                    .join("ic_launcher_foreground.png")
            }));
            paths.push(PathBuf::from(ADAPTIVE_XML_PATH));
            if web_outputs {
                paths.extend(
                    WEB_OUTPUTS.iter().map(|(path, _, _)| PathBuf::from(path)),
                );
            }
            let files = paths
                .iter()
                .enumerate()
                .map(|(index, path)| BackupEntry {
                    relative_path: path_to_manifest(path),
                    backup_file: format!("before-{index}.bin"),
                    had_previous: true,
                    generated_sha256: "0".repeat(64),
                    deleted: false,
                })
                .collect();
            let mut created_directories = vec![ADAPTIVE_DIRECTORY.to_string()];
            if web_outputs {
                created_directories.push(WEB_ICON_DIRECTORY.to_string());
            }
            let metadata = BackupMetadata {
                version,
                backup_id: "old-format".into(),
                reverted: false,
                files,
                created_directories,
                android_outputs: false,
                android_monochrome: false,
                android_background: false,
                ios_outputs: false,
                macos_outputs: false,
                web_outputs,
                windows_outputs: false,
                linux_application_id: None,
                linux_desktop_entry: false,
            };

            assert!(
                validate_backup_entries(&metadata).is_ok(),
                "version {version}"
            );
        }
    }
}
