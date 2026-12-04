//! PNG export for the widget preview canvas.
use std::path::Path;

pub(super) fn save_screenshot(
    frame: &floem::peniko::Image,
    destination: &Path,
) -> Result<(), String> {
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    let parent = destination.parent().ok_or("Choose an output directory.")?;
    let pixels = frame.data.data();
    if frame.format.size_in_bytes(frame.width, frame.height) != Some(pixels.len()) {
        return Err("The preview frame has invalid pixel data.".into());
    }
    let mut output = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| error.to_string())?;
    PngEncoder::new(output.as_file_mut())
        .write_image(pixels, frame.width, frame.height, ExtendedColorType::Rgba8)
        .map_err(|error| error.to_string())?;
    output.persist_noclobber(destination).map_err(|error| {
        if error.error.kind() == std::io::ErrorKind::AlreadyExists {
            "A file already has this name. Choose another name.".into()
        } else {
            error.error.to_string()
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod screenshot_tests {
    use super::*;
    use floem::peniko::{Blob, Image, ImageFormat};
    use std::sync::Arc;

    #[test]
    fn screenshot_exports_preview_pixels_and_never_replaces_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let pixels = vec![20u8, 40, 60, 255, 80, 100, 120, 180];
        let frame = Image::new(
            Blob::new(Arc::new(pixels.clone())),
            ImageFormat::Rgba8,
            2,
            1,
        );
        let path = dir.path().join("preview.png");
        save_screenshot(&frame, &path).unwrap();
        let decoded = image::open(&path).unwrap().into_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.as_raw(), &pixels);

        std::fs::write(&path, b"user data").unwrap();
        assert!(
            save_screenshot(&frame, &path)
                .unwrap_err()
                .contains("another name")
        );
        assert_eq!(std::fs::read(path).unwrap(), b"user data");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
