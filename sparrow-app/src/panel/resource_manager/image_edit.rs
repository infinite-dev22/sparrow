//! Bounded raster edits using the shared Resource Manager transaction.

use super::{
    AssetImportUndo, apply_asset_project_changes, asset_import_backup_id,
    manifest_diff,
    project_changes::{ProjectFileChange, safe_project_path},
    register_asset, resolution_variant,
};
use image::{
    DynamicImage, ImageFormat,
    imageops::FilterType,
    io::{Limits, Reader},
};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

const MAX_EDGE: u32 = 8192;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_INPUT: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Resize,
    Crop,
    RotateClockwise,
    RotateCounterclockwise,
    FlipHorizontal,
    FlipVertical,
    Png,
    Jpeg,
    Webp,
    Double,
    Triple,
}

impl Edit {
    pub(super) const ALL: [Self; 11] = [
        Self::Resize,
        Self::Crop,
        Self::RotateClockwise,
        Self::RotateCounterclockwise,
        Self::FlipHorizontal,
        Self::FlipVertical,
        Self::Png,
        Self::Jpeg,
        Self::Webp,
        Self::Double,
        Self::Triple,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Resize => "Resize",
            Self::Crop => "Crop",
            Self::RotateClockwise => "Rotate 90° clockwise",
            Self::RotateCounterclockwise => "Rotate 90° counterclockwise",
            Self::FlipHorizontal => "Flip horizontally",
            Self::FlipVertical => "Flip vertically",
            Self::Png => "Convert to PNG",
            Self::Jpeg => "Convert to JPEG",
            Self::Webp => "Convert to WebP",
            Self::Double => "Generate 2.0x variant",
            Self::Triple => "Generate 3.0x variant",
        }
    }

    pub(super) fn hint(self) -> &'static str {
        match self {
            Self::Resize => "Width, height in pixels",
            Self::Crop => "Left, top, width, height in pixels",
            _ => "",
        }
    }
}

pub(super) struct ImagePlan {
    root: PathBuf,
    source: PathBuf,
    source_bytes: Vec<u8>,
    changes: Vec<ProjectFileChange>,
    preview: (Vec<u8>, u32, u32),
    details: String,
}

impl ImagePlan {
    pub(super) fn details(&self) -> &str {
        &self.details
    }

    pub(super) fn thumbnail(&self) -> (Vec<u8>, u32, u32) {
        self.preview.clone()
    }

    pub(super) fn affected_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        std::iter::once(self.root.join(&self.source)).chain(
            self.changes
                .iter()
                .map(|change| self.root.join(&change.relative_path)),
        )
    }

    pub(super) fn changes_pubspec(&self) -> bool {
        self.changes
            .iter()
            .any(|change| change.relative_path == Path::new("pubspec.yaml"))
    }

    pub(super) fn apply(&self) -> Result<AssetImportUndo, String> {
        apply_asset_project_changes(
            &self.root,
            asset_import_backup_id(),
            &self.changes,
            self.changes_pubspec(),
            || {
                let source = safe_project_path(&self.root, &self.source)?;
                if read_image_bytes(&source)? != self.source_bytes {
                    return Err(
                        "The source image changed after Preview. Preview again."
                            .into(),
                    );
                }
                Ok(())
            },
        )
    }
}

fn read_image_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_INPUT {
        return Err("Choose a regular image file of at most 32 MiB.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_INPUT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read the image: {e}"))?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err("The image exceeds 32 MiB.".into());
    }
    Ok(bytes)
}

fn check_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0
        || height == 0
        || width > MAX_EDGE
        || height > MAX_EDGE
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err("Use positive dimensions up to 8192 pixels per edge and 16 megapixels total.".into());
    }
    Ok(())
}

pub(super) fn supported_format(path: &Path) -> Option<ImageFormat> {
    ImageFormat::from_path(path).ok().filter(|format| {
        matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        )
    })
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, format)
        .map_err(|e| format!("Could not encode image: {e}"))?;
    Ok(output.into_inner())
}

