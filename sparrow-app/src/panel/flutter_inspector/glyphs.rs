//! Flutter Inspector widget icons with the tool window's foreground tone.

use std::sync::Arc;

use floem::{
    IntoView, Renderer, View,
    kurbo::{Circle, Rect, Stroke},
    peniko::{Blob, Color, Image, ImageFormat},
    reactive::{ReadSignal, RwSignal, SignalGet, SignalWith, create_memo},
    views::{Decorators, canvas, dyn_view, label},
};
use floem_renderer::Img;
use sha2::{Digest, Sha256};

use crate::{
    config::{SparrowConfig, color::SparrowColor},
    dart::vm_service::InspectorNodeData,
    panel::chrome::PANEL_FONT,
};

#[derive(Clone, PartialEq)]
enum Glyph {
    Asset(&'static [u8]),
    Badge(char),
    Generic,
}

pub(super) fn widget_glyph(
    node: RwSignal<InspectorNodeData>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let glyph = create_memo(move |_| {
        node.with(|data| {
            let node = &data.node;
            if let Some(bytes) = asset(&node.type_name) {
                Glyph::Asset(bytes)
            } else if node.description == "[root]" {
                Glyph::Badge('R')
            } else if let Some(letter) = node.description.chars().next()
                && node.source.is_some()
            {
                Glyph::Badge(letter)
            } else {
                Glyph::Generic
            }
        })
    });
    let foreground =
        create_memo(move |_| config.get().color(SparrowColor::PANEL_FOREGROUND));
    dyn_view(move || match glyph.get() {
        Glyph::Asset(bytes) => raster_glyph(bytes, foreground.get()),
        Glyph::Badge(letter) => label(move || letter.to_string())
            .style(|s| {
                s.size(14.0, 14.0)
                    .items_center()
                    .justify_center()
                    .font_family(PANEL_FONT.to_string())
                    .font_size(9.0)
                    .border_radius(7.0)
                    .background(Color::from_rgb8(14, 167, 224))
                    .color(Color::from_rgb8(25, 26, 28))
            })
            .into_any(),
        Glyph::Generic => canvas(move |cx, _| {
            let color = foreground.get();
            let stroke = Stroke::new(1.0);
            cx.stroke(&Circle::new((7.0, 7.0), 5.5), color, &stroke);
            cx.stroke(&Rect::new(4.0, 4.0, 10.0, 10.0), color, &stroke);
        })
        .style(|s| s.size(14.0, 14.0))
        .into_any(),
    })
    .style(|s| s.size(14.0, 14.0).margin_right(4.0).flex_shrink(0.0_f32))
}

fn raster_glyph(bytes: &[u8], color: Color) -> floem::AnyView {
    let Ok(image) = image::load_from_memory(bytes) else {
        return floem::views::empty().into_any();
    };
    let mut pixels = image.into_rgba8();
    let color = color.to_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0[..3].copy_from_slice(&[color.r, color.g, color.b]);
    }
    let (width, height) = pixels.dimensions();
    let data = pixels.into_raw();
    let hash: [u8; 32] = Sha256::digest(&data).into();
    let image =
        Image::new(Blob::new(Arc::new(data)), ImageFormat::Rgba8, width, height);
    canvas(move |cx, size| {
        cx.draw_img(
            Img {
                img: image.clone(),
                hash: &hash,
            },
            size.to_rect(),
        );
    })
    .style(|s| s.size(14.0, 14.0))
    .into_any()
}

fn asset(widget_type: &str) -> Option<&'static [u8]> {
    macro_rules! glyph {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../resources/flutter-inspector/widget-icons/",
                $name,
                ".png"
            ))
            .as_slice()
        };
    }
    Some(match widget_type {
        "MaterialApp" => glyph!("materialapp"),
        "Scaffold" => glyph!("scaffold"),
        "Center" => glyph!("center"),
        "Column" => glyph!("column"),
        "Row" => glyph!("row"),
        "AppBar" => glyph!("appbar"),
        "FloatingActionButton" => glyph!("floatingab"),
        "Text" | "RichText" => glyph!("text"),
        "Icon" | "Image" => glyph!("image"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_widget_types_use_flutter_devtools_png_assets() {
        let cases = [
            "MaterialApp",
            "Scaffold",
            "Center",
            "Column",
            "Row",
            "AppBar",
            "FloatingActionButton",
            "Text",
            "RichText",
            "Icon",
            "Image",
        ];

        for widget_type in cases {
            let bytes =
                asset(widget_type).expect("supported widget should have an image");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "{widget_type}");
        }
        assert_eq!(asset("UnknownWidget"), None);
    }
}
