//! Interactive review of the motion engine's presets.

use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use floem::{
    View,
    action::{TimerToken, exec_after},
    reactive::{
        ReadSignal, RwSignal, SignalGet, SignalUpdate, create_memo, create_rw_signal,
    },
    style::TextOverflow,
    text::Weight,
    unit::{Pct, Px},
    views::{Decorators, label, stack},
};
use sparrow_motion::{MotionPhase, MotionProfile, MotionToken};

use crate::{
    app::sparrow_window_config,
    config::{SparrowConfig, color::SparrowColor},
    widgets::{ButtonKind, M3Button, action_group, m3_from_config},
    workspace::SparrowWorkspace,
};

mod timeline;
use timeline::{STEP_SECONDS, TOKENS, Timeline, profile};

type Config = ReadSignal<Arc<SparrowConfig>>;
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const SPEEDS: [f64; 3] = [1.0, 0.5, 0.25];

#[derive(Clone)]
struct Playback {
    frame: RwSignal<Timeline>,
    playing: RwSignal<bool>,
    speed: RwSignal<usize>,
    timer: Rc<Cell<Option<TimerToken>>>,
}

impl Playback {
    fn new(reduced: bool) -> Self {
        Self {
            frame: create_rw_signal(Timeline::new(MotionPhase::Enter, reduced)),
            playing: create_rw_signal(false),
            speed: create_rw_signal(0),
            timer: Rc::new(Cell::new(None)),
        }
    }

    fn stop(&self) {
        self.playing.set(false);
        if let Some(timer) = self.timer.take() {
            timer.cancel();
        }
    }

    fn start(&self) {
        if self.playing.get_untracked() || self.frame.get_untracked().settled() {
            return;
        }
        self.playing.set(true);
        self.schedule(Instant::now());
    }

    fn schedule(&self, last: Instant) {
        let playback = self.clone();
        self.timer.set(Some(exec_after(FRAME_INTERVAL, move |_| {
            playback.timer.set(None);
            let now = Instant::now();
            let elapsed =
                (now - last).as_secs_f64() * SPEEDS[playback.speed.get_untracked()];
            playback.frame.update(|frame| frame.advance_by(elapsed));
            if playback.frame.get_untracked().settled() {
                playback.playing.set(false);
            } else {
                playback.schedule(now);
            }
        })));
    }

    fn replay(&self) {
        self.stop();
        let frame = self.frame.get_untracked();
        self.frame
            .set(Timeline::new(frame.phase(), frame.reduced()));
        self.start();
    }

    fn step(&self, delta: f64) {
        self.stop();
        let frame = self.frame.get_untracked();
        self.frame.set(frame.seek(frame.time() + delta));
    }
}

pub(crate) fn open(config: Arc<SparrowConfig>) {
    floem::new_window(
        move |_| view(config),
        Some(
            sparrow_window_config()
                .title("Motion Lab")
                .size((980.0, 540.0))
                .min_size((740.0, 500.0))
                .apply_default_theme(false),
        ),
    );
}

fn control(
    title: impl Fn() -> String + 'static,
    action: impl Fn() + 'static,
    config: Config,
) -> impl View {
    M3Button::new(title)
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .into_view()
        .on_click_stop(move |_| action())
}

