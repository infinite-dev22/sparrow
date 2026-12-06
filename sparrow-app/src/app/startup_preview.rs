use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use floem::{
    View,
    action::{TimerToken, exec_after},
    ext_event::create_ext_action,
    file::FileSpec,
    reactive::{
        ReadSignal, RwSignal, Scope, SignalGet, SignalUpdate, create_rw_signal,
    },
    views::{Decorators, label, stack},
};

use super::{
    sparrow_window_config,
    startup::{SplashPalette, surface},
};
use crate::{
    config::{SparrowConfig, color::SparrowColor},
    widgets::{
        ButtonKind, M3Button,
        file_picker::{FileDialogOptions, save_as},
        m3_from_config,
    },
    workspace::SparrowWorkspace,
};

mod contact_sheet;

const REVIEW_THEMES: [&str; 2] = ["Islands Dark", "sparrow Light"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    ThreeSeconds,
    TwelveSeconds,
    Failure,
}

impl Scenario {
    fn next(self) -> Self {
        match self {
            Self::ThreeSeconds => Self::TwelveSeconds,
            Self::TwelveSeconds => Self::Failure,
            Self::Failure => Self::ThreeSeconds,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::ThreeSeconds => "Scenario · 3 s",
            Self::TwelveSeconds => "Scenario · 12 s",
            Self::Failure => "Scenario · failure",
        }
    }

    fn frame(self, seconds: f64, reduce_motion: bool) -> PreviewFrame {
        let end = match self {
            Self::ThreeSeconds | Self::Failure => 3.0,
            Self::TwelveSeconds => 12.0,
        };
        let done = seconds >= end;
        let status = if done {
            match self {
                Self::Failure => "Simulated startup failure",
                _ => "Workspace ready (simulated)",
            }
        } else if seconds >= 10.0 {
            "Startup is taking longer than usual…"
        } else if seconds >= end - 0.5 {
            "Opening workspace…"
        } else {
            "Preparing workspace…"
        };
        PreviewFrame {
            motion_time: (!reduce_motion && !done).then_some(seconds),
            status,
            done,
        }
    }
}

#[derive(Clone, Copy)]
struct PreviewFrame {
    motion_time: Option<f64>,
    status: &'static str,
    done: bool,
}

#[derive(Clone, Copy)]
struct Playback {
    scenario: Scenario,
    speed: f64,
    reduce_motion: bool,
}

impl Playback {
    fn frame(self, elapsed: Duration) -> PreviewFrame {
        self.scenario
            .frame(elapsed.as_secs_f64() * self.speed, self.reduce_motion)
    }

    fn schedule(
        self,
        started: Instant,
        elapsed: RwSignal<Option<f64>>,
        status: RwSignal<&'static str>,
        timer: Rc<Cell<Option<TimerToken>>>,
    ) {
        let frame = self.frame(started.elapsed());
        if elapsed.get_untracked() != frame.motion_time {
            elapsed.set(frame.motion_time);
        }
        if status.get_untracked() != frame.status {
            status.set(frame.status);
        }
        if !frame.done {
            let next = timer.clone();
            let delay =
                Duration::from_millis(if self.reduce_motion { 100 } else { 30 });
            timer.set(Some(exec_after(delay, move |_| {
                next.set(None);
                self.schedule(started, elapsed, status, next);
            })));
        }
    }
}

pub(super) fn window_config() -> floem::window::WindowConfig {
    sparrow_window_config()
        .title("Startup Animation Preview")
        .size((740.0, 510.0))
        .apply_default_theme(false)
}

/// Open the review surface without replacing the current workspace.
pub(crate) fn open(config: Arc<SparrowConfig>) {
    floem::new_window(move |_| view(config), Some(window_config()));
}

fn export_control(
    config: ReadSignal<Arc<SparrowConfig>>,
    [dark, light]: [SplashPalette; 2],
) -> (impl View, impl View) {
    let scope = Scope::current();
    let exporting = create_rw_signal(false);
    let message = create_rw_signal(String::new());
    let button = M3Button::new(|| "Save contact sheet…")
        .kind(ButtonKind::Outlined)
        .colors(move || m3_from_config(config))
        .disabled(move || exporting.get())
        .into_view()
        .on_click_stop(move |_| {
            exporting.set(true);
            message.set(String::new());
            save_as(
                FileDialogOptions::new()
                    .title("Save Startup Contact Sheet")
                    .default_name("startup-animation-contact-sheet.png")
                    .allowed_types(vec![FileSpec {
                        name: "PNG image",
                        extensions: &["png"],
                    }]),
                config,
                move |selected| {
                    if exporting.try_get_untracked().is_none() {
                        return;
                    }
                    let Some(path) = selected.and_then(|mut file| file.path.pop())
                    else {
                        exporting.set(false);
                        return;
                    };
                    message.set("Saving contact sheet…".into());
                    let complete = create_ext_action(
                        scope,
                        move |result: Result<(), String>| {
                            exporting.set(false);
                            message.set(match result {
                                Ok(()) => "Contact sheet saved.".into(),
                                Err(error) => {
                                    format!("Could not save contact sheet. {error}")
                                }
                            });
                        },
                    );
                    std::thread::spawn(move || {
                        complete(contact_sheet::save(&path, dark, light))
                    });
                },
            );
        });
    let status = label(move || message.get()).style(move |s| {
        s.apply_if(message.get().is_empty(), |s| s.hide())
            .padding(6.0)
            .text_overflow(floem::style::TextOverflow::Wrap)
            .color(config.get().color(SparrowColor::PANEL_FOREGROUND))
            .background(config.get().color(SparrowColor::PANEL_BACKGROUND))
    });
    (button, status)
}

