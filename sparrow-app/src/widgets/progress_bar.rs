//! Paint-only progress animation: no layout or SVG parsing on animation frames.
use crate::config::{SparrowConfig, color::SparrowColor};
use floem::{
    Renderer, View, ViewId,
    peniko::{Color, kurbo::Rect},
    reactive::{Memo, ReadSignal, RwSignal, SignalGet, create_effect, create_memo},
    views::Decorators,
};
use std::sync::Arc;

/// Shows a percentage or an indeterminate indicator when the percentage is unknown.
/// The caller supplies elapsed seconds so multiple bars share one animation clock.
pub fn progress_bar(
    percentage: impl Fn() -> Option<u32> + 'static,
    phase: RwSignal<f64>,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    let target = create_memo(move |_| percentage().map(|p| p.min(100)));
    let reduced = create_memo(|_| crate::system_motion::workbench_reduces_motion());
    let id = ViewId::new();
    create_effect(move |_| {
        let target = target.get();
        if target.is_none() && !reduced.get() {
            phase.get();
        }
        config.get();
        id.request_paint();
    });
    ProgressBar {
        id,
        target,
        reduced,
        phase,
        config,
    }
    .style(|s| s.pointer_events_none())
}
struct ProgressBar {
    id: ViewId,
    target: Memo<Option<u32>>,
    reduced: Memo<bool>,
    phase: RwSignal<f64>,
    config: ReadSignal<Arc<SparrowConfig>>,
}
fn gradient_alpha(position: f64) -> f64 {
    (std::f64::consts::PI * position.clamp(0.0, 1.0))
        .sin()
        .powi(2)
}
impl View for ProgressBar {
    fn id(&self) -> ViewId {
        self.id
    }
    fn paint(&mut self, cx: &mut floem::context::PaintCx) {
        let rect = self.id.get_content_rect();
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let config = self.config.get_untracked();
        let accent = config.color(SparrowColor::EDITOR_LINK);
        let track = config.color(SparrowColor::PANEL_HOVERED_BACKGROUND);
        let rounded = rect.to_rounded_rect(rect.height() / 2.0);
        cx.fill(&rounded, track, 0.0);
        if let Some(target) = self.target.get_untracked() {
            let fill = Rect::new(
                rect.x0,
                rect.y0,
                rect.x0 + rect.width() * f64::from(target) / 100.0,
                rect.y1,
            );
            cx.fill(&fill.to_rounded_rect(rect.height() / 2.0), accent, 0.0);
        } else if self.reduced.get_untracked() {
            // Dashes across the entire track communicate that the total is unknown.
            let step = rect.width() / 7.0;
            for index in 0..7 {
                let center = rect.x0 + step * (f64::from(index) + 0.5);
                let dash = Rect::new(
                    center - step * 0.28,
                    rect.y0,
                    center + step * 0.28,
                    rect.y1,
                );
                cx.fill(&dash.to_rounded_rect(rect.height() / 2.0), accent, 0.0);
            }
        } else {
            let phase = (self.phase.get_untracked() / 1.6).fract();
            let width = rect.width() * 0.65;
            let left = rect.x0 - width + phase * (rect.width() + width);
            // Small solid strips work on every renderer, including software and
            // Wayland backends with incomplete gradient-brush support.
            let color = accent.to_rgba8();
            cx.save();
            cx.clip(&rounded);
            for index in 0..64 {
                let t = (index as f64 + 0.5) / 64.0;
                let alpha = gradient_alpha(t);
                let highlight = 0.22 * alpha;
                let channel =
                    |c: u8| (c as f64 + (255.0 - c as f64) * highlight) as u8;
                let color = Color::from_rgba8(
                    channel(color.r),
                    channel(color.g),
                    channel(color.b),
                    (255.0 * alpha) as u8,
                );
                let x = left + width * index as f64 / 64.0;
                cx.fill(
                    &Rect::new(x, rect.y0, x + width / 64.0 + 0.1, rect.y1),
                    color,
                    0.0,
                );
            }
            cx.restore();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_highlight_is_clear_at_both_edges() {
        assert!(gradient_alpha(0.0) < 0.001);
        assert!(gradient_alpha(1.0) < 0.001);
        assert!(gradient_alpha(0.5) > 0.999);
    }
}
