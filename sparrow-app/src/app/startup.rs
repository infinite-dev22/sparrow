use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use floem::{
    Renderer, View,
    action::{exec_after, TimerToken},
    peniko::Color,
    reactive::{ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate},
    text::Weight,
    views::{Decorators, empty, label, stack, svg},
};

use crate::{
    config::{SparrowConfig, color::SparrowColor},
    widgets::dialog_frame::dialog_frame,
};

// Replace with your existing accessibility preference when one is available.
// No platform API or new SparrowConfig field is assumed here.
const REDUCED_MOTION: bool = false;
const FRAME_INTERVAL: Duration = Duration::from_millis(30);
const SHELL_DEADLINE: Duration = Duration::from_secs(3);
const HANDOFF_DELAY: Duration = Duration::from_millis(140);
const TRACK_WIDTH: f64 = 160.0;
const SEGMENT_WIDTH: f64 = 48.0;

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
    0.2126 * linear(color_rgb.r) + 0.7152 * linear(color_rgb.g) + 0.0722 * linear(color_rgb.b)
}

// Adaptive fallback because the supplied API exposes no foreground/muted keys.
// Replace this helper with your real configured text colors when available.
// Colors are checked against an opaque configured window background.
fn text_palette(background: Color) -> [Color; 3] {
    let background_luminance = luminance(background);
    let white_contrast = 1.05 / (background_luminance + 0.05);
    let black_contrast = (background_luminance + 0.05) / 0.05;
    let (preferred, neutral) = if white_contrast >= black_contrast {
        ([Color::from_rgb8(237, 243, 251), Color::from_rgb8(145, 161, 183),
             Color::from_rgb8(125, 141, 163)], 255.0)
    } else {
        ([Color::from_rgb8(27, 42, 62), Color::from_rgb8(96, 115, 138),
             Color::from_rgb8(107, 123, 142)], 0.0)
    };
    preferred.map(|color| {
        // Move muted colors toward white/black only when contrast requires it.
        for step in 0..=16 {
            let amount = f64::from(step) / 16.0;
            let channel = |value: u8| {
                (f64::from(value) + (neutral - f64::from(value)) * amount).round() as u8
            };
            let color_rgb = color.to_rgba8();
            let candidate = Color::from_rgb8(channel(color_rgb.r), channel(color_rgb.g), channel(color_rgb.b));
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
    committed: bool,
    closed: bool,
}

type SharedStartup = Rc<RefCell<Startup>>;

fn animate(elapsed: RwSignal<f64>, started: Instant, state: SharedStartup) {
    let next = Rc::clone(&state);
    let token = exec_after(FRAME_INTERVAL, move |_| {
        {
            let mut state = next.borrow_mut();
            state.animation = None;
            if state.closed || state.open.is_none() {
                return;
            }
        }
        if elapsed.try_update(|t| *t = started.elapsed().as_secs_f64()).is_some() {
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
            [state.animation.take(), state.deadline.take(), state.handoff.take()],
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
    let (open, animation) = {
        let mut state = state.borrow_mut();
        if state.closed {
            return;
        }
        (state.open.take(), state.animation.take())
    };
    if let Some(timer) = animation {
        timer.cancel();
    }
    // open() may synchronously remove this view; never retain a mutable borrow.
    if let Some(open) = open {
        open();
    }
}

pub(super) fn view(
    config: ReadSignal<Arc<SparrowConfig>>,
    inherit_shell: bool,
    open: impl FnOnce() + 'static,
) -> impl View {
    let scope = Scope::new();
    let elapsed = scope.create_rw_signal(0.0_f64);
    let ready = scope.create_rw_signal(false);
    let state = Rc::new(RefCell::new(Startup {
        open: Some(Box::new(open)),
        animation: None,
        deadline: None,
        handoff: None,
        committed: false,
        closed: false,
    }));

    if !REDUCED_MOTION {
        animate(elapsed, Instant::now(), Rc::clone(&state));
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

        // Keep open in shared state until the timer fires, so closing cancels it.
        let handoff_state = Rc::clone(&deliver_state);
        let timer = exec_after(HANDOFF_DELAY, move |_| {
            handoff_state.borrow_mut().handoff = None;
            open_workspace(&handoff_state);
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

    // The logo is static. Only the halo and loading segment react to elapsed time.
    let identity = stack((
        stack((
            empty().style(move |s| {
                let breath = (elapsed.get() * std::f64::consts::TAU / 3.6).sin();
                let diameter = 152.0 + breath * 6.0;
                s.absolute()
                    .size(diameter, diameter)
                    .border_radius(diameter / 2.0)
                    .box_shadow_blur(32.0)
                    .box_shadow_color(config.get().color(SparrowColor::EDITOR_LINK)
                        .multiply_alpha(0.04))
                    .background(config.get().color(SparrowColor::EDITOR_LINK)
                        .multiply_alpha(0.025))
            }),
            empty().style(move |s| {
                let breath = (elapsed.get() * std::f64::consts::TAU / 3.6).sin();
                let diameter = 126.0 + breath * 4.0;
                s.absolute()
                    .size(diameter, diameter)
                    .border_radius(diameter / 2.0)
                    .background(config.get().color(SparrowColor::EDITOR_LINK)
                        .multiply_alpha(0.035))
            }),
            empty().style(move |s| {
                let breath = (elapsed.get() * std::f64::consts::TAU / 3.6).sin();
                let diameter = 102.0 + breath * 2.0;
                s.absolute()
                    .size(diameter, diameter)
                    .border_radius(diameter / 2.0)
                    .background(config.get().color(SparrowColor::EDITOR_LINK)
                        .multiply_alpha(0.045))
            }),
            svg(|| include_str!("../../../icons/sparrow/sparrow_logo.svg").to_owned())
                .style(|s| s.size(84.0, 84.0)),
        )).style(|s| s.size(168.0, 160.0).items_center().justify_center()),
        label(|| "Sparrow").style(|s| {
            s.font_size(40.0).font_weight(Weight::MEDIUM).margin_top(5.0)
        }),
        label(|| "Dart & Flutter IDE").style(move |s| {
            s.font_size(13.0).margin_top(8.0)
                .color(text_palette(config.get().color(SparrowColor::SPARROW_WINDOW_BACKGROUND))[1])
        }),
        stack((
            empty().style(move |s| {
                let is_ready = ready.get();
                let t = elapsed.get();
                let travel = (1.0 - (t * std::f64::consts::TAU / 3.2).cos()) / 2.0;
                let left = if is_ready || REDUCED_MOTION {
                    0.0
                } else {
                    (TRACK_WIDTH - SEGMENT_WIDTH) * travel
                };
                s.absolute()
                    .inset_left(left)
                    .inset_top(0.0)
                    .size(if is_ready { TRACK_WIDTH } else { SEGMENT_WIDTH }, 2.0)
                    .border_radius(1.0)
                    .background(config.get().color(SparrowColor::EDITOR_LINK))
            }),
        )).style(move |s| {
            s.size(TRACK_WIDTH, 2.0)
                .margin_top(34.0)
                .border_radius(1.0)
                .background(config.get().color(SparrowColor::EDITOR_LINK)
                    .multiply_alpha(0.14))
        }),
        label(move || {
            if ready.get() {
                "Opening workspace…"
            } else if inherit_shell {
                "Loading shell environment…"
            } else {
                "Preparing workspace…"
            }
        }).style(move |s| {
            s.font_size(11.0).margin_top(13.0).height(18.0)
                .color(text_palette(config.get().color(SparrowColor::SPARROW_WINDOW_BACKGROUND))[1])
        }),
    )).style(|s| s.flex_col().items_center().justify_center().margin_top(-56.0));

    let cleanup_state = Rc::clone(&state);
    let content = stack((
        identity,
        label(|| "Built with Rust").style(move |s| {
            s.absolute().inset_bottom(22.0).font_size(11.0)
                .color(text_palette(config.get().color(SparrowColor::SPARROW_WINDOW_BACKGROUND))[2])
        }),
    ))
        .style(move |s| {
            let background = config.get().color(SparrowColor::SPARROW_WINDOW_BACKGROUND);
            s.size_full()
                .items_center()
                .justify_center()
                .background(background)
                .color(text_palette(background)[0])
        })
        .on_cleanup(move || dispose_startup(scope, &cleanup_state));

    dialog_frame(
        content,
        config.get_untracked().color(SparrowColor::SPARROW_WINDOW_BACKGROUND),
    )
        .on_event_cont(floem::event::EventListener::WindowClosed, move |_| {
            dispose_startup(scope, &state);
        })
}

const MAXIMIZE_WAIT: Duration = Duration::from_millis(750);

struct FirstWorkbenchFrame {
    id: floem::ViewId,
    child: floem::ViewId,
    splash_mark: floem::ViewId,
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
    let mark = stack((svg(|| {
        include_str!("../../../icons/sparrow/sparrow_logo.svg").to_owned()
    })
    .style(|style| style.size(84.0, 84.0)),))
    .style(|style| {
        style
            .absolute()
            .size_full()
            .items_center()
            .justify_center()
            .pointer_events_none()
    });
    let splash_mark = mark.id();
    id.set_children([view.into_any(), mark.into_any()]);
    FirstWorkbenchFrame {
        id,
        child,
        splash_mark,
        config,
        ui_scale,
        splash: Some(splash),
        maximize,
        maximize_requested: None,
    }
    .style(|style| style.flex_col().size_full())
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
            let Some(window) = cx.window.clone() else { return };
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
                cx.paint_view(self.splash_mark);
                return;
            }
        } else {
            cx.fill(&size.to_rect(), background, 0.0);
        }

        cx.paint_view(self.child);
        if let Some(splash) = self.splash.take() {
            // Let Floem finish presenting the frame before closing the splash.
            exec_after(Duration::ZERO, move |_| floem::close_window(splash));
        }
    }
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
    use super::layout_covers_surface;
    use floem::kurbo::Size;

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
