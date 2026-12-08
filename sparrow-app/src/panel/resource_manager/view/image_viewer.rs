//! Open an asset variant with the viewer appropriate for its format.

use crate::{
    command::InternalCommand,
    config::{SparrowConfig, color::SparrowColor},
    editor::location::{EditorLocation, EditorPosition},
    listener::Listener,
    widgets::{
        ButtonKind,
        image_preview::{decode_raster, next_zoom, zoomable_image},
    },
};
use floem::{
    IntoView,
    peniko::Image,
    reactive::{ReadSignal, Scope, SignalGet, SignalUpdate, create_rw_signal},
    views::{Decorators, dyn_container, empty, label, stack, svg},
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

enum PreviewKind {
    Raster,
    Svg,
    Font,
}

fn preview_kind(path: &Path) -> Option<PreviewKind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "ico" => Some(PreviewKind::Raster),
        "svg" => Some(PreviewKind::Svg),
        "ttf" | "otf" => Some(PreviewKind::Font),
        _ => None,
    }
}

pub(super) fn open_variant(
    variant: &Variant,
    config: ReadSignal<Arc<SparrowConfig>>,
    internal: Listener<InternalCommand>,
) {
    if let Some(kind) = preview_kind(&variant.path) {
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

fn load(
    path: &Path,
    kind: PreviewKind,
    foreground: [u8; 4],
) -> Result<Picture, String> {
    if !path.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("The image file is unavailable.".into());
    }
    match kind {
        PreviewKind::Raster => decode_raster(path).map(Picture::Raster),
        PreviewKind::Font => {
            super::font_preview::load(path, foreground).map(Picture::Raster)
        }
        PreviewKind::Svg => {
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
    kind: PreviewKind,
    config: ReadSignal<Arc<SparrowConfig>>,
) {
    let viewer_name = if matches!(kind, PreviewKind::Font) {
        "Font Preview"
    } else {
        "Image Viewer"
    };
    let title = format!(
        "{} — {viewer_name}",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    let has_zoom_controls = !matches!(&kind, PreviewKind::Svg);
    let color = config
        .get_untracked()
        .color(SparrowColor::EDITOR_FOREGROUND)
        .to_rgba8();
    let foreground = [color.r, color.g, color.b, color.a];
    floem::new_window(
        move |window| {
            let picture = create_rw_signal(None::<Result<Picture, String>>);
            let zoom = create_rw_signal(1.0_f64);
            let send = floem::ext_event::create_ext_action(
                Scope::current(),
                move |result| {
                    picture.set(Some(result));
                },
            );
            let path_text = path.display().to_string();
            std::thread::spawn(move || send(load(&path, kind, foreground)));
            let zoom_controls = if has_zoom_controls {
                let zoom_out = zoom;
                let zoom_in = zoom;
                stack((
                    crate::widgets::M3Button::new(|| "−")
                        .kind(ButtonKind::Outlined)
                        .colors(move || crate::widgets::m3_from_config(config))
                        .into_view()
                        .on_click_stop(move |_| {
                            zoom_out
                                .update(|value| *value = next_zoom(*value, false));
                        }),
                    crate::widgets::M3Button::new(|| "Fit")
                        .kind(ButtonKind::Outlined)
                        .colors(move || crate::widgets::m3_from_config(config))
                        .into_view()
                        .on_click_stop(move |_| zoom.set(1.0)),
                    crate::widgets::M3Button::new(|| "+")
                        .kind(ButtonKind::Outlined)
                        .colors(move || crate::widgets::m3_from_config(config))
                        .into_view()
                        .on_click_stop(move |_| {
                            zoom_in.update(|value| *value = next_zoom(*value, true));
                        }),
                    label(move || format!("{:.0}%", zoom.get() * 100.0)),
                ))
                .style(|s| s.items_center().gap(6.0))
                .into_any()
            } else {
                empty().into_any()
            };
            stack((
                stack((
                    label(move || path_text.clone()).style(|s| {
                        s.text_ellipsis().min_width(0).flex_grow(1.0_f32)
                    }),
                    zoom_controls,
                    crate::widgets::M3Button::new(|| "Close")
                        .kind(ButtonKind::Outlined)
                        .colors(move || crate::widgets::m3_from_config(config))
                        .into_view()
                        .on_click_stop(move |_| floem::close_window(window)),
                ))
                .style(|s| s.width_full().items_center().gap(12).padding(12)),
                dyn_container(
                    move || picture.get(),
                    move |picture| match picture {
                        None => label(|| "Loading preview…").into_any(),
                        Some(Err(message)) => label(move || {
                            format!("Could not display preview: {message}")
                        })
                        .into_any(),
                        Some(Ok(Picture::Raster(frame))) => {
                            zoomable_image(frame, zoom).into_any()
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
                let s = s
                    .size_full()
                    .flex_col()
                    .background(config.color(SparrowColor::PANEL_BACKGROUND))
                    .color(config.color(SparrowColor::EDITOR_FOREGROUND));
                crate::widgets::sparrow_scroll::scrollbar_theme(
                    s,
                    config.color(SparrowColor::SPARROW_SCROLL_BAR),
                )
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
    use super::{PreviewKind, preview_kind};
    use std::path::Path;

    #[test]
    fn image_variants_route_to_the_viewer_but_xml_definitions_do_not() {
        assert!(matches!(
            preview_kind(Path::new("assets/2.0x/logo.PNG")),
            Some(PreviewKind::Raster)
        ));
        assert!(matches!(
            preview_kind(Path::new("assets/logo.svg")),
            Some(PreviewKind::Svg)
        ));
        assert!(matches!(
            preview_kind(Path::new("assets/fonts/body.ttf")),
            Some(PreviewKind::Font)
        ));
        assert!(preview_kind(Path::new("android/res/values/colors.xml")).is_none());
    }
}
