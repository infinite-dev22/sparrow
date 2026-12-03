//! Files explicitly imported into this simulated device.
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use floem::{
    View,
    reactive::{SignalGet, SignalUpdate},
    views::{Decorators, dyn_stack, label, stack},
};

use crate::widgets::{
    ButtonKind,
    file_picker::{FileDialogOptions, open_file, save_as},
};

use super::{screen::Config, session::Session};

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

pub(super) fn view(session: Session, config: Config) -> impl View {
    let storage = session.files.clone();
    let revision = session.files_revision;
    let status = session.status;
    let items = storage.clone();
    let importer = Rc::new(move || {
        let storage = storage.clone();
        open_file(
            FileDialogOptions::new()
                .title("Import files to simulated device")
                .multi_selection(),
            config,
            move |info| {
                let Some(info) = info else {
                    return;
                };
                let result = (|| -> std::io::Result<()> {
                    let mut storage = storage.borrow_mut();
                    if storage.is_none() {
                        *storage = Some(tempfile::tempdir()?);
                    }
                    let root = storage.as_ref().unwrap().path();
                    for source in info.path() {
                        if !source.is_file() {
                            continue;
                        }
                        let Some(name) = source.file_name() else {
                            continue;
                        };
                        let mut destination = root.join(name);
                        let mut sequence = 2;
                        while destination.exists() {
                            destination = root.join(format!(
                                "{sequence}-{}",
                                name.to_string_lossy()
                            ));
                            sequence += 1;
                        }
                        std::fs::copy(source, destination)?;
                    }
                    Ok(())
                })();
                revision.update(|n| *n += 1);
                if let Err(error) = result {
                    status.set(format!("Could not import files: {error}"));
                }
            },
        );
    });
    stack((
        label(|| "Device files").style(|s| s.font_bold()),
        crate::widgets::M3Button::new(|| "Import files…")
            .kind(ButtonKind::Outlined)
            .colors(move || crate::widgets::m3_from_config(config))
            .into_view()
            .on_click_stop(move |_| importer())
            .style(|s| s.padding(5.0)),
        label(|| "This device contains only the files you import.")
            .style(|s| s.font_size(11.0).width_full()),
        dyn_stack(
            move || {
                revision.get();
                let mut paths = items
                    .borrow()
                    .as_ref()
                    .and_then(|storage| std::fs::read_dir(storage.path()).ok())
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                    .collect::<Vec<_>>();
                paths.sort();
                paths
            },
            PathBuf::clone,
            move |path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let destination_name = name.clone();
                stack((
                    label(move || name.clone()).style(|s| {
                        s.min_width(0).text_ellipsis().flex_grow(1.0_f32)
                    }),
                    crate::widgets::M3Button::new(|| "Export…")
                        .kind(ButtonKind::Plain)
                        .colors(move || crate::widgets::m3_from_config(config))
                        .into_view()
                        .on_click_stop(move |_| {
                            let path = path.clone();
                            save_as(
                                FileDialogOptions::new()
                                    .default_name(destination_name.clone()),
                                config,
                                move |info| {
                                    if let Some(target) = info
                                        .as_ref()
                                        .and_then(|info| info.path().first())
                                        && let Err(error) =
                                            std::fs::copy(&path, target)
                                    {
                                        status.set(format!(
                                            "Could not export file: {error}"
                                        ));
                                    }
                                },
                            );
                        }),
                ))
                .style(|s| s.items_center().gap(5.0).width_full())
            },
        )
        .style(|s| s.flex_col().width_full().gap(3.0)),
    ))
    .style(|s| {
        s.flex_col()
            .width_full()
            .gap(8.0)
            .items_start()
            .padding(12.0)
    })
}
