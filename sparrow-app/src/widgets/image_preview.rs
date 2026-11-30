//! Bounded raster loading and an aspect-ratio-preserving image view.

use floem::{
    View,
    peniko::{Blob, Image, ImageFormat},
    reactive::{SignalGet, SignalUpdate, create_rw_signal},
    views::{Decorators, img, stack},
};
use std::{path::Path, sync::Arc};

pub(crate) fn decode_raster(path: &Path) -> Result<Image, String> {
    let mut input = image::io::Reader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|e| e.to_string())?;
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(96 * 1024 * 1024);
    input.limits(limits);
    let pixels = input.decode().map_err(|e| e.to_string())?;
    let pixels = if pixels.width() > 1800 || pixels.height() > 1800 {
        pixels.thumbnail(1800, 1800)
    } else {
        pixels
    }
    .into_rgba8();
    let (w, h) = pixels.dimensions();
    Ok(Image::new(
        Blob::new(Arc::new(pixels.into_raw())),
        ImageFormat::Rgba8,
        w,
        h,
    ))
}

pub(crate) fn fitted_image(frame: Image) -> impl View {
    let width = f64::from(frame.width);
    let height = f64::from(frame.height);
    let available = create_rw_signal(floem::kurbo::Size::ZERO);
    let view = img(Vec::new);
    view.id().update_state(frame);
    stack((view.style(move |s| {
        let size = available.get();
        let scale = (size.width / width).min(size.height / height).min(1.0);
        s.width(width * scale)
            .height(height * scale)
            .flex_shrink(0.0_f32)
    }),))
    .style(|s| {
        s.size_full()
            .items_center()
            .justify_center()
            .min_width(0)
            .min_height(0)
    })
    .on_resize(move |rect| {
        if available.get_untracked() != rect.size() {
            available.set(rect.size());
        }
    })
}
