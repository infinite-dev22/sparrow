//! Render a sample using only the selected asset's font data.

use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache,
};
use floem::peniko::{Blob, Image, ImageFormat};
use std::{fs::File, io::Read, path::Path, sync::Arc};

const FONT_BYTES_LIMIT: u64 = 16 * 1024 * 1024;
const WIDTH: u32 = 570;
const HEIGHT: u32 = 154;

pub(super) fn load(path: &Path, foreground: [u8; 4]) -> Result<Image, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(FONT_BYTES_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > FONT_BYTES_LIMIT {
        return Err("Font previews are limited to 16 MiB.".into());
    }
    render(bytes, foreground)
}

fn render(bytes: Vec<u8>, [r, g, b, a]: [u8; 4]) -> Result<Image, String> {
    let mut database = cosmic_text::fontdb::Database::new();
    database.load_font_data(bytes);
    let face = database
        .faces()
        .next()
        .ok_or("This font could not be loaded.")?;
    let family = face
        .families
        .first()
        .ok_or("This font has no family name.")?
        .0
        .clone();
    let attrs = Attrs::new()
        .family(Family::Name(&family))
        .weight(face.weight)
        .style(face.style)
        .stretch(face.stretch);
    // A private database prevents project fonts from overriding IDE fonts.
    let mut system = FontSystem::new_with_locale_and_db("en-US".into(), database);
    let mut cache = SwashCache::new();
    let mut pixels = image::RgbaImage::new(WIDTH, HEIGHT);
    for (text, px, y_offset) in [
        ("The quick brown fox", 36.0, 0),
        ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", 21.0, 53),
        ("abcdefghijklmnopqrstuvwxyz", 21.0, 84),
        ("0123456789  & @ % ! ?", 21.0, 115),
    ] {
        let mut layout = Buffer::new(&mut system, Metrics::new(px, px * 1.35));
        layout.set_size(&mut system, Some((WIDTH - 16) as f32), None);
        layout.set_wrap(&mut system, cosmic_text::Wrap::None);
        layout.set_text(&mut system, text, &attrs, Shaping::Advanced);
        layout.draw(
            &mut system,
            &mut cache,
            Color::rgba(r, g, b, a),
            |x, y, _, _, color| {
                let (x, y) = (x + 8, y + y_offset);
                if x >= 0 && y >= 0 && x < WIDTH as i32 && y < HEIGHT as i32 {
                    pixels.put_pixel(
                        x as u32,
                        y as u32,
                        image::Rgba(color.as_rgba()),
                    );
                }
            },
        );
    }
    if !pixels.pixels().any(|pixel| pixel[3] != 0) {
        return Err("This font does not contain glyphs for the sample text.".into());
    }
    Ok(Image::new(
        Blob::new(Arc::new(pixels.into_raw())),
        ImageFormat::Rgba8,
        WIDTH,
        HEIGHT,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_each_sample_row_from_a_project_font() {
        let bytes = include_bytes!(
            "../../../../../extra/fonts/JetBrainsMono/JetBrainsMono-Regular.ttf"
        );
        let image = render(bytes.to_vec(), [227, 225, 220, 255]).unwrap();
        let row_has_ink = |start, end| {
            image.data.data()[start * WIDTH as usize * 4..end * WIDTH as usize * 4]
                .chunks_exact(4)
                .any(|pixel| pixel[3] > 0)
        };
        for (start, end) in [(0, 53), (53, 84), (84, 115), (115, 154)] {
            assert!(row_has_ink(start, end));
        }
        assert!(render(b"not a font".to_vec(), [255; 4]).is_err());
    }
}