fn view(initial_config: Arc<SparrowConfig>) -> impl View {
    let playback = Playback::new(
        initial_config.ui.reduce_motion
            || crate::system_motion::workbench_reduces_motion(),
    );
    let frame = playback.frame;
    let playing = playback.playing;
    let speed = playback.speed;
    let configs = [
        initial_config.clone(),
        themed(&initial_config, "Islands Dark"),
        themed(&initial_config, "sparrow Light"),
    ];
    let selection = create_rw_signal(0usize);
    let theme = create_rw_signal(initial_config);
    let config = theme.read_only();

    let replay = playback.clone();
    let pause = playback.clone();
    let reverse = playback.clone();
    let phase = playback.clone();
    let reduced = playback.clone();
    let back = playback.clone();
    let forward = playback.clone();
    let toolbar = action_group((
        M3Button::new(|| "Replay")
            .kind(ButtonKind::Primary)
            .colors(move || m3_from_config(config))
            .into_view()
            .on_click_stop(move |_| replay.replay()),
        control(
            move || if playing.get() { "Pause" } else { "Play" }.into(),
            move || {
                if playing.get_untracked() {
                    pause.stop();
                } else if frame.get_untracked().settled() {
                    pause.replay();
                } else {
                    pause.start();
                }
            },
            config,
        ),
        control(
            || "Reverse".into(),
            move || {
                frame.update(Timeline::reverse);
                reverse.start();
            },
            config,
        ),
        control(
            move || {
                match frame.get().phase() {
                    MotionPhase::Enter => "Replay phase · Enter",
                    MotionPhase::Exit => "Replay phase · Exit",
                }
                .into()
            },
            move || {
                phase.stop();
                let current = frame.get_untracked();
                let next = match current.phase() {
                    MotionPhase::Enter => MotionPhase::Exit,
                    MotionPhase::Exit => MotionPhase::Enter,
                };
                frame.set(Timeline::new(next, current.reduced()));
            },
            config,
        ),
        control(
            move || ["Speed · 1×", "Speed · ½×", "Speed · ¼×"][speed.get()].into(),
            move || speed.update(|speed| *speed = (*speed + 1) % SPEEDS.len()),
            config,
        ),
        control(
            move || {
                ["Theme · Current", "Theme · Dark", "Theme · Light"][selection.get()]
                    .into()
            },
            move || {
                let next = (selection.get_untracked() + 1) % configs.len();
                selection.set(next);
                theme.set(configs[next].clone());
            },
            config,
        ),
        control(
            move || {
                if frame.get().reduced() {
                    "Reduce motion · On"
                } else {
                    "Reduce motion · Off"
                }
                .into()
            },
            move || {
                reduced.stop();
                let current = frame.get_untracked();
                frame.set(
                    Timeline::new(current.phase(), !current.reduced())
                        .seek(current.time()),
                );
            },
            config,
        ),
    ))
    .style(|s| s.width_full());

    let playhead = stack((
        control(|| "−50 ms".into(), move || back.step(-STEP_SECONDS), config),
        control(
            || "+50 ms".into(),
            move || forward.step(STEP_SECONDS),
            config,
        ),
        label(move || {
            let snapshot = frame.get();
            let direction = if snapshot.target() == 1.0 {
                "Enter"
            } else {
                "Exit"
            };
            let status = if snapshot.settled() {
                "Settled"
            } else if playing.get() {
                "Playing"
            } else {
                "Paused"
            };
            format!(
                "{:.0} ms · {direction} · {status}",
                snapshot.time() * 1000.0
            )
        })
        .style(|s| s.min_width(135.0)),
    ))
    .style(|s| s.items_center().gap(8.0));

    let cards = stack((
        token_card(
            0,
            "Micro",
            "Focus feedback",
            "Focused control",
            frame,
            config,
        ),
        token_card(
            1,
            "Standard",
            "Popover entrance",
            "Quick actions",
            frame,
            config,
        ),
        token_card(
            2,
            "Emphasized",
            "Dialog entrance",
            "Project settings",
            frame,
            config,
        ),
    ))
    .style(|s| s.width_full().gap(12.0));
    let caption = label(
        || "Use 50 ms steps to inspect the selected replay phase at fixed times.",
    )
    .style(move |s| {
        s.width_full()
            .text_overflow(TextOverflow::Wrap)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
    });
    stack((toolbar, playhead, caption, cards))
        .style(move |s| {
            let config = config.get();
            s.size_full()
                .flex_col()
                .padding(18.0)
                .gap(12.0)
                .background(config.color(SparrowColor::SPARROW_WINDOW_BACKGROUND))
                .color(config.color(SparrowColor::PANEL_FOREGROUND))
        })
        .on_cleanup(move || {
            if let Some(timer) = playback.timer.take() {
                timer.cancel();
            }
        })
}

