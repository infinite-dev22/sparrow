use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use floem::{
    Renderer, View,
    action::{TimerToken, exec_after},
    peniko::Color,
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate},
    text::Weight,
    views::{Decorators, empty, label, stack},
};

use sparrow_motion::{MotionSettings, SystemMotionPreference};

use crate::{
    config::{SparrowConfig, color::SparrowColor},
    widgets::dialog_frame::dialog_frame,
};

use super::{
    startup_logo,
    startup_timing::{self, Stage},
};

const FRAME_INTERVAL: Duration = Duration::from_millis(16);
// Give the native surface a frame to present before constructing the workbench.
const SPLASH_PRESENT_INTERVAL: Duration = Duration::from_millis(34);
const MINIMUM_SPLASH_DURATION: Duration = Duration::from_millis(1800);
const SHELL_DEADLINE: Duration = Duration::from_secs(3);
pub(super) const TRACK_WIDTH: f64 = 160.0;
pub(super) const SEGMENT_WIDTH: f64 = 48.0;

pub(super) fn halo_diameter(time: f64, base: f64, amplitude: f64) -> f64 {
    base + (time * std::f64::consts::TAU / 3.6).sin() * amplitude
}

pub(super) fn progress_offset(time: f64) -> f64 {
    (TRACK_WIDTH - SEGMENT_WIDTH)
        * (1.0 - (time * std::f64::consts::TAU / 3.2).cos())
        / 2.0
}

fn splash_handoff_delay(elapsed: Duration) -> Duration {
    MINIMUM_SPLASH_DURATION
        .saturating_sub(elapsed)
        .max(SPLASH_PRESENT_INTERVAL)
}

fn luminance(color: Color) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let color_rgb = color.to_rgba8();
    0.2126 * linear(color_rgb.r)
        + 0.7152 * linear(color_rgb.g)
        + 0.0722 * linear(color_rgb.b)
}

// Adaptive fallback because the supplied API exposes no foreground/muted keys.
// Replace this helper with your real configured text colors when available.
// Colors are checked against an opaque configured window background.
fn text_palette(background: Color) -> [Color; 3] {
    let background_luminance = luminance(background);
    let white_contrast = 1.05 / (background_luminance + 0.05);
    let black_contrast = (background_luminance + 0.05) / 0.05;
    let (preferred, neutral) = if white_contrast >= black_contrast {
        (
            [
                Color::from_rgb8(237, 243, 251),
                Color::from_rgb8(145, 161, 183),
                Color::from_rgb8(125, 141, 163),
            ],
            255.0,
        )
    } else {
        (
            [
                Color::from_rgb8(27, 42, 62),
                Color::from_rgb8(96, 115, 138),
                Color::from_rgb8(107, 123, 142),
            ],
            0.0,
        )
    };
    preferred.map(|color| {
        // Move muted colors toward white/black only when contrast requires it.
        for step in 0..=16 {
            let amount = f64::from(step) / 16.0;
            let channel = |value: u8| {
                (f64::from(value) + (neutral - f64::from(value)) * amount).round()
                    as u8
            };
            let color_rgb = color.to_rgba8();
            let candidate = Color::from_rgb8(
                channel(color_rgb.r),
                channel(color_rgb.g),
                channel(color_rgb.b),
            );
            let foreground_luminance = luminance(candidate);
            let contrast = (foreground_luminance.max(background_luminance) + 0.05)
                / (foreground_luminance.min(background_luminance) + 0.05);
            if contrast >= 4.5 {
                return candidate;
            }
        }
        Color::from_rgb8(neutral as u8, neutral as u8, neutral as u8)
    })
}

struct Startup {
    open: Option<Box<dyn FnOnce()>>,
    animation: Option<TimerToken>,
    deadline: Option<TimerToken>,
    handoff: Option<TimerToken>,
    slow_notice: Option<TimerToken>,
    committed: bool,
    closed: bool,
}

type SharedStartup = Rc<RefCell<Startup>>;

fn animation_should_continue(state: &Startup) -> bool {
    !state.closed
}

