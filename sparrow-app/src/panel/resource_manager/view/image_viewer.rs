//! Open an asset variant with the viewer appropriate for its format.

use crate::{
    command::InternalCommand,
    config::{SparrowConfig, color::SparrowColor},
    editor::location::{EditorLocation, EditorPosition},
    listener::Listener,
    widgets::{
        ButtonKind, compact_button,
        image_preview::{decode_raster, fitted_image},
    },
};
use floem::{
    IntoView,
    peniko::Image,
    reactive::{ReadSignal, Scope, SignalGet, SignalUpdate, create_rw_signal},
    views::{Decorators, dyn_container, label, stack, svg},
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::Variant;

#[derive(Clone)]
enum Picture {
    Raster(Image),
    Vector(String),
}

enum ImageKind {
    Raster,
    Svg,
}

fn image_kind(path: &Path) -> Option<ImageKind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "ico" => Some(ImageKind::Raster),
        "svg" => Some(ImageKind::Svg),
        _ => None,
    }
}

pub(super) fn open_variant(
    variant: &Variant,
    config: ReadSignal<Arc<SparrowConfig>>,
    internal: Listener<InternalCommand>,
) {
    if let Some(kind) = image_kind(&variant.path) {
        open_viewer(variant.path.clone(), kind, config);
    } else {
        internal.send(InternalCommand::JumpToLocation {
            location: EditorLocation {
                path: variant.path.clone(),
                position: Some(EditorPosition::Position(lsp_types::Position::new(
                    variant.line,
                    0,
                ))),
                scroll_offset: None,
                ignore_unconfirmed: false,
                same_editor_tab: false,
            },
        });
    }
}

fn load(path: &Path, kind: ImageKind) -> Result<Picture, String> {
    if !path.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("The image file is unavailable.".into());
    }
    match kind {
        ImageKind::Raster => decode_raster(path).map(Picture::Raster),
        ImageKind::Svg => {
            const LIMIT: u64 = 1024 * 1024;
            let mut source = String::new();
            std::fs::File::open(path)
                .and_then(|file| file.take(LIMIT + 1).read_to_string(&mut source))
                .map_err(|error| error.to_string())?;
            if source.len() as u64 > LIMIT {
                return Err("SVG previews are limited to 1 MiB.".into());
            }
            Ok(Picture::Vector(source))
        }
    }
}

fn open_viewer(
    path: PathBuf,
    kind: ImageKind,
    config: ReadSignal<Arc<SparrowConfig>>,
) {
    let title = format!(
        "{} — Image Viewer",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    floem::new_window(
        move |window| {
            let picture = create_rw_signal(None::<Result<Picture, String>>);
            let send = floem::ext_event::create_ext_action(
                Scope::current(),
                move |result| {
                    picture.set(Some(result));
                },
            );
            let path_text = path.display().to_string();
            std::thread::spawn(move || send(load(&path, kind)));
            stack((
                stack((
                    label(move || path_text.clone()).style(|s| {
                        s.text_ellipsis().min_width(0).flex_grow(1.0_f32)
                    }),
                    compact_button(|| "Close", ButtonKind::Outlined, config)
                        .on_click_stop(move |_| floem::close_window(window)),
                ))
                .style(|s| s.width_full().items_center().gap(12).padding(12)),
                dyn_container(
                    move || picture.get(),
                    |picture| match picture {
                        None => label(|| "Loading image…").into_any(),
                        Some(Err(message)) => label(move || {
                            format!("Could not display image: {message}")
                        })
                        .into_any(),
                        Some(Ok(Picture::Raster(frame))) => {
                            fitted_image(frame).into_any()
                        }
                        Some(Ok(Picture::Vector(source))) => {
                            svg(move || source.clone())
                                .style(|s| s.size_full())
                                .into_any()
                        }
                    },
                )
                .style(|s| s.width_full().min_height(0).flex_grow(1.0_f32)),
            ))
            .style(move |s| {
                let config = config.get();
                s.size_full()
                    .flex_col()
                    .background(config.color(SparrowColor::PANEL_BACKGROUND))
                    .color(config.color(SparrowColor::EDITOR_FOREGROUND))
            })
        },
        Some(
            crate::app::sparrow_window_config()
                .title(title)
                .size((620.0, 460.0)),
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::{ImageKind, image_kind};
    use std::path::Path;

    #[test]
    fn image_variants_route_to_the_viewer_but_xml_definitions_do_not() {
        assert!(matches!(
            image_kind(Path::new("assets/2.0x/logo.PNG")),
            Some(ImageKind::Raster)
        ));
        assert!(matches!(
            image_kind(Path::new("assets/logo.svg")),
            Some(ImageKind::Svg)
        ));
        assert!(image_kind(Path::new("android/res/values/colors.xml")).is_none());
    }
}