fn themed(config: &SparrowConfig, name: &str) -> Arc<SparrowConfig> {
    let mut themed = config.clone();
    themed.set_color_theme(&SparrowWorkspace::default(), name);
    Arc::new(themed)
}

fn token_card(
    index: usize,
    title: &'static str,
    subtitle: &'static str,
    sample: &'static str,
    frame: RwSignal<Timeline>,
    config: Config,
) -> impl View {
    let token = TOKENS[index];
    let sample = label(move || sample).style(move |s| {
        let config = config.get();
        let time = frame.get();
        let sample = time.sample(index);
        let amount = sample.amount.clamp(0.0, 1.0) as f32;
        let stage = config.color(SparrowColor::EDITOR_BACKGROUND);
        let selected = config.color(SparrowColor::PANEL_HOVERED_BACKGROUND);
        let accent = config.color(SparrowColor::EDITOR_LINK);
        let foreground = config.color(SparrowColor::PANEL_FOREGROUND);
        let displacement = 1.0 - sample.spatial_position;
        let s = s
            .padding_horiz(10.0)
            .padding_vert(7.0)
            .border_radius(6.0)
            .border(1.0)
            .min_width(140.0)
            .justify_center()
            .background(stage.lerp_rect(selected, amount))
            .border_color(stage.lerp_rect(accent, amount))
            .color(stage.lerp_rect(foreground, amount));
        match token {
            MotionToken::Micro => s.color(foreground),
            MotionToken::Standard => s
                .translate_y(Px(12.0 * displacement))
                .scale(Pct(100.0 - 8.0 * displacement)),
            MotionToken::Emphasized => s
                .translate_y(Px(26.0 * displacement))
                .scale(Pct(100.0 - 11.0 * displacement)),
        }
    });
    let stage = stack((sample,)).style(move |s| {
        s.width_full()
            .height(126.0)
            .items_center()
            .justify_center()
            .border_radius(6.0)
            .background(config.get().color(SparrowColor::EDITOR_BACKGROUND))
    });
    let current_profile = create_memo(move |_| {
        let state = frame.get();
        profile(token, state.phase(), state.reduced())
    });
    let details = label(move || match current_profile.get() {
        MotionProfile::Spring(spring) => format!(
            "Response {:.0} ms · Damping {:.2}",
            spring.response_seconds() * 1000.0,
            spring.damping_ratio(),
        ),
        MotionProfile::ReducedFade { duration_seconds } => {
            format!("Color fade {:.0} ms", duration_seconds * 1000.0)
        }
    });
    let readings = label(move || {
        let state = frame.get();
        let sample = state.sample(index);
        if state.reduced() {
            format!("Color {:.3} · Fixed position", sample.amount)
        } else {
            format!(
                "Position {:.3} · Velocity {:.3}",
                sample.spatial_position, sample.velocity
            )
        }
    });
    stack((
        label(move || title).style(|s| s.font_size(18.0).font_weight(Weight(600))),
        label(move || subtitle).style(move |s| {
            s.color(config.get().color(SparrowColor::PANEL_FOREGROUND_DIM))
        }),
        stage,
        details.style(|s| s.width_full().text_overflow(TextOverflow::Wrap)),
        readings.style(|s| s.width_full().text_overflow(TextOverflow::Wrap)),
    ))
    .style(move |s| {
        let config = config.get();
        s.flex_col()
            .flex_basis(0.0)
            .min_width(0.0)
            .flex_grow(1.0_f32)
            .padding(12.0)
            .gap(8.0)
            .border(1.0)
            .border_radius(8.0)
            .border_color(config.color(SparrowColor::SPARROW_BORDER))
            .background(config.color(SparrowColor::PANEL_BACKGROUND))
    })
}