fn animate(elapsed: RwSignal<Option<f64>>, started: Instant, state: SharedStartup) {
    let next = Rc::clone(&state);
    let token = exec_after(FRAME_INTERVAL, move |_| {
        let time = started.elapsed().as_secs_f64();
        let should_continue = {
            let mut state = next.borrow_mut();
            state.animation = None;
            if state.closed {
                return;
            }
            animation_should_continue(&state)
        };
        if elapsed.try_update(|t| *t = Some(time)).is_some() && should_continue {
            animate(elapsed, started, next);
        }
    });
    state.borrow_mut().animation = Some(token);
}

// Used by both WindowClosed and view removal. Idempotent because both may fire.
fn dispose_startup(scope: Scope, state: &SharedStartup) {
    let (timers, abandoned_open) = {
        let mut state = state.borrow_mut();
        if state.closed {
            return;
        }
        state.closed = true;
        (
            [
                state.animation.take(),
                state.deadline.take(),
                state.handoff.take(),
                state.slow_notice.take(),
            ],
            state.open.take(),
        )
    };
    for timer in timers.into_iter().flatten() {
        timer.cancel();
    }
    // User captures are released after dropping the RefCell borrow.
    drop(abandoned_open);
    scope.dispose();
}

fn open_workspace(state: &SharedStartup) {
    let open = {
        let mut state = state.borrow_mut();
        if state.closed {
            return;
        }
        state.open.take()
    };
    // open() may synchronously remove this view; never retain a mutable borrow.
    if let Some(open) = open {
        startup_timing::mark(Stage::HandoffRequested);
        open();
    }
}

