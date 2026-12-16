use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use floem::{
    IntoView, Renderer, View, ViewId,
    context::PaintCx,
    kurbo::Rect,
    peniko::{Blob, Image, ImageFormat},
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate},
    views::Decorators,
};
use image::{RgbaImage, imageops::FilterType};
use sha2::{Digest, Sha256};

use crate::{
    panel::resource_manager::Variant,
    widgets::{
        image_preview::decode_raster_at_most,
        motion::{MotionToken, motion_progress},
    },
};

const SIDE: u32 = 128;
const CACHE_LIMIT: usize = 48;
const FADE_STEPS: usize = 16;
const FADE_LIMIT: Duration = Duration::from_millis(600);

type Frame = Arc<Pixels>;
struct Entry {
    variant: Variant,
    target: Frame,
    displayed: Frame,
}

/// Retain only recently painted assets, so large inventories cannot grow this cache.
#[derive(Clone, Default)]
pub(super) struct ThumbnailCache(Rc<RefCell<VecDeque<Entry>>>);

impl ThumbnailCache {
    fn same(&self, variant: &Variant) -> Option<Frame> {
        self.0
            .borrow()
            .iter()
            .find(|entry| entry.variant == *variant)
            .map(|entry| entry.target.clone())
    }

    fn remember(&self, variant: &Variant, frame: &Frame) -> Frame {
        let mut entries = self.0.borrow_mut();
        let index = entries
            .iter()
            .position(|entry| entry.variant.path == variant.path);
        let old = index.and_then(|index| entries.remove(index));
        let displayed = old
            .map(|entry| entry.displayed)
            .unwrap_or_else(checkerboard);
        entries.push_front(Entry {
            variant: variant.clone(),
            target: frame.clone(),
            displayed: displayed.clone(),
        });
        entries.truncate(CACHE_LIMIT);
        displayed
    }

    fn displayed(&self, variant: &Variant, frame: &Frame) {
        if let Some(entry) = self
            .0
            .borrow_mut()
            .iter_mut()
            .find(|entry| entry.variant == *variant)
        {
            entry.displayed = frame.clone();
        }
    }
}

struct Pixels {
    image: Image,
    hash: [u8; 32],
}

impl Pixels {
    fn new(data: Vec<u8>) -> Self {
        let hash = Sha256::digest(&data).into();
        let image =
            Image::new(Blob::new(Arc::new(data)), ImageFormat::Rgba8, SIDE, SIDE);
        Self { image, hash }
    }

    fn data(&self) -> &[u8] {
        self.image.data.data()
    }

    fn paint(&self, cx: &mut PaintCx, rect: Rect) {
        cx.draw_img(
            floem_renderer::Img {
                img: self.image.clone(),
                hash: &self.hash,
            },
            rect,
        );
    }
}

fn checkerboard() -> Frame {
    static CHECKERBOARD: OnceLock<Frame> = OnceLock::new();
    CHECKERBOARD
        .get_or_init(|| {
            let pixels = RgbaImage::from_fn(SIDE, SIDE, |x, y| {
                image::Rgba(if ((x / 8) + (y / 8)) % 2 == 0 {
                    [59, 61, 63, 255]
                } else {
                    [48, 50, 52, 255]
                })
            });
            Arc::new(Pixels::new(pixels.into_raw()))
        })
        .clone()
}

fn checker_scrim(step: usize) -> &'static Frame {
    static SCRIMS: [OnceLock<Frame>; FADE_STEPS] =
        [const { OnceLock::new() }; FADE_STEPS];
    SCRIMS[step].get_or_init(|| {
        let mut pixels = checkerboard().data().to_vec();
        let opacity = 255 - step_alpha(step);
        for color in pixels.as_chunks_mut::<4>().0 {
            color[3] = opacity;
        }
        Arc::new(Pixels::new(pixels))
    })
}

pub(super) fn checker_thumbnail(
    content: impl IntoView + 'static,
    size: RwSignal<f32>,
    animate: bool,
) -> impl View {
    let id = ViewId::new();
    id.set_children([content]);
    let (shown, progress) = appearance(id);
    CheckerThumbnail {
        id,
        shown,
        progress,
        animate,
        started: None,
    }
    .style(move |s| {
        s.size(size.get(), size.get())
            .items_center()
            .justify_center()
    })
}

struct CheckerThumbnail {
    id: ViewId,
    shown: RwSignal<bool>,
    progress: ReadSignal<f64>,
    animate: bool,
    started: Option<Instant>,
}

impl View for CheckerThumbnail {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let Some(size) = self.id.get_size() else {
            return;
        };
        let rect = size.to_rect();
        checkerboard().paint(cx, rect);
        cx.paint_children(self.id);
        if self.animate {
            let step = animation_step(&mut self.started, self.shown, self.progress);
            if step < FADE_STEPS {
                checker_scrim(step).paint(cx, rect);
                continue_fade(cx);
            }
        }
    }
}

fn blend(old: u8, new: u8, progress: u8) -> u8 {
    let amount = u16::from(progress);
    ((u16::from(old) * (255 - amount) + u16::from(new) * amount + 127) / 255) as u8
}

fn raster(variant: &Variant) -> Option<Frame> {
    let image = decode_raster_at_most(&variant.path, SIDE).ok()?;
    let pixels =
        RgbaImage::from_raw(image.width, image.height, image.data.data().to_vec())?;
    let mut output =
        image::imageops::resize(&pixels, SIDE, SIDE, FilterType::Triangle)
            .into_raw();
    let checker = checkerboard();
    for (rgba, background) in output
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(checker.data().as_chunks::<4>().0.iter())
    {
        for channel in 0..3 {
            rgba[channel] = blend(background[channel], rgba[channel], rgba[3]);
        }
        rgba[3] = 255;
    }
    Some(Arc::new(Pixels::new(output)))
}

