//! Small, static previews of the planned Flutter splash resources.

use std::{io::Cursor, path::Path, sync::Arc};

use super::{
    project_changes::ProjectFileChange,
    splash_screens::{
        IOS_LAUNCH_IMAGE_SET, IOS_LAUNCH_IMAGES, WEB_LOADER_BORDER,
        WEB_LOADER_DIAMETER, WEB_LOADER_GAP, WEB_SPLASH_IMAGE, WebSplashLayout,
        WebSplashPlacement,
    },
};
use image::{ImageFormat, Rgba, RgbaImage, imageops};

const PREVIEW_HEIGHT: u32 = 144;
const ANDROID_REFERENCE_VIEWPORT: (u32, u32) = (360, 800);
const IOS_REFERENCE_VIEWPORT: (u32, u32) = (390, 844);

#[derive(Clone, Debug)]
pub(super) struct SplashPreview {
    pub(super) label: &'static str,
    pub(super) size: (u32, u32),
    pub(super) png: Arc<[u8]>,
}

pub(super) fn render_previews(
    files: &[ProjectFileChange],
    light: &str,
    dark: &str,
    android: bool,
    ios: bool,
    web: Option<WebSplashLayout>,
) -> Result<Vec<SplashPreview>, String> {
    let web_art = if web.is_some() {
        planned_image(files, Path::new(WEB_SPLASH_IMAGE))?
    } else {
        None
    };
    let mut previews = Vec::new();
    for (theme, background) in [("light", light), ("dark", dark)] {
        let color = hex_color(background)?;
        if android {
            let label = if theme == "light" {
                "Android light background"
            } else {
                "Android dark background"
            };
            previews
                .push(encode(label, surface(ANDROID_REFERENCE_VIEWPORT, color))?);
        }
        if let Some(web_layout) = web {
            let label = if theme == "light" {
                "Web light"
            } else {
                "Web dark"
            };
            let shape = if theme == "light" {
                Rgba([51, 51, 51, 255])
            } else {
                Rgba([238, 238, 238, 255])
            };
            let mut canvas = surface(ANDROID_REFERENCE_VIEWPORT, color);
            draw_web(
                &mut canvas,
                ANDROID_REFERENCE_VIEWPORT,
                shape,
                web_art.as_ref(),
                web_layout,
            );
            previews.push(encode(label, canvas)?);
        }
    }
    if ios {
        let mut canvas = surface(IOS_REFERENCE_VIEWPORT, hex_color(light)?);
        let (filename, width, height) = IOS_LAUNCH_IMAGES[0];
        let path = Path::new(IOS_LAUNCH_IMAGE_SET).join(filename);
        if let Some(art) = planned_image(files, &path)? {
            let scale = scale(IOS_REFERENCE_VIEWPORT);
            let art = resize(&art, (width as f64 * scale, height as f64 * scale));
            let top = canvas.height().saturating_sub(art.height()) / 2;
            draw_centered_x(&mut canvas, &art, top);
        }
        previews.push(encode("iOS light", canvas)?);
    }
    Ok(previews)
}

fn draw_web(
    canvas: &mut RgbaImage,
    viewport: (u32, u32),
    loader_color: Rgba<u8>,
    source: Option<&RgbaImage>,
    layout: WebSplashLayout,
) {
    let scale = scale(viewport);
    let art = source.map(|source| {
        let width = layout.image_limits(source.dimensions()).width_at(viewport);
        resize(
            source,
            (
                width * scale,
                width * f64::from(source.height()) / f64::from(source.width())
                    * scale,
            ),
        )
    });
    // The CSS sizes the spinner's content box and adds the border around it.
    let outer = f64::from(WEB_LOADER_DIAMETER + 2 * WEB_LOADER_BORDER) * scale;
    let radius = outer / 2.0;
    let border = f64::from(WEB_LOADER_BORDER) * scale;
    let extent = outer.ceil() as u32;
    let center = f64::from(extent) / 2.0;
    let spinner = RgbaImage::from_fn(extent, extent, |x, y| {
        let x = f64::from(x) + 0.5 - center;
        let y = f64::from(y) + 0.5 - center;
        let distance = x.hypot(y);
        let coverage = (radius - distance + 0.5)
            .clamp(0.0, 1.0)
            .min((distance - radius + border + 0.5).clamp(0.0, 1.0));
        let mut pixel = loader_color;
        pixel[3] = if y < -x.abs() {
            0
        } else {
            (coverage * 255.0).round() as u8
        };
        pixel
    });
    let image_and_gap = art.as_ref().map_or(0, |art| {
        art.height() + (f64::from(WEB_LOADER_GAP) * scale).round() as u32
    });
    let free_height = canvas.height().saturating_sub(image_and_gap + extent);
    let padding = (layout.edge_padding(viewport.1) * scale).round() as u32;
    let top = match (layout.placement, art.is_some()) {
        (WebSplashPlacement::Top, true) => padding.min(free_height),
        (WebSplashPlacement::Bottom, true) => free_height.saturating_sub(padding),
        _ => free_height / 2,
    };
    if let Some(art) = art {
        draw_centered_x(canvas, &art, top);
    }
    draw_centered_x(canvas, &spinner, top + image_and_gap);
}

fn draw_centered_x(canvas: &mut RgbaImage, image: &RgbaImage, y: u32) {
    let x = (i64::from(canvas.width()) - i64::from(image.width())) / 2;
    imageops::overlay(canvas, image, x, i64::from(y));
}

fn resize(image: &RgbaImage, (width, height): (f64, f64)) -> RgbaImage {
    imageops::resize(
        image,
        width.round().max(1.0) as u32,
        height.round().max(1.0) as u32,
        imageops::FilterType::Lanczos3,
    )
}

fn scale(viewport: (u32, u32)) -> f64 {
    f64::from(PREVIEW_HEIGHT) / f64::from(viewport.1)
}

fn surface(viewport: (u32, u32), color: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_pixel(
        (f64::from(viewport.0) * scale(viewport)).round() as u32,
        PREVIEW_HEIGHT,
        color,
    )
}

fn hex_color(value: &str) -> Result<Rgba<u8>, String> {
    let rgb = u32::from_str_radix(value.trim_start_matches('#'), 16)
        .map_err(|error| error.to_string())?;
    Ok(Rgba([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]))
}

fn planned_image(
    files: &[ProjectFileChange],
    path: &Path,
) -> Result<Option<RgbaImage>, String> {
    files
        .iter()
        .find(|file| file.relative_path == path && !file.delete)
        .map(|file| {
            image::load_from_memory_with_format(&file.after, ImageFormat::Png)
                .map(|image| image.into_rgba8())
                .map_err(|error| {
                    format!("Could not render the splash preview: {error}")
                })
        })
        .transpose()
}

fn encode(label: &'static str, pixels: RgbaImage) -> Result<SplashPreview, String> {
    let size = pixels.dimensions();
    let mut output = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|error| format!("Could not render the splash preview: {error}"))?;
    Ok(SplashPreview {
        label,
        size,
        png: Arc::from(output.into_inner()),
    })
}
