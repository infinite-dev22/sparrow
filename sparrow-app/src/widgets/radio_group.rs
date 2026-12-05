//! Material 3 radio group.
//!
//! ```ignore
//! M3RadioGroup::new(theme, [Theme::Light, Theme::Dark, Theme::System])
//!     .colors(move || m3_from_config(config))
//!     .vertical()
//!     .on_change(move |t| apply(t))
//! ```
//!
//! Arrow keys move the selection (and focus) with wrap-around, as before.
//! Space and Enter activate the focused row (floem turns them into a click).

use std::{fmt::Display, rc::Rc, time::Duration};

use floem::{
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    peniko::Color,
    reactive::{RwSignal, SignalGet, SignalUpdate},
    style::{CursorStyle, Transition},
    style_class,
    taffy::FlexWrap,
    views::{container, empty, h_stack, label, stack_from_iter, Decorators, Stack},
    AnyView, IntoView, View, ViewId,
};

use crate::widgets::M3Colors;

style_class!(HaloClass);

// ---------------------------------------------------------------------------
// Spec constants (dp)
// ---------------------------------------------------------------------------

const ICON: f32 = 20.0;
const STROKE: f32 = 2.0;
const DOT: f32 = 10.0;
const STATE_LAYER: f32 = 40.0;
const LABEL_GAP: f32 = 4.0;
const LABEL_SIZE: f32 = 14.0;
const ROW_END_PAD: f32 = 8.0;
const HOVER: f32 = 0.08;
const PRESSED: f32 = 0.10;
const DISABLED: f32 = 0.38;

fn anim() -> Transition {
    Transition::ease_in_out(Duration::from_millis(100))
}

// ---------------------------------------------------------------------------
// Colour resolution
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Look {
    selected: bool,
    /// Ring and dot.
    accent: Color,
    /// Hover state layer.
    hover: Color,
    /// Pressed / focus state layer.
    pressed: Color,
    /// Label.
    text: Color,
}