pub(super) fn preview(
    root: &Path,
    path: &Path,
    edit: Edit,
    arguments: &str,
) -> Result<ImagePlan, String> {
    let source = path
        .strip_prefix(root)
        .map_err(|_| "Choose an image in the open project.")?;
    if !source.starts_with("assets") {
        return Err("Choose a raster image under assets/.".into());
    }
    let parent = source.parent().ok_or("The image has no parent folder.")?;
    if resolution_variant(source).is_some() {
        return Err("Select the base image to edit this resolution group.".into());
    }
    let format =
        supported_format(source).ok_or("Choose a PNG, JPEG, or WebP image.")?;
    let absolute = safe_project_path(root, source)?;
    let bytes = read_image_bytes(&absolute)?;
    let reader = || {
        Reader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())
    };
    let mut decoder = reader()?;
    if decoder.format() != Some(format) {
        return Err("The source image format does not match its extension.".into());
    }
    let (width, height) = reader()?.into_dimensions().map_err(|e| e.to_string())?;
    check_dimensions(width, height)?;
    let animated = match format {
        ImageFormat::Png => image::codecs::png::PngDecoder::new(Cursor::new(&bytes))
            .and_then(|decoder| decoder.is_apng()),
        ImageFormat::WebP => {
            image::codecs::webp::WebPDecoder::new(Cursor::new(&bytes))
                .map(|decoder| decoder.has_animation())
        }
        _ => Ok(false),
    }
    .map_err(|e| e.to_string())?;
    if animated {
        return Err("Animated images cannot be edited here.".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    decoder.limits(limits);
    let original = decoder.decode().map_err(|e| e.to_string())?;

    let mut output_format = format;
    let mut destination = source.to_path_buf();
    let output = match edit {
        Edit::Resize | Edit::Crop => {
            let values = arguments.split(',').map(|part| part.trim().parse::<u32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "Enter the requested pixel values as comma-separated whole numbers.")?;
            match (edit, values.as_slice()) {
                (Edit::Resize, &[w, h]) => {
                    check_dimensions(w, h)?;
                    original.resize_exact(w, h, FilterType::Lanczos3)
                }
                (Edit::Crop, &[x, y, w, h]) => {
                    check_dimensions(w, h)?;
                    if x > width || y > height || w > width - x || h > height - y {
                        return Err(
                            "The crop must fit entirely inside the source image."
                                .into(),
                        );
                    }
                    original.crop_imm(x, y, w, h)
                }
                _ => return Err(edit.hint().into()),
            }
        }
        Edit::RotateClockwise => original.rotate90(),
        Edit::RotateCounterclockwise => original.rotate270(),
        Edit::FlipHorizontal => original.fliph(),
        Edit::FlipVertical => original.flipv(),
        Edit::Double | Edit::Triple => {
            let (scale, directory) = if edit == Edit::Double {
                (2, "2.0x")
            } else {
                (3, "3.0x")
            };
            let (w, h) = (width * scale, height * scale);
            check_dimensions(w, h)?;
            destination = parent
                .join(directory)
                .join(source.file_name().ok_or("Missing image name.")?);
            original.resize_exact(w, h, FilterType::Lanczos3)
        }
        Edit::Png | Edit::Jpeg | Edit::Webp => {
            let (extension, selected) = match edit {
                Edit::Png => ("png", ImageFormat::Png),
                Edit::Jpeg => ("jpg", ImageFormat::Jpeg),
                _ => ("webp", ImageFormat::WebP),
            };
            if format == selected {
                return Err("The image is already in that format.".into());
            }
            output_format = selected;
            destination.set_extension(extension);
            original
        }
    };

    let before = if destination == source {
        Some(bytes.clone())
    } else {
        let target = safe_project_path(root, &destination)?;
        match target.symlink_metadata() {
            Ok(_) => {
                return Err(format!("{} already exists.", destination.display()));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("Could not inspect the destination: {error}"));
            }
        }
        None
    };
    let (out_width, out_height) = (output.width(), output.height());
    // JPEG has no alpha channel. Composite transparent pixels over white.
    let output = if output_format == ImageFormat::Jpeg {
        let pixels = output.to_rgba8();
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(
            out_width,
            out_height,
            |x, y| {
                let [r, g, b, alpha] = pixels.get_pixel(x, y).0;
                let a = u32::from(alpha);
                image::Rgb([r, g, b].map(|c| {
                    ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8
                }))
            },
        ))
    } else {
        output
    };
    let thumbnail = output.thumbnail(144, 144);
    let preview = (
        encode(&thumbnail, ImageFormat::Png)?,
        thumbnail.width(),
        thumbnail.height(),
    );
    let after = encode(&output, output_format)?;
    let mut details = format!(
        "{}\n{} × {} → {} × {} px · {} bytes\n{}",
        edit.label(),
        width,
        height,
        out_width,
        out_height,
        after.len(),
        destination.display()
    );
    if output_format == ImageFormat::Jpeg {
        details.push_str("\nJPEG uses lossy compression and a white background for transparent pixels.");
    }
    details.push_str("\nImage metadata is not retained.");
    let mut changes = vec![ProjectFileChange {
        relative_path: destination.clone(),
        before,
        after,
        delete: false,
    }];
    if output_format != format {
        let manifest = PathBuf::from("pubspec.yaml");
        let path = safe_project_path(root, &manifest)?;
        let original = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let asset = destination
            .to_str()
            .ok_or("The output path is not UTF-8.")?
            .replace('\\', "/");
        let updated = register_asset(&original, &asset)?;
        if updated != original {
            let patch = manifest_diff(&original, &updated);
            details.push_str(&format!("\n\n{patch}"));
            changes.push(ProjectFileChange {
                relative_path: manifest,
                before: Some(original.into_bytes()),
                after: updated.into_bytes(),
                delete: false,
            });
        }
    }
    Ok(ImagePlan {
        root: root.to_path_buf(),
        source: source.to_path_buf(),
        source_bytes: bytes,
        changes,
        preview,
        details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GenericImageView, Rgba};

    const MANIFEST: &str = "name: sample\nflutter:\n    assets:\n      # Keep this\n      - assets/logo.png\n";

    fn fixture() -> (tempfile::TempDir, PathBuf, Vec<u8>) {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("assets/logo.png");
        std::fs::create_dir(source.parent().unwrap()).unwrap();
        let image =
            DynamicImage::ImageRgba8(image::RgbaImage::from_fn(3, 2, |x, y| {
                Rgba([x as u8 * 90, y as u8 * 90, 0, 255])
            }));
        let original = encode(&image, ImageFormat::Png).unwrap();
        std::fs::write(&source, &original).unwrap();
        std::fs::write(root.path().join("pubspec.yaml"), MANIFEST).unwrap();
        (root, source, original)
    }

    #[test]
    fn image_edit_geometry_and_undo() {
        let (root, source, original) = fixture();
        for (op, args, dimensions, first_pixel) in [
            (Edit::Resize, "6,4", (6, 4), None),
            (Edit::Crop, "1,0,2,1", (2, 1), Some([90, 0, 0, 255])),
            (Edit::RotateClockwise, "", (2, 3), Some([0, 90, 0, 255])),
            (
                Edit::RotateCounterclockwise,
                "",
                (2, 3),
                Some([180, 0, 0, 255]),
            ),
            (Edit::FlipHorizontal, "", (3, 2), Some([180, 0, 0, 255])),
            (Edit::FlipVertical, "", (3, 2), Some([0, 90, 0, 255])),
        ] {
            let plan = preview(root.path(), &source, op, args).unwrap();
            assert_eq!(std::fs::read(&source).unwrap(), original);
            let undo = plan.apply().unwrap();
            let edited = image::open(&source).unwrap();
            assert_eq!(edited.dimensions(), dimensions);
            if let Some(first_pixel) = first_pixel {
                assert_eq!(edited.get_pixel(0, 0).0, first_pixel);
            }
            undo.revert().unwrap();
            assert_eq!(std::fs::read(&source).unwrap(), original);
        }
    }

    #[test]
    fn image_edit_registers_conversions_and_restores_exact_manifest() {
        let (root, source, original) = fixture();
        for (op, filename) in [(Edit::Webp, "logo.webp"), (Edit::Jpeg, "logo.jpg")] {
            let output = source.with_file_name(filename);
            let manifest = root.path().join("pubspec.yaml");
            let plan = preview(root.path(), &source, op, "").unwrap();
            assert!(
                plan.details()
                    .contains(&format!("+       - 'assets/{filename}'"))
            );
            assert!(!output.exists());
            let undo = plan.apply().unwrap();
            assert_eq!(image::open(&output).unwrap().dimensions(), (3, 2));
            assert_eq!(std::fs::read(&source).unwrap(), original);
            assert_eq!(
                std::fs::read_to_string(&manifest).unwrap(),
                format!("{MANIFEST}      - 'assets/{filename}'\n")
            );
            undo.revert().unwrap();
            assert!(!output.exists());
            assert_eq!(std::fs::read_to_string(&manifest).unwrap(), MANIFEST);
        }
    }

    #[test]
    fn image_edit_variants_use_flutters_scale_paths_and_guard_existing_output() {
        let (root, source, original) = fixture();
        for (op, directory, dimensions) in [
            (Edit::Double, "2.0x", (6, 4)),
            (Edit::Triple, "3.0x", (9, 6)),
        ] {
            let output = root.path().join("assets").join(directory).join("logo.png");
            let plan = preview(root.path(), &source, op, "").unwrap();
            assert!(!plan.changes_pubspec());
            let undo = plan.apply().unwrap();
            assert_eq!(image::open(&output).unwrap().dimensions(), dimensions);
            assert_eq!(std::fs::read(&source).unwrap(), original);
            assert!(preview(root.path(), &source, op, "").is_err());
            undo.revert().unwrap();
            assert!(!output.exists());
        }
    }

    #[test]
    fn image_edit_accepts_base_inside_a_scale_like_ancestor() {
        let (root, _, original) = fixture();
        let root = root.path();
        let source = root.join("assets/2.0x/nested/logo.png");
        let variant = root.join("assets/2.0x/nested/2.0x/logo.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, original).unwrap();
        let undo = preview(root, &source, Edit::Double, "")
            .unwrap()
            .apply()
            .unwrap();
        assert_eq!(image::open(&variant).unwrap().dimensions(), (6, 4));
        assert!(preview(root, &variant, Edit::Resize, "4,4").is_err());
        undo.revert().unwrap();
        assert!(!variant.exists());
    }

    #[test]
    fn image_edit_rejects_invalid_geometry_and_stale_source() {
        let (root, source, _) = fixture();
        assert!(preview(root.path(), &source, Edit::Crop, "1,0,3,2").is_err());
        assert!(preview(root.path(), &source, Edit::Resize, "8192,8192").is_err());
        let plan = preview(root.path(), &source, Edit::Double, "").unwrap();
        std::fs::write(&source, b"edited after preview").unwrap();
        assert!(
            plan.apply()
                .err()
                .unwrap()
                .contains("changed after Preview")
        );
        assert!(!root.path().join("assets/2.0x/logo.png").exists());
    }
}
