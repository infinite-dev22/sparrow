use std::sync::Arc;

use floem::{
    Renderer,
    context::PaintCx,
    peniko::{
        Blob, Image, ImageFormat,
        kurbo::{Rect, Size},
    },
};
use floem_renderer::Img;
use image::{RgbaImage, imageops::crop_imm};
use sha2::{Digest, Sha256};

// Vger packs images into a shared atlas. Small tiles let it reclaim space as
// frames change and let unchanged parts of the preview reuse cached pixels.
const TILE_SIZE: u32 = 96;

pub(super) struct Frame {
    pub image: Image,
    tiles: Vec<Tile>,
}

struct Tile {
    bounds: Rect,
    image: Image,
    hash: [u8; 32],
}

impl Frame {
    pub fn new(pixels: RgbaImage) -> Self {
        let (width, height) = pixels.dimensions();
        let mut tiles = Vec::new();
        for y in (0..height).step_by(TILE_SIZE as usize) {
            for x in (0..width).step_by(TILE_SIZE as usize) {
                let tile_width = TILE_SIZE.min(width - x);
                let tile_height = TILE_SIZE.min(height - y);
                let tile =
                    crop_imm(&pixels, x, y, tile_width, tile_height).to_image();
                let mut hash = Sha256::new();
                hash.update(tile_width.to_le_bytes());
                hash.update(tile_height.to_le_bytes());
                hash.update(tile.as_raw());
                tiles.push(Tile {
                    bounds: Rect::new(
                        x.into(),
                        y.into(),
                        (x + tile_width).into(),
                        (y + tile_height).into(),
                    ),
                    image: rgba_image(tile),
                    hash: hash.finalize().into(),
                });
            }
        }
        Self {
            image: rgba_image(pixels),
            tiles,
        }
    }

    pub fn paint(&self, cx: &mut PaintCx, size: Size) {
        let scale_x = size.width / f64::from(self.image.width);
        let scale_y = size.height / f64::from(self.image.height);
        for tile in &self.tiles {
            let bounds = tile.bounds;
            // Round shared edges identically while scaling the last frame during resize.
            let bounds = Rect::new(
                (bounds.x0 * scale_x).round(),
                (bounds.y0 * scale_y).round(),
                (bounds.x1 * scale_x).round(),
                (bounds.y1 * scale_y).round(),
            );
            if !bounds.is_zero_area() {
                cx.draw_img(
                    Img {
                        img: tile.image.clone(),
                        hash: &tile.hash,
                    },
                    bounds,
                );
            }
        }
    }
}

fn rgba_image(pixels: RgbaImage) -> Image {
    let (width, height) = pixels.dimensions();
    Image::new(
        Blob::new(Arc::new(pixels.into_raw())),
        ImageFormat::Rgba8,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn preview_tiles_keep_edges_and_reuse_unchanged_pixels() {
        let mut pixels = RgbaImage::from_pixel(200, 98, Rgba([12, 34, 56, 255]));
        let before = Frame::new(pixels.clone());
        assert_eq!(before.tiles.len(), 6);
        assert_eq!(before.tiles[0].hash, before.tiles[1].hash);
        assert_eq!(before.tiles[5].bounds, Rect::new(192.0, 96.0, 200.0, 98.0));
        assert_eq!(
            (before.tiles[5].image.width, before.tiles[5].image.height),
            (8, 2)
        );

        pixels.put_pixel(199, 97, Rgba([255, 0, 0, 255]));
        let after = Frame::new(pixels.clone());
        assert_eq!(after.tiles[0].hash, before.tiles[0].hash);
        assert_ne!(after.tiles[5].hash, before.tiles[5].hash);
        assert_eq!(after.image.data.data(), pixels.as_raw());
    }
}
