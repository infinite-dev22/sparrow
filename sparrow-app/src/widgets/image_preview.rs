//! Bounded raster loading and an aspect-ratio-preserving image view.

use floem::{
    View,
    peniko::{Blob, Image, ImageFormat},
    reactive::{SignalGet, SignalUpdate, create_rw_signal},
    views::{Decorators, img, stack, svg},
};
use std::{path::Path, sync::Arc};

const CHECKERBOARD: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\"><defs><pattern id=\"checker\" width=\"16\" height=\"16\" patternUnits=\"userSpaceOnUse\"><rect width=\"16\" height=\"16\" fill=\"#303234\"/><path d=\"M0 0h8v8H0zM8 8h8v8H8z\" fill=\"#3b3d3f\"/></pattern></defs><rect width=\"16\" height=\"16\" fill=\"url(#checker)\"/></svg>";

pub(crate) fn decode_raster(path: &Path) -> Result<Image, String> {
    decode_raster_at_most(path, 1800)
}

pub(crate) fn decode_raster_at_most(
    path: &Path,
    max_side: u32,
) -> Result<Image, String> {
    let mut input = image::io::Reader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|e| e.to_string())?;
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(96 * 1024 * 1024);
    input.limits(limits);
    let pixels = input.decode().map_err(|e| e.to_string())?;
    let pixels = if pixels.width() > max_side || pixels.height() > max_side {
        pixels.thumbnail(max_side, max_side)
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

pub(crate) fn zoomable_image(
    frame: Image,
    zoom: floem::reactive::RwSignal<f64>,
) -> impl View {
    let width = f64::from(frame.width);
    let height = f64::from(frame.height);
    let available = create_rw_signal(floem::kurbo::Size::ZERO);
    let view = img(Vec::new);
    view.id().update_state(frame);
    let canvas = stack((
        svg(|| CHECKERBOARD.to_string()).style(|s| s.absolute().size_full()),
        view.style(move |s| {
            let size = zoomed_size(available.get(), width, height, zoom.get());
            s.width(size.width).height(size.height).flex_shrink(0.0_f32)
        }),
    ))
    .style(move |s| {
        let viewport = available.get();
        let image = zoomed_size(viewport, width, height, zoom.get());
        s.width(viewport.width.max(image.width))
            .height(viewport.height.max(image.height))
            .items_center()
            .justify_center()
    });

    crate::widgets::sparrow_scroll(canvas)
        .style(|s| s.size_full().min_width(0).min_height(0))
        .on_resize(move |rect| {
            if available.get_untracked() != rect.size() {
                available.set(rect.size());
            }
        })
}

fn zoomed_size(
    viewport: floem::kurbo::Size,
    width: f64,
    height: f64,
    zoom: f64,
) -> floem::kurbo::Size {
    let fit = if viewport.width > 0.0 && viewport.height > 0.0 {
        (viewport.width / width)
            .min(viewport.height / height)
            .min(1.0)
    } else {
        1.0
    };
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.25, 4.0)
    } else {
        1.0
    };
    floem::kurbo::Size::new(width * fit * zoom, height * fit * zoom)
}

pub(crate) fn next_zoom(current: f64, zoom_in: bool) -> f64 {
    let current = if current.is_finite() {
        current.clamp(0.25, 4.0)
    } else {
        1.0
    };
    if zoom_in {
        (current * 1.25).min(4.0)
    } else {
        (current / 1.25).max(0.25)
    }
}

#[cfg(test)]
mod tests {
    use super::{next_zoom, zoomed_size};
    use floem::kurbo::Size;

    #[test]
    fn image_zoom_scales_from_fit_and_stays_within_bounds() {
        let viewport = Size::new(300.0, 200.0);
        assert_eq!(zoomed_size(viewport, 600.0, 400.0, 1.0), viewport);
        assert_eq!(
            zoomed_size(viewport, 600.0, 400.0, 2.0),
            Size::new(600.0, 400.0)
        );
        assert_eq!(
            zoomed_size(viewport, 600.0, 400.0, 0.1),
            Size::new(75.0, 50.0)
        );
        assert_eq!(
            zoomed_size(viewport, 600.0, 400.0, 20.0),
            Size::new(1200.0, 800.0)
        );
    }

    #[test]
    fn zoom_controls_are_bounded_and_handle_non_finite_values() {
        assert_eq!(next_zoom(1.0, true), 1.25);
        assert_eq!(next_zoom(1.0, false), 0.8);
        assert_eq!(next_zoom(4.0, true), 4.0);
        assert_eq!(next_zoom(0.25, false), 0.25);
        assert_eq!(next_zoom(f64::NAN, true), 1.25);
    }
}
