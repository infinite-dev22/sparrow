//! LCD text for tool-window titles and Structure rows on unscaled Linux panels.

use std::sync::Arc;

use crate::config::{SparrowConfig, color::SparrowColor};
use floem::{
    Renderer, View, ViewId,
    context::PaintCx,
    kurbo::Size,
    peniko::{Blob, Color, Image, ImageFormat},
    reactive::{ReadSignal, SignalGet},
    views::{Decorators, text},
};
use floem_renderer::Img;

const ROBOTO: &[u8] =
    include_bytes!("../../../extra/fonts/DevTools/Roboto-Regular.ttf");

#[derive(Clone, Copy)]
pub(super) enum LcdFont {
    Symbol,
    Title,
}

impl LcdFont {
    fn face(self) -> (&'static [u8], i32) {
        match self {
            Self::Symbol => (ROBOTO, 13 * 64),
            Self::Title => (ROBOTO, 12 * 64),
        }
    }
}

unsafe extern "C" {
    fn sparrow_outline_lcd(
        font: *const u8,
        font_length: usize,
        text: *const u8,
        text_length: usize,
        font_size: i32,
        foreground: *const u8,
        background: *const u8,
        pixels: *mut u8,
        width: i32,
        height: i32,
        baseline: i32,
    ) -> i32;
}

pub(super) fn outline_text(
    value: String,
    config: ReadSignal<Arc<SparrowConfig>>,
    color_key: &'static str,
    font: LcdFont,
    highlighted: impl Fn() -> bool + 'static,
) -> impl View {
    let id = ViewId::new();
    let native_width = has_lcd_glyphs(&value)
        .then(|| measure(&value, font))
        .flatten();
    id.set_children([text(value.clone()).style(move |s| {
        s.selectable(false)
            .text_ellipsis()
            .color(config.get().color(color_key))
    })]);
    OutlineText {
        id,
        value,
        config,
        color_key,
        font,
        highlighted: Box::new(highlighted),
        raster: None,
    }
    .style(move |s| s.apply_opt(native_width, |s, width| s.width(width)))
}

struct OutlineText {
    id: ViewId,
    value: String,
    config: ReadSignal<Arc<SparrowConfig>>,
    color_key: &'static str,
    font: LcdFont,
    highlighted: Box<dyn Fn() -> bool>,
    raster: Option<(Size, Color, Color, Option<Image>)>,
}

impl View for OutlineText {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let Some(size) = self.id.get_size() else {
            return;
        };
        let config = self.config.get_untracked();
        let mut foreground = config.color(self.color_key);
        if self.color_key == SparrowColor::PANEL_FOREGROUND
            && foreground.to_rgba8() == Color::from_rgb8(188, 190, 196).to_rgba8()
        {
            foreground = Color::from_rgb8(207, 209, 214);
        }
        let background = config.color(SparrowColor::PANEL_BACKGROUND);
        if cx.scale() != 1.0
            || background.to_rgba8().a != 255
            || (self.highlighted)()
        {
            cx.paint_children(self.id);
            return;
        }

        let raster = self.raster.get_or_insert_with(|| {
            (
                size,
                foreground,
                background,
                rasterize(&self.value, size, foreground, background, self.font),
            )
        });
        if (raster.0, raster.1, raster.2) != (size, foreground, background) {
            *raster = (
                size,
                foreground,
                background,
                rasterize(&self.value, size, foreground, background, self.font),
            );
        }
        if let Some(image) = &raster.3 {
            cx.draw_img(
                Img {
                    img: image.clone(),
                    hash: &image.data.id().to_le_bytes(),
                },
                Size::new(f64::from(image.width), f64::from(image.height)).to_rect(),
            );
        } else {
            cx.paint_children(self.id);
        }
    }
}

fn has_lcd_glyphs(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 300
        && value.bytes().all(|ch| ch == b' ' || ch.is_ascii_graphic())
}

fn measure(value: &str, font: LcdFont) -> Option<f64> {
    let (face, font_size) = font.face();
    // A null output buffer requests only the glyph advances.
    let advance = unsafe {
        sparrow_outline_lcd(
            face.as_ptr(),
            face.len(),
            value.as_ptr(),
            value.len(),
            font_size,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    (advance > 0).then_some(f64::from(advance))
}

fn rasterize(
    value: &str,
    size: Size,
    foreground: Color,
    background: Color,
    font: LcdFont,
) -> Option<Image> {
    let width = size.width.round() as i32;
    let height = size.height.round() as i32;
    // The normal label handles script shaping and ellipsis beyond these bounds.
    if !has_lcd_glyphs(value)
        || !(1..=4096).contains(&width)
        || !(5..=32).contains(&height)
    {
        return None;
    }

    let fg = foreground.to_rgba8();
    let bg = background.to_rgba8();
    if fg.a != 255 {
        return None;
    }
    let raster_width = width + 3;
    let raster_height = height + 4;
    let mut pixels = vec![0u8; raster_width as usize * raster_height as usize * 4];
    // Input slices live through the call. The native renderer clips to the buffer
    // dimensions and releases its FreeType face before the borrowed font is returned.
    let (face, font_size) = font.face();
    let baseline = height
        - match font {
            LcdFont::Symbol => 4,
            LcdFont::Title => 4,
        };
    let advance = unsafe {
        sparrow_outline_lcd(
            face.as_ptr(),
            face.len(),
            value.as_ptr(),
            value.len(),
            font_size,
            [fg.r, fg.g, fg.b].as_ptr(),
            [bg.r, bg.g, bg.b].as_ptr(),
            pixels.as_mut_ptr(),
            raster_width,
            raster_height,
            baseline,
        )
    };
    (0..=raster_width).contains(&advance).then(|| {
        Image::new(
            Blob::new(Arc::new(pixels)),
            ImageFormat::Rgba8,
            raster_width as u32,
            raster_height as u32,
        )
    })
}