pub(super) fn view(
    config: ReadSignal<Arc<SparrowConfig>>,
    inherit_shell: bool,
    open: impl FnOnce() + 'static,
) -> impl View {
    let splash_started = Instant::now();
    let scope = Scope::new();
    let elapsed = scope.create_rw_signal(None::<f64>);
    let ready = scope.create_rw_signal(false);
    let state = Rc::new(RefCell::new(Startup {
        open: Some(Box::new(open)),
        animation: None,
        deadline: None,
        handoff: None,
        slow_notice: None,
        committed: false,
        closed: false,
    }));

    if !config.get_untracked().ui.reduce_motion {
        let motion_state = Rc::clone(&state);
        let start_motion = move |system_preference| {
            let should_animate = startup_motion_enabled(system_preference);
            if should_animate && !motion_state.borrow().closed {
                elapsed.set(Some(0.0));
                animate(elapsed, Instant::now(), motion_state);
            }
        };
        // AppKit exposes the setting on the main thread. Portal and Windows
        // queries can wait on other processes, so keep them off the UI thread.
        #[cfg(target_os = "macos")]
        start_motion(futures_lite::future::block_on(
            crate::system_motion::read_system_motion_preference(),
        ));
        #[cfg(not(target_os = "macos"))]
        {
            let deliver = floem::ext_event::create_ext_action(scope, start_motion);
            std::thread::spawn(move || {
                deliver(futures_lite::future::block_on(
                    crate::system_motion::read_system_motion_preference(),
                ));
            });
        }
    }

    let timeout_state = Rc::clone(&state);
    let deadline = exec_after(SHELL_DEADLINE, move |_| {
        {
            let mut state = timeout_state.borrow_mut();
            state.deadline = None;
            if state.closed || state.committed || state.open.is_none() {
                return;
            }
            state.committed = true;
        }
        if inherit_shell {
            tracing::warn!("Login shell environment did not arrive before startup");
        }
        // Preserve the existing three-second fallback; no extra cosmetic delay.
        open_workspace(&timeout_state);
    });
    state.borrow_mut().deadline = Some(deadline);
    let slow = scope.create_rw_signal(false);
    state.borrow_mut().slow_notice =
        Some(exec_after(Duration::from_secs(10), move |_| {
            slow.set(true);
        }));

    let deliver_state = Rc::clone(&state);
    let deliver = floem::ext_event::create_ext_action(scope, move |environment| {
        let deadline = {
            let mut state = deliver_state.borrow_mut();
            if state.closed || state.committed || state.open.is_none() {
                return;
            }
            state.committed = true;
            state.deadline.take()
        };
        if let Some(timer) = deadline {
            timer.cancel();
        }
        super::apply_shell_env(environment);
        ready.set(true);

        let handoff = Rc::clone(&deliver_state);
        let timer =
            exec_after(splash_handoff_delay(splash_started.elapsed()), move |_| {
                handoff.borrow_mut().handoff = None;
                open_workspace(&handoff);
            });
        deliver_state.borrow_mut().handoff = Some(timer);
    });
    std::thread::spawn(move || {
        deliver(if inherit_shell {
            super::read_shell_env()
        } else {
            String::new()
        });
    });

    let palette = scope.create_memo(move |_| SplashPalette::new(&config.get()));
    let cleanup_state = Rc::clone(&state);
    let content = surface(
        move || palette.get(),
        elapsed,
        true,
        move || {
            if slow.get() {
                "Startup is taking longer than usual…"
            } else if ready.get() {
                "Opening workspace…"
            } else if inherit_shell {
                "Loading shell environment…"
            } else {
                "Preparing workspace…"
            }
        },
    )
    .on_cleanup(move || dispose_startup(scope, &cleanup_state));

    dialog_frame(
        content,
        config
            .get_untracked()
            .color(SparrowColor::SPARROW_WINDOW_BACKGROUND),
    )
    .on_resize(|rect| {
        if rect.width() > 0.0 && rect.height() > 0.0 {
            startup_timing::mark(Stage::SplashLayout);
        }
    })
    .on_event_cont(floem::event::EventListener::WindowClosed, move |_| {
        dispose_startup(scope, &state);
    })
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct SplashPalette {
    pub(super) background: Color,
    pub(super) accent: Color,
    pub(super) text: [Color; 3],
}

impl SplashPalette {
    pub(super) fn new(config: &SparrowConfig) -> Self {
        let background = config.color(SparrowColor::SPARROW_WINDOW_BACKGROUND);
        Self {
            background,
            accent: config.color(SparrowColor::EDITOR_LINK),
            text: text_palette(background),
        }
    }
}

pub(super) fn surface(
    palette: impl Fn() -> SplashPalette + Copy + 'static,
    elapsed: RwSignal<Option<f64>>,
    record_startup_timing: bool,
    status: impl Fn() -> &'static str + 'static,
) -> impl View {
    let identity = stack((
        stack((
            empty().style(move |s| {
                let diameter =
                    halo_diameter(elapsed.get().unwrap_or_default(), 152.0, 6.0);
                s.absolute()
                    .size(diameter, diameter)
                    .border_radius(diameter / 2.0)
                    .box_shadow_blur(32.0)
                    .box_shadow_color(palette().accent.multiply_alpha(0.04))
                    .background(palette().accent.multiply_alpha(0.025))
            }),
            empty().style(move |s| {
                let diameter =
                    halo_diameter(elapsed.get().unwrap_or_default(), 126.0, 4.0);
                s.absolute()
                    .size(diameter, diameter)
                    .border_radius(diameter / 2.0)
                    .background(palette().accent.multiply_alpha(0.035))
            }),
            empty().style(move |s| {
                let diameter =
                    halo_diameter(elapsed.get().unwrap_or_default(), 102.0, 2.0);
                s.absolute()
                    .size(diameter, diameter)
                    .border_radius(diameter / 2.0)
                    .background(palette().accent.multiply_alpha(0.045))
            }),
            startup_logo::view(elapsed, record_startup_timing),
        ))
        .style(|s| s.size(168.0, 160.0).items_center().justify_center()),
        label(|| "Sparrow").style(|s| {
            s.font_size(40.0)
                .font_weight(Weight::MEDIUM)
                .margin_top(5.0)
        }),
        label(|| "Dart & Flutter IDE").style(move |s| {
            s.font_size(13.0).margin_top(8.0).color(palette().text[1])
        }),
        stack((empty().style(move |s| {
            s.absolute()
                .inset_left(progress_offset(elapsed.get().unwrap_or_default()))
                .inset_top(0.0)
                .size(SEGMENT_WIDTH, 4.0)
                .border_radius(5.0)
                .background(palette().accent)
        }),))
        .style(move |s| {
            s.size(TRACK_WIDTH, 4.0)
                .margin_top(34.0)
                .border_radius(5.0)
                .background(palette().accent.multiply_alpha(0.14))
        }),
        label(status).style(move |s| {
            s.font_size(11.0)
                .margin_top(13.0)
                .height(18.0)
                .color(palette().text[1])
        }),
    ))
    .style(|s| {
        s.flex_col()
            .items_center()
            .justify_center()
            .margin_top(-56.0)
    });

    stack((
        identity,
        label(|| "Built with Rust").style(move |s| {
            s.absolute()
                .inset_bottom(22.0)
                .font_size(11.0)
                .color(palette().text[2])
        }),
    ))
    .style(move |s| {
        let colors = palette();
        s.size_full()
            .items_center()
            .justify_center()
            .background(colors.background)
            .color(colors.text[0])
    })
}

const MAXIMIZE_WAIT: Duration = Duration::from_millis(750);

struct FirstWorkbenchFrame {
    id: floem::ViewId,
    child: floem::ViewId,
    config: ReadSignal<Arc<SparrowConfig>>,
    ui_scale: ReadSignal<f64>,
    splash: Option<floem::window::WindowId>,
    maximize: bool,
    maximize_requested: Option<Instant>,
}

pub(super) fn first_workbench_frame(
    view: impl View + 'static,
    config: ReadSignal<Arc<SparrowConfig>>,
    ui_scale: ReadSignal<f64>,
    maximize: bool,
    splash: floem::window::WindowId,
) -> impl View {
    use floem::IntoView;

    let id = floem::ViewId::new();
    let child = view.id();
    id.set_children([view.into_any()]);
    FirstWorkbenchFrame {
        id,
        child,
        config,
        ui_scale,
        splash: Some(splash),
        maximize,
        maximize_requested: None,
    }
    .style(|style| style.flex_col().size_full())
    .on_event(floem::event::EventListener::KeyUp, move |event| {
        // Floem sends unhandled keys to the native window's root view.
        // The startup wrapper remains that root after the splash closes.
        if let floem::event::Event::KeyUp(key) = event
            && key.key.logical_key
                == floem::keyboard::Key::Named(floem::keyboard::NamedKey::Escape)
            && crate::editor::view::diff_markers::dismiss_hunk_popover(child)
        {
            return floem::event::EventPropagation::Stop;
        }
        floem::event::EventPropagation::Continue
    })
}

impl View for FirstWorkbenchFrame {
    fn id(&self) -> floem::ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut floem::context::PaintCx) {
        let size =
            self.child
                .get_layout()
                .map_or(floem::kurbo::Size::ZERO, |layout| {
                    floem::kurbo::Size::new(
                        f64::from(layout.size.width),
                        f64::from(layout.size.height),
                    )
                });
        let background = self
            .config
            .get_untracked()
            .color(SparrowColor::SPARROW_WINDOW_BACKGROUND);
        if self.splash.is_some() {
            let Some(window) = cx.window.clone() else {
                return;
            };
            let pixels = window.surface_size();
            let scale = window.scale_factor() * self.ui_scale.get_untracked();
            let surface = floem::kurbo::Size::new(
                f64::from(pixels.width) / scale,
                f64::from(pixels.height) / scale,
            );

            // The native surface can be visible before Floem sizes the root.
            // Paint the startup backdrop against the surface, even with no layout.
            cx.fill(&surface.to_rect().expand(), background.with_alpha(1.0), 0.0);
            let layout_ready = layout_covers_surface(size, surface);
            let waiting_to_maximize = self.maximize && !window.is_maximized();
            if layout_ready
                && waiting_to_maximize
                && self.maximize_requested.is_none()
            {
                self.maximize_requested = Some(Instant::now());
                window.set_maximized(true);
                let id = self.id;
                exec_after(MAXIMIZE_WAIT, move |_| id.request_paint());
            }
            if !layout_ready {
                return;
            }
            if waiting_to_maximize
                && self
                    .maximize_requested
                    .is_some_and(|requested| requested.elapsed() < MAXIMIZE_WAIT)
            {
                return;
            }
        } else {
            cx.fill(&size.to_rect(), background, 0.0);
        }

        cx.paint_view(self.child);
        if let Some(splash) = self.splash.take() {
            startup_timing::mark(Stage::WorkbenchPainted);
            if let Some(window) = &cx.window {
                let surface = window.surface_size();
                startup_timing::workbench_surface(
                    window.scale_factor(),
                    surface.width,
                    surface.height,
                );
            }
            // Let Floem finish presenting the frame before closing the splash.
            exec_after(Duration::ZERO, move |_| floem::close_window(splash));
        }
    }
}

