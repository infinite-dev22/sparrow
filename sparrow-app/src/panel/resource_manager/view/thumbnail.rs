//! Resource thumbnails, color swatches and fallback file icons.

use crate::config::{SparrowConfig, color::SparrowColor};
use crate::panel::resource_manager::{Variant, color, vector};
use floem::{
    IntoView, View,
    reactive::{ReadSignal, RwSignal, SignalGet},
    views::{Decorators, empty, svg},
};
use std::sync::Arc;

use super::thumbnail_raster::{ThumbnailCache, checker_thumbnail, raster_thumbnail};

pub(super) fn resource_thumbnail(
    preview: Option<Variant>,
    size: RwSignal<f32>,
    config: ReadSignal<Arc<SparrowConfig>>,
    cache: ThumbnailCache,
) -> impl View {
    let has_preview = preview.is_some();
    let image = if let Some(variant) = preview {
        if let Some(color) = color(&variant.value) {
            empty()
                .style(move |s| {
                    s.size(size.get(), size.get())
                        .background(color)
                        .border(1.0)
                        .border_color(
                            config.get().color(SparrowColor::SPARROW_BORDER),
                        )
                })
                .into_any()
        } else if matches!(
            variant.path.extension().and_then(|s| s.to_str()),
            Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp")
        ) {
            if let Some(image) = raster_thumbnail(variant, cache, size) {
                return image.into_any();
            }
            return checker_thumbnail(empty(), size, false).into_any();
        } else if variant.path.extension().is_some_and(|s| s == "svg") {
            svg(move || std::fs::read_to_string(&variant.path).unwrap_or_default())
                .style(move |s| s.size(size.get(), size.get()))
                .into_any()
        } else if let Some(vector) = vector(&variant.path) {
            svg(move || vector.clone())
                .style(move |s| s.size(size.get(), size.get()))
                .into_any()
        } else {
            svg(move || config.get().file_svg(&variant.path).0)
                .style(move |s| s.size(size.get(), size.get()))
                .into_any()
        }
    } else {
        empty().into_any()
    };

    checker_thumbnail(image, size, has_preview).into_any()
}