pub(super) fn raster_thumbnail(
    variant: Variant,
    cache: ThumbnailCache,
    size: RwSignal<f32>,
) -> Option<impl View> {
    let frame = cache.same(&variant).or_else(|| raster(&variant))?;
    let id = ViewId::new();
    let (shown, progress) = appearance(id);
    Some(
        RasterThumbnail {
            id,
            shown,
            progress,
            cache,
            variant,
            frame,
            outgoing: None,
            blended: None,
            painted: false,
            started: None,
        }
        .style(move |s| s.size(size.get(), size.get())),
    )
}

fn appearance(id: ViewId) -> (RwSignal<bool>, ReadSignal<f64>) {
    let scope = Scope::current();
    let shown = scope.create_rw_signal(false);
    let progress =
        motion_progress(MotionToken::Standard, move || shown.get(), false);
    scope.create_effect(move |_| {
        progress.get();
        id.request_paint();
    });
    (shown, progress)
}

struct RasterThumbnail {
    id: ViewId,
    shown: RwSignal<bool>,
    progress: ReadSignal<f64>,
    cache: ThumbnailCache,
    variant: Variant,
    frame: Frame,
    outgoing: Option<Frame>,
    blended: Option<(u8, Frame)>,
    painted: bool,
    started: Option<Instant>,
}

impl View for RasterThumbnail {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let Some(size) = self.id.get_size() else {
            return;
        };
        if !self.painted {
            self.painted = true;
            let previous = self.cache.remember(&self.variant, &self.frame);
            if previous.hash != self.frame.hash {
                self.outgoing = Some(previous);
            }
        }
        let step = if self.outgoing.is_some() {
            animation_step(&mut self.started, self.shown, self.progress)
        } else {
            FADE_STEPS
        };
        let progress = step_alpha(step);
        let Some(outgoing) = self.outgoing.as_ref().filter(|_| progress < 255)
        else {
            if self.outgoing.is_some() {
                self.cache.displayed(&self.variant, &self.frame);
            }
            self.outgoing = None;
            self.blended = None;
            self.frame.paint(cx, size.to_rect());
            return;
        };
        if progress == 0 {
            outgoing.paint(cx, size.to_rect());
            continue_fade(cx);
            return;
        }
        if self
            .blended
            .as_ref()
            .is_none_or(|(last, _)| *last != progress)
        {
            let blended = outgoing
                .data()
                .iter()
                .zip(self.frame.data())
                .map(|(&old, &new)| blend(old, new, progress))
                .collect();
            self.blended = Some((progress, Arc::new(Pixels::new(blended))));
        }
        if let Some((_, pixels)) = &self.blended {
            self.cache.displayed(&self.variant, pixels);
            pixels.paint(cx, size.to_rect());
        }
        continue_fade(cx);
    }
}

fn animation_step(
    start: &mut Option<Instant>,
    shown: RwSignal<bool>,
    progress: ReadSignal<f64>,
) -> usize {
    // Off-screen rows do not start an animation. An idle compositor must still
    // receive the final pixels even if the reactive timer misses its deadline.
    let start = start.get_or_insert_with(|| {
        shown.set(true);
        Instant::now()
    });
    if start.elapsed() >= FADE_LIMIT {
        FADE_STEPS
    } else {
        frame_step(progress.get_untracked())
    }
}

fn continue_fade(cx: &PaintCx) {
    // Keep Wayland presenting while these small visual transitions are active,
    // including when the inventory refresh happened with no pointer input.
    if let Some(window) = &cx.window {
        window.request_redraw();
    }
}

fn frame_step(progress: f64) -> usize {
    // Identical intermediate frames reuse the same renderer texture.
    (progress * FADE_STEPS as f64).round() as usize
}

fn step_alpha(step: usize) -> u8 {
    ((step * 255 + FADE_STEPS / 2) / FADE_STEPS) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blending_preserves_endpoints_and_interpolates_between_colors() {
        assert_eq!(blend(45, 203, 0), 45);
        assert_eq!(blend(45, 203, 255), 203);
        assert_eq!(blend(45, 203, 128), 124);
        assert_eq!(blend(203, 45, 127), 124);
        assert_eq!(blend(255, 255, 127), 255);
        assert_eq!(step_alpha(frame_step(1.0)), 255);
    }

    #[test]
    fn replacing_a_thumbnail_uses_the_last_frame_and_caps_retained_entries() {
        let cache = ThumbnailCache::default();
        let variant = |size| Variant {
            path: "image.png".into(),
            qualifier: String::new(),
            value: String::new(),
            line: 0,
            stamp: Some((std::time::SystemTime::UNIX_EPOCH, size)),
        };
        let old = Arc::new(Pixels::new(vec![90; (SIDE * SIDE * 4) as usize]));
        let new = Arc::new(Pixels::new(vec![240; old.data().len()]));
        let interim = Arc::new(Pixels::new(vec![167; old.data().len()]));
        assert_eq!(cache.remember(&variant(1), &old).hash, checkerboard().hash);
        cache.displayed(&variant(1), &interim);
        assert_eq!(cache.remember(&variant(2), &new).hash, interim.hash);
        assert_eq!(cache.same(&variant(2)).unwrap().hash, new.hash);
        assert!(cache.same(&variant(1)).is_none());
        for n in 0..=CACHE_LIMIT {
            let mut item = variant(0);
            item.path = format!("image-{n}.png").into();
            cache.remember(&item, &old);
        }
        assert_eq!(cache.0.borrow().len(), CACHE_LIMIT);
        assert!(cache.same(&variant(2)).is_none());
    }
}