fn startup_motion_enabled(system_preference: SystemMotionPreference) -> bool {
    !MotionSettings {
        system_preference,
        app_reduce_motion: false,
    }
    .reduce_motion()
}

fn layout_covers_surface(
    layout: floem::kurbo::Size,
    surface: floem::kurbo::Size,
) -> bool {
    surface.width > 0.0
        && surface.height > 0.0
        && (layout.width - surface.width).abs() <= 1.0
        && (layout.height - surface.height).abs() <= 1.0
}

#[cfg(test)]
mod tests {
    use super::{
        MINIMUM_SPLASH_DURATION, SPLASH_PRESENT_INTERVAL, Startup,
        animation_should_continue, layout_covers_surface, splash_handoff_delay,
        startup_motion_enabled,
    };
    use floem::kurbo::Size;
    use sparrow_motion::SystemMotionPreference;
    use std::time::Duration;

    mod facets {
        include!(concat!(env!("OUT_DIR"), "/startup_logo_facets.rs"));
    }

    #[test]
    fn generated_startup_logo_preserves_original_pixels_at_three_scales() {
        let original = include_str!("../../../icons/sparrow/sparrow_logo.svg");
        let generated = super::startup_logo::LOGO;
        let logo = roxmltree::Document::parse(generated).unwrap();
        let view_box = logo.root_element().attribute("viewBox").unwrap();
        assert!(!generated.contains("Untitled-2"));
        assert!(!generated.contains("<metadata"));
        assert_eq!(facets::PATHS.len(), 27);
        let reconstructed = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{view_box}\">{}</svg>",
            facets::PATHS.join(""),
        );

