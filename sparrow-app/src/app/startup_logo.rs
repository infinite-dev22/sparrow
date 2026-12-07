//! Startup logo assembly. The original SVG is used for the static and settled logo.

use std::{fmt::Write, sync::OnceLock};

use floem::{
    IntoView, Renderer, View, ViewId,
    context::PaintCx,
    kurbo::{Affine, BezPath, Join, Point, Shape, Stroke, Vec2},
    peniko::Color,
    reactive::{RwSignal, SignalGet, create_effect},
    views::{Decorators, svg},
};

use super::startup_timing::{self, Stage};
include!(concat!(env!("OUT_DIR"), "/startup_logo_geometry.rs"));

pub(super) const LOGO: &str =
    include_str!(concat!(env!("OUT_DIR"), "/startup_logo.svg"));
pub(super) const EDGE: f64 = 84.0;
const ASSEMBLY_END: f64 = 0.72;
pub(super) const RESOLVE_END: f64 = 0.96;
const FACET_DURATION: f64 = 0.38;

struct Facet {
    path: BezPath,
    center: Point,
    displacement: Vec2,
    delay: f64,
    color: Color,
    stroke: f64,
}

fn facets() -> &'static [Facet] {
    static FACETS: OnceLock<Vec<Facet>> = OnceLock::new();
    FACETS.get_or_init(|| {
        let [x, y, width, height] = VIEW_BOX;
        let scale = EDGE / width.max(height);
        let origin =
            Vec2::new((EDGE - width * scale) / 2.0, (EDGE - height * scale) / 2.0);
        let transform = Affine::translate(origin)
            * Affine::scale(scale)
            * Affine::translate((-x, -y));
        let midpoint = Point::new(EDGE / 2.0, EDGE / 2.0);
        GEOMETRY
            .iter()
            .enumerate()
            .map(|(index, &(data, [r, g, b], stroke))| {
                let path = transform
                    * BezPath::from_svg(data).expect("generated logo path");
                let center = path.bounding_box().center();
                let direction = center - midpoint;
                let distance = direction.hypot() / midpoint.to_vec2().hypot();
                let jitter = ((index * 17 + 3) % 11) as f64 * 0.002;
                Facet {
                    path,
                    center,
                    displacement: direction * 0.45,
                    delay: if index == 0 {
                        0.0
                    } else {
                        distance * 0.31 + jitter
                    },
                    color: Color::from_rgb8(r, g, b),
                    stroke: stroke * scale,
                }
            })
            .collect()
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    opacity: f32,
    transform: Affine,
    scale: f64,
}

fn pose(facet: &Facet, time: f64) -> Pose {
    let fraction = ((time - facet.delay) / FACET_DURATION).clamp(0.0, 1.0);
    let remaining = (1.0 - fraction).powi(3);
    let scale = 1.0 - remaining * 0.18;
    Pose {
        opacity: (0.35 + (1.0 - remaining) * 0.65) as f32,
        transform: Affine::translate(facet.displacement * remaining)
            * Affine::scale_about(scale, facet.center),
        scale,
    }
}

fn sweep(facet: &Facet, time: f64) -> f32 {
    let phase =
        ((time - ASSEMBLY_END) / (RESOLVE_END - ASSEMBLY_END)).clamp(0.0, 1.0);
    let position = facet.center.x / EDGE;
    let distance = (position - (-0.25 + 1.5 * phase)).abs();
    ((1.0 - 4.0 * distance).max(0.0) * 0.16) as f32
}

fn highlight_color(palette: &[Facet]) -> Color {
    palette
        .iter()
        .map(|facet| facet.color)
        .max_by_key(|color| {
            let c = color.to_rgba8();
            u16::from(c.r) + u16::from(c.g) + u16::from(c.b)
        })
        .unwrap_or(Color::TRANSPARENT)
}

fn facet_color(facet: &Facet, highlight: Color, time: f64) -> Color {
    facet.color.lerp_rect(highlight, sweep(facet, time))
}

/// Emit the same facet poses, colours and stroke joins used by the live logo.
pub(super) fn write_frame_svg(svg: &mut String, time: f64) -> std::fmt::Result {
    if time >= RESOLVE_END {
        svg.push_str(&LOGO.replacen(
            "<svg ",
            &format!(r#"<svg width="{EDGE}" height="{EDGE}" "#),
            1,
        ));
        return Ok(());
    }

    let palette = facets();
    let highlight = highlight_color(palette);
    for facet in palette {
        let pose = pose(facet, time);
        if pose.opacity <= 0.0 {
            continue;
        }
        let [a, b, c, d, e, f] = pose.transform.as_coeffs();
        let color = facet_color(facet, highlight, time).to_rgba8();
        writeln!(
            svg,
            r##"<path d="{}" transform="matrix({a} {b} {c} {d} {e} {f})" fill="#{:02x}{:02x}{:02x}" stroke="#{:02x}{:02x}{:02x}" fill-opacity="{}" stroke-opacity="{}" stroke-width="{}" stroke-linejoin="round"/>"##,
            facet.path.to_svg(),
            color.r,
            color.g,
            color.b,
            color.r,
            color.g,
            color.b,
            pose.opacity,
            pose.opacity,
            facet.stroke,
        )?;
    }
    Ok(())
}

struct AnimatedLogo {
    id: ViewId,
    finished: ViewId,
    time: RwSignal<Option<f64>>,
    scratch: BezPath,
    animated: bool,
    record_startup_timing: bool,
}

pub(super) fn view(
    time: RwSignal<Option<f64>>,
    record_startup_timing: bool,
) -> impl View {
    let id = ViewId::new();
    let finished = svg(|| LOGO.to_owned()).style(|s| s.size(EDGE, EDGE));
    let finished_id = finished.id();
    id.set_children([finished.into_any()]);
    create_effect(move |_| {
        time.get();
        id.request_paint();
    });
    AnimatedLogo {
        id,
        finished: finished_id,
        time,
        scratch: BezPath::new(),
        animated: false,
        record_startup_timing,
    }
    .style(|s| s.size(EDGE, EDGE))
}

impl View for AnimatedLogo {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let Some(time) =
            self.time.get_untracked().filter(|time| *time < RESOLVE_END)
        else {
            cx.paint_view(self.finished);
            return;
        };
        if !self.animated {
            self.animated = true;
            if self.record_startup_timing {
                startup_timing::mark(Stage::LogoAnimated);
            }
        }
        let palette = facets();
        let highlight = highlight_color(palette);
        for facet in palette {
            let pose = pose(facet, time);
            if pose.opacity <= 0.0 {
                continue;
            }
            self.scratch.truncate(0);
            self.scratch.extend(
                facet
                    .path
                    .elements()
                    .iter()
                    .map(|element| pose.transform * *element),
            );
            let color = facet_color(facet, highlight, time);
            let brush = color.multiply_alpha(pose.opacity);
            cx.fill(&self.scratch, brush, 0.0);
            let stroke =
                Stroke::new(facet.stroke * pose.scale).with_join(Join::Round);
            cx.stroke(&self.scratch, brush, &stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembly_uses_logo_geometry_and_settles_before_sweep() {
        let geometry = facets();
        assert_eq!(geometry.len(), 27);
        assert!(geometry.iter().any(|facet| facet.displacement.x < 0.0));
        assert!(geometry.iter().any(|facet| facet.displacement.x > 0.0));
        for facet in geometry {
            assert!(pose(facet, 0.0).opacity > 0.0);
            let settled = pose(facet, ASSEMBLY_END);
            assert_eq!(settled.opacity, 1.0);
            assert_eq!(settled.transform, Affine::IDENTITY);
            assert_eq!(sweep(facet, RESOLVE_END), 0.0);
        }
        let middle = geometry
            .iter()
            .find(|facet| (facet.center.x - EDGE / 2.0).abs() < 10.0)
            .unwrap();
        assert!(sweep(middle, (ASSEMBLY_END + RESOLVE_END) / 2.0) > 0.0);
    }

    #[test]
    fn initial_animation_frame_shows_moving_facets_without_a_static_underlay() {
        let mut frame = String::new();
        write_frame_svg(&mut frame, 0.0).unwrap();

        assert!(!frame.contains("<svg"));
        assert_eq!(frame.matches("<path ").count(), facets().len());
        assert!(facets().iter().all(|facet| {
            let pose = pose(facet, 0.0);
            pose.opacity > 0.0
        }));
        assert!(
            facets()
                .iter()
                .any(|facet| pose(facet, 0.0).transform != Affine::IDENTITY)
        );
    }
}