pub(super) fn view(config: Arc<SparrowConfig>) -> impl View {
    let theme = create_rw_signal(0usize);
    let speed = create_rw_signal(0usize);
    let scenario = create_rw_signal(Scenario::ThreeSeconds);
    let reduce_motion = create_rw_signal(config.ui.reduce_motion);
    let config = create_rw_signal(config);
    let elapsed = create_rw_signal(None);
    let status = create_rw_signal("Ready to preview");
    let timer = Rc::new(Cell::new(None::<TimerToken>));
    let playback_timer = timer.clone();
    let replay = move || {
        if let Some(token) = playback_timer.take() {
            token.cancel();
        }
        Playback {
            scenario: scenario.get_untracked(),
            speed: [1.0, 0.5, 0.25][speed.get_untracked()],
            reduce_motion: reduce_motion.get_untracked(),
        }
        .schedule(Instant::now(), elapsed, status, playback_timer.clone());
    };
    let start = replay.clone();
    let cycle_theme = replay.clone();
    let cycle_speed = replay.clone();
    let cycle_scenario = replay.clone();
    let toggle_motion = replay;
    let current_theme = config.get_untracked();
    let reviewed_themes = REVIEW_THEMES.map(|name| {
        let mut selected = (*current_theme).clone();
        selected.set_color_theme(&SparrowWorkspace::default(), name);
        Arc::new(selected)
    });
    let (save_sheet, export_status) = export_control(
        config.read_only(),
        reviewed_themes
            .each_ref()
            .map(|theme| SplashPalette::new(theme)),
    );
    let toolbar = stack((
        M3Button::new(|| "Replay")
            .kind(ButtonKind::Primary)
            .colors(move || m3_from_config(config.read_only()))
            .into_view()
            .on_click_stop(move |_| start()),
        M3Button::new(move || {
            ["Theme · current", "Theme · dark", "Theme · light"][theme.get()]
        })
        .colors(move || m3_from_config(config.read_only()))
        .into_view()
        .on_click_stop(move |_| {
            let next = (theme.get_untracked() + 1) % 3;
            theme.set(next);
            if next == 0 {
                config.set(current_theme.clone());
            } else {
                config.set(reviewed_themes[next - 1].clone());
            }
            cycle_theme();
        }),
        M3Button::new(move || {
            ["Speed · 1×", "Speed · ½×", "Speed · ¼×"][speed.get()]
        })
        .colors(move || m3_from_config(config.read_only()))
        .into_view()
        .on_click_stop(move |_| {
            speed.update(|speed| *speed = (*speed + 1) % 3);
            cycle_speed();
        }),
        M3Button::new(move || scenario.get().label())
            .colors(move || m3_from_config(config.read_only()))
            .into_view()
            .on_click_stop(move |_| {
                scenario.update(|scenario| *scenario = scenario.next());
                cycle_scenario();
            }),
        M3Button::new(move || {
            if reduce_motion.get() {
                "Reduce motion · on"
            } else {
                "Reduce motion · off"
            }
        })
        .colors(move || m3_from_config(config.read_only()))
        .into_view()
        .on_click_stop(move |_| {
            reduce_motion.update(|reduced| *reduced = !*reduced);
            toggle_motion();
        }),
        save_sheet,
    ))
    .style(move |s| {
        s.width_full()
            .padding(10.0)
            .gap(8.0)
            .flex_wrap(floem::style::FlexWrap::Wrap)
            .border_bottom(1.0)
            .border_color(config.get().color(SparrowColor::SPARROW_BORDER))
            .background(config.get().color(SparrowColor::PANEL_BACKGROUND))
    });
    let palette =
        floem::reactive::create_memo(move |_| SplashPalette::new(&config.get()));
    let splash =
        surface(
            config.read_only(),
            move || palette.get(),
            elapsed,
            false,
            move || status.get(),
        )
        .style(
            |s| {
                s.width_full()
                    .min_height(0.0)
                    .flex_basis(0.0)
                    .flex_grow(1.0_f32)
            },
        );

    stack((toolbar, export_status, splash))
        .style(|s| s.size_full().flex_col())
        .on_cleanup(move || {
            if let Some(token) = timer.take() {
                token.cancel();
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_preview_uses_the_notice_and_settles_at_twelve_seconds() {
        let scenario = Scenario::TwelveSeconds;
        assert_eq!(scenario.frame(0.0, false).motion_time, Some(0.0));
        assert_eq!(
            scenario.frame(10.0, false).status,
            "Startup is taking longer than usual…",
        );
        assert!(!scenario.frame(11.999, false).done);
        let complete = scenario.frame(12.0, false);
        assert!(complete.done);
        assert_eq!(complete.motion_time, None);
        assert_eq!(complete.status, "Workspace ready (simulated)");
    }

    #[test]
    fn failure_and_reduced_motion_are_deterministic() {
        let scenario = Scenario::Failure;
        assert!(!scenario.frame(2.99, true).done);
        assert_eq!(scenario.frame(2.99, true).motion_time, None);
        assert_eq!(
            scenario.frame(3.0, true).status,
            "Simulated startup failure"
        );
        assert!(scenario.frame(3.0, true).done);
        assert_eq!(scenario.next(), Scenario::ThreeSeconds);
    }

    #[test]
    fn half_speed_stretches_playback_and_stage_changes() {
        let playback = Playback {
            scenario: Scenario::ThreeSeconds,
            speed: 0.5,
            reduce_motion: false,
        };
        let frame = playback.frame(Duration::from_secs(5));
        assert_eq!(frame.motion_time, Some(2.5));
        assert_eq!(frame.status, "Opening workspace…");
        assert!(!frame.done);
        assert!(playback.frame(Duration::from_secs(6)).done);
    }
}