fn look(c: M3Colors, selected: bool, error: bool, disabled: bool) -> Look {
    if disabled {
        let dim = c.on_surface.multiply_alpha(DISABLED);
        return Look {
            selected,
            accent: dim,
            hover: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            text: dim,
        };
    }
    let accent = if error {
        c.error
    } else if selected {
        c.primary
    } else {
        c.on_surface_variant
    };
    // state layer: accent when selected or in error, on-surface otherwise
    let layer = if selected || error { accent } else { c.on_surface };
    Look {
        selected,
        accent,
        hover: layer.multiply_alpha(HOVER),
        pressed: layer.multiply_alpha(PRESSED),
        text: c.on_surface,
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub struct M3RadioGroup<T> {
    selected: RwSignal<T>,
    options: Rc<[T]>,
    colors: Rc<dyn Fn() -> M3Colors>,
    disabled: Option<Rc<dyn Fn() -> bool>>,
    error: Option<Rc<dyn Fn() -> bool>>,
    vertical: bool,
    on_change: Option<Rc<dyn Fn(T)>>,
}

impl<T> M3RadioGroup<T>
where
    T: Clone + Display + Eq + 'static,
{
    pub fn new(selected: RwSignal<T>, options: impl IntoIterator<Item = T>) -> Self {
        let fallback = M3Colors::derive(
            Color::from_rgb8(0x14, 0x12, 0x18),
            Color::from_rgb8(0xE6, 0xE0, 0xE9),
            Color::from_rgb8(0xD0, 0xBC, 0xFF),
            Color::from_rgb8(0x93, 0x8F, 0x99),
        );
        Self {
            selected,
            options: options.into_iter().collect(),
            colors: Rc::new(move || fallback),
            disabled: None,
            error: None,
            vertical: false,
            on_change: None,
        }
    }

    pub fn colors(mut self, colors: impl Fn() -> M3Colors + 'static) -> Self {
        self.colors = Rc::new(colors);
        self
    }

    /// One option per line. The default is a wrapping row, as before.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    pub fn disabled(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(f));
        self
    }

    pub fn error(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.error = Some(Rc::new(f));
        self
    }

    /// Called after the selection changes by click or keyboard.
    pub fn on_change(mut self, f: impl Fn(T) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

// ---------------------------------------------------------------------------
// View construction
// ---------------------------------------------------------------------------

fn radio_row<T>(
    value: T,
    selected: RwSignal<T>,
    colors: Rc<dyn Fn() -> M3Colors>,
    is_disabled: Rc<dyn Fn() -> bool>,
    is_error: Rc<dyn Fn() -> bool>,
    on_change: Option<Rc<dyn Fn(T)>>,
) -> Stack
where
    T: Clone + Display + Eq + 'static,
{
    let resolve: Rc<dyn Fn() -> Look> = {
        let value = value.clone();
        let is_disabled = is_disabled.clone();
        Rc::new(move || {
            look(
                colors(),
                selected.get() == value,
                is_error(),
                is_disabled(),
            )
        })
    };

    // inner dot, only present while selected
    let dot = empty().style({
        let resolve = resolve.clone();
        move |s| {
            let l = resolve();
            s.size(DOT, DOT)
                .border_radius(DOT / 2.0)
                .background(l.accent)
                .apply_if(!l.selected, |s| s.hide())
        }
    });

    // 20dp ring
    let ring = container(dot).style({
        let resolve = resolve.clone();
        move |s| {
            s.size(ICON, ICON)
                .flex_shrink(0.0_f32)
                .items_center()
                .justify_center()
                .border(STROKE)
                .border_color(resolve().accent)
                .border_radius(ICON / 2.0)
                .background(Color::TRANSPARENT)
        }
    });

    // 40dp state layer
    let halo = container(ring).class(HaloClass).style({
        let resolve = resolve.clone();
        let is_disabled = is_disabled.clone();
        move |s| {
            let l = resolve();
            let s = s
                .size(STATE_LAYER, STATE_LAYER)
                .flex_shrink(0.0_f32)
                .items_center()
                .justify_center()
                .border_radius(STATE_LAYER / 2.0)
                .transition_background(anim());
            if is_disabled() {
                s
            } else {
                s.hover(move |s| s.background(l.hover))
                    .active(move |s| s.background(l.pressed))
            }
        }
    });

    let text = value.to_string();
    let text_view = label(move || text.clone()).style({
        let resolve = resolve.clone();
        move |s| s.selectable(false).color(resolve().text).font_size(LABEL_SIZE)
    });

    h_stack((halo, text_view))
        .keyboard_navigable()
        .on_click_stop({
            let value = value.clone();
            move |_| {
                if selected.get_untracked() != value {
                    selected.set(value.clone());
                    if let Some(f) = &on_change {
                        f(value.clone());
                    }
                }
            }
        })
        .disabled({
            let is_disabled = is_disabled.clone();
            move || is_disabled()
        })
        .style(move |s| {
            let l = resolve();
            let disabled = is_disabled();
            let s = s
                .items_center()
                .gap(LABEL_GAP)
                .padding_right(ROW_END_PAD)
                .cursor(if disabled {
                    CursorStyle::Default
                } else {
                    CursorStyle::Pointer
                });
            if disabled {
                s
            } else {
                // keyboard focus lights up the 40dp layer
                let focus_layer = l.pressed;
                s.focus_visible(move |s| {
                    s.class(HaloClass, move |s| s.background(focus_layer))
                })
            }
        })
}

impl<T> IntoView for M3RadioGroup<T>
where
    T: Clone + Display + Eq + 'static,
{
    type V = AnyView;

    fn into_view(self) -> AnyView {
        let M3RadioGroup {
            selected,
            options,
            colors,
            disabled,
            error,
            vertical,
            on_change,
        } = self;

        let is_disabled: Rc<dyn Fn() -> bool> =
            Rc::new(move || disabled.as_ref().is_some_and(|f| f()));
        let is_error: Rc<dyn Fn() -> bool> =
            Rc::new(move || error.as_ref().is_some_and(|f| f()));

        let rows: Vec<Stack> = options
            .iter()
            .map(|value| {
                radio_row(
                    value.clone(),
                    selected,
                    colors.clone(),
                    is_disabled.clone(),
                    is_error.clone(),
                    on_change.clone(),
                )
            })
            .collect();
        let ids: Rc<[ViewId]> = rows.iter().map(View::id).collect();

        stack_from_iter(rows.into_iter().enumerate().map(|(index, row)| {
            let options = options.clone();
            let ids = ids.clone();
            let on_change = on_change.clone();
            let is_disabled = is_disabled.clone();
            row.on_event(EventListener::KeyDown, move |event| {
                let Event::KeyDown(key) = event else {
                    return EventPropagation::Continue;
                };
                if !key.modifiers.is_empty() || is_disabled() {
                    return EventPropagation::Continue;
                }
                let len = options.len();
                let next = match key.key.logical_key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => {
                        (index + len - 1) % len
                    }
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => {
                        (index + 1) % len
                    }
                    _ => return EventPropagation::Continue,
                };
                selected.set(options[next].clone());
                if let Some(f) = &on_change {
                    f(options[next].clone());
                }
                ids[next].request_focus();
                EventPropagation::Stop
            })
        }))
            .style(move |s| {
                if vertical {
                    s.flex_col().items_start().gap(0.0)
                } else {
                    s.items_center().flex_wrap(FlexWrap::Wrap).gap(8.0)
                }
            })
            .into_any()
    }
}