        let render = |svg: &str, scale: u32| {
            let tree =
                resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
                    .unwrap();
            let mut pixels =
                resvg::tiny_skia::Pixmap::new(84 * scale, 84 * scale).unwrap();
            let size = tree.size();
            let fit = (pixels.width() as f32 / size.width())
                .min(pixels.height() as f32 / size.height());
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(fit, fit),
                &mut pixels.as_mut(),
            );
            pixels
        };
        for scale in 1..=3 {
            let reference = render(original, scale);
            assert!(reference.data().chunks_exact(4).any(|rgba| rgba[3] > 0));
            assert_eq!(
                render(generated, scale).data(),
                reference.data(),
                "bundled SVG at {scale}x"
            );
            assert_eq!(
                render(&reconstructed, scale).data(),
                reference.data(),
                "facet fragments at {scale}x"
            );
        }
    }

    #[test]
    fn startup_disables_animation_when_the_system_requests_reduced_motion() {
        assert!(!startup_motion_enabled(SystemMotionPreference::Reduce));
        assert!(startup_motion_enabled(SystemMotionPreference::NoPreference));
        assert!(startup_motion_enabled(SystemMotionPreference::Unavailable));
    }

    #[test]
    fn splash_handoff_waits_for_the_animation_but_not_for_slow_startups() {
        assert_eq!(
            splash_handoff_delay(Duration::ZERO),
            MINIMUM_SPLASH_DURATION
        );
        assert_eq!(
            splash_handoff_delay(Duration::from_millis(1200)),
            Duration::from_millis(600)
        );
        assert_eq!(
            splash_handoff_delay(MINIMUM_SPLASH_DURATION),
            SPLASH_PRESENT_INTERVAL
        );
        assert_eq!(
            splash_handoff_delay(Duration::from_secs(3)),
            SPLASH_PRESENT_INTERVAL
        );
    }

    #[test]
    fn splash_animation_continues_after_workspace_handoff_until_closed() {
        let mut state = Startup {
            open: None,
            animation: None,
            deadline: None,
            handoff: None,
            slow_notice: None,
            committed: true,
            closed: false,
        };

        assert!(animation_should_continue(&state));
        state.closed = true;
        assert!(!animation_should_continue(&state));
    }

    #[test]
    fn startup_rejects_partial_and_unconfigured_workbench_frames() {
        let maximized = Size::new(1920.0, 1048.0);
        assert!(!layout_covers_surface(Size::new(700.0, 300.0), maximized));
        assert!(!layout_covers_surface(Size::ZERO, Size::ZERO));
        assert!(layout_covers_surface(maximized, maximized));
        assert!(layout_covers_surface(
            Size::new(1279.5, 698.5),
            Size::new(1280.0, 699.0)
        ));
    }
}
