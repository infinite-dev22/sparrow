//! Material 3 common button for floem 0.2.0.
//!
//! ```ignore
//! M3Button::new("Save")
//!     .filled()
//!     .leading_icon(svg(SAVE_SVG))
//!     .colors(move || m3_from_config(config))
//!     .disabled(move || !dirty.get())
//!     .on_click(move || save())
//! ```
//!
//! The existing `button(..)` / `button_with_content(..)` functions are kept as
//! thin wrappers, and the focus-manager helpers are unchanged.

use std::{cell::RefCell, collections::HashMap, fmt::Display, rc::Rc, sync::Arc};

use floem::{
    AnyView, IntoView, View, ViewId,
    event::{Event, EventListener, EventPropagation},
    keyboard::{KeyCode, PhysicalKey},
    peniko::Color,
    reactive::ReadSignal,
    style::CursorStyle,
    text::Weight,
    views::{Decorators, button as floem_button, container, empty, h_stack, label},
};

use crate::config::{SparrowConfig, m3_from_config};
use crate::widgets::M3Colors;
// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Kept source-compatible with the old enum; `Tonal` is new.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ButtonKind {
    /// M3 "text" button.
    Plain,
    /// M3 "outlined" button.
    Outlined,
    /// M3 "filled" button.
    #[default]
    Primary,
    /// M3 "filled tonal" button.
    Tonal,
}

pub struct M3Button {
    content: AnyView,
    kind: ButtonKind,
    has_icon: bool,
    icon: Option<AnyView>,
    colors: Rc<dyn Fn() -> M3Colors>,
    disabled: Option<Rc<dyn Fn() -> bool>>,
    on_click: Option<Rc<dyn Fn()>>,
}

impl M3Button {
    pub fn new<T: Display + 'static>(text: impl Fn() -> T + 'static) -> Self {
        Self::with_content(label(text).style(|s| s.selectable(false)))
    }

    pub fn with_content(content: impl IntoView + 'static) -> Self {
        let fallback = M3Colors::derive(
            Color::from_rgb8(0x14, 0x12, 0x18),
            Color::from_rgb8(0xE6, 0xE0, 0xE9),
            Color::from_rgb8(0xD0, 0xBC, 0xFF),
            Color::from_rgb8(0x93, 0x8F, 0x99),
        );
        Self {
            content: content.into_any(),
            kind: ButtonKind::Primary,
            has_icon: false,
            icon: None,
            colors: Rc::new(move || fallback),
            disabled: None,
            on_click: None,
        }
    }

    pub fn colors(mut self, colors: impl Fn() -> M3Colors + 'static) -> Self {
        self.colors = Rc::new(colors);
        self
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn filled(self) -> Self {
        self.kind(ButtonKind::Primary)
    }

    pub fn tonal(self) -> Self {
        self.kind(ButtonKind::Tonal)
    }

    pub fn outlined(self) -> Self {
        self.kind(ButtonKind::Outlined)
    }

    pub fn text(self) -> Self {
        self.kind(ButtonKind::Plain)
    }

    /// 18x18 icon before the label; padding shrinks to 16/24 as in the spec.
    pub fn leading_icon(mut self, icon: impl IntoView + 'static) -> Self {
        self.icon = Some(icon.into_any());
        self.has_icon = true;
        self
    }

    pub fn disabled(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(f));
        self
    }

    pub fn on_click(mut self, f: impl Fn() + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

// ---------------------------------------------------------------------------
// Spec constants (dp)
// ---------------------------------------------------------------------------

const HEIGHT: f32 = 40.0;
const RADIUS: f32 = 20.0; // fully rounded
const PAD_H: f32 = 24.0;
const PAD_H_ICON_START: f32 = 16.0;
const ICON: f32 = 18.0;
const ICON_GAP: f32 = 8.0;
const LABEL: f32 = 14.0;

const HOVER: f32 = 0.08;
const PRESSED: f32 = 0.10;
const DISABLED_CONTENT: f32 = 0.38;
const DISABLED_CONTAINER: f32 = 0.12;

struct Palette {
    container: Option<Color>,
    content: Color,
    border: Option<Color>,
    hover: Color,
    pressed: Color,
}

fn palette(kind: ButtonKind, c: M3Colors, disabled: bool) -> Palette {
    if disabled {
        return Palette {
            container: match kind {
                ButtonKind::Primary | ButtonKind::Tonal => {
                    Some(c.on_surface.multiply_alpha(DISABLED_CONTAINER))
                }
                _ => None,
            },
            content: c.on_surface.multiply_alpha(DISABLED_CONTENT),
            border: (kind == ButtonKind::Outlined)
                .then(|| c.on_surface.multiply_alpha(DISABLED_CONTAINER)),
            hover: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
        };
    }
    match kind {
        ButtonKind::Primary => Palette {
            container: Some(c.primary),
            content: contrasting_text(c.primary),
            border: None,
            hover: blend(c.primary, contrasting_text(c.primary), HOVER as f64),
            pressed: blend(c.primary, contrasting_text(c.primary), PRESSED as f64),
        },
        ButtonKind::Tonal => {
            let container = c.surface_container_highest;
            Palette {
                container: Some(container),
                content: c.on_surface,
                border: None,
                hover: blend(container, c.on_surface, HOVER as f64),
                pressed: blend(container, c.on_surface, PRESSED as f64),
            }
        }
        ButtonKind::Outlined => Palette {
            container: None,
            content: c.primary,
            border: Some(c.outline),
            hover: c.primary.multiply_alpha(HOVER),
            pressed: c.primary.multiply_alpha(PRESSED),
        },
        ButtonKind::Plain => Palette {
            container: None,
            content: c.primary,
            border: None,
            hover: c.primary.multiply_alpha(HOVER),
            pressed: c.primary.multiply_alpha(PRESSED),
        },
    }
}

fn blend(base: Color, over: Color, amount: f64) -> Color {
    let mix = |base: u8, over: u8| {
        (base as f64 + (over as f64 - base as f64) * amount).round() as u8
    };
    let base = base.to_rgba8();
    let over = over.to_rgba8();
    Color::from_rgb8(
        mix(base.r, over.r),
        mix(base.g, over.g),
        mix(base.b, over.b),
    )
}

fn contrasting_text(background: Color) -> Color {
    let rgba = background.to_rgba8();
    let linear = |component: u8| {
        let value = component as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b);
    let black_contrast = (luminance + 0.05) / 0.05;
    let white_contrast = 1.05 / (luminance + 0.05);
    if black_contrast >= white_contrast {
        Color::from_rgb8(0, 0, 0)
    } else {
        Color::from_rgb8(255, 255, 255)
    }
}

// ---------------------------------------------------------------------------
// View construction
// ---------------------------------------------------------------------------

impl IntoView for M3Button {
    type V = AnyView;

    fn into_view(self) -> AnyView {
        let M3Button {
            content,
            kind,
            has_icon,
            icon,
            colors,
            disabled,
            on_click,
        } = self;

        let is_disabled = {
            let disabled = disabled.clone();
            move || disabled.as_ref().is_some_and(|f| f())
        };

        let icon_view: AnyView = match icon {
            None => empty().into_any(),
            Some(icon) => container(icon)
                .style(|s| {
                    s.size(ICON, ICON)
                        .flex_shrink(0.0_f32)
                        .items_center()
                        .justify_center()
                })
                .into_any(),
        };

        let row = h_stack((icon_view, content)).style(move |s| {
            s.items_center().justify_center().gap(if has_icon {
                ICON_GAP
            } else {
                0.0
            })
        });

        let mut button = floem_button(row);
        if let Some(f) = on_click {
            button = button.action(move || f());
        }

        let dis = is_disabled.clone();
        native_button_keyboard(button)
            .disabled(move || dis())
            .style(move |s| {
                let c = colors();
                let disabled = is_disabled();
                let p = palette(kind, c, disabled);
                let pad_left = if has_icon { PAD_H_ICON_START } else { PAD_H };
                let border = if p.border.is_some() { 1.0 } else { 0.0 };

                let s = s
                    .height(HEIGHT)
                    .min_width(0.0)
                    .items_center()
                    .justify_center()
                    .padding_left(pad_left - border)
                    .padding_right(PAD_H - border)
                    .padding_vert(0.0)
                    .border_radius(RADIUS)
                    .border(border)
                    .border_color(p.border.unwrap_or(Color::TRANSPARENT))
                    .background(p.container.unwrap_or(Color::TRANSPARENT))
                    // color is inherited, so the label and icon pick it up
                    .color(p.content)
                    .font_size(LABEL)
                    .font_weight(Weight::MEDIUM)
                    .cursor(if disabled {
                        CursorStyle::Default
                    } else {
                        CursorStyle::Pointer
                    });

                if disabled {
                    return s;
                }
                let (hover, pressed, ring) = (p.hover, p.pressed, c.primary);
                s.hover(move |s| s.background(hover))
                    .active(move |s| s.background(pressed))
                    .focus_visible(move |s| s.outline(2.0).outline_color(ring))
            })
            .into_any()
    }
}

// ---------------------------------------------------------------------------
// Compatibility wrappers (same signatures as before)
// ---------------------------------------------------------------------------

/// A themed text button. Attach the click handler and register the returned
/// view with the dialog's focus manager where needed.
pub fn button<T: Display + 'static>(
    text: impl Fn() -> T + 'static,
    kind: ButtonKind,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    M3Button::new(text)
        .kind(kind)
        .colors(move || m3_from_config(config))
        .into_view()
}

pub(crate) fn button_with_content(
    content: impl IntoView + 'static,
    kind: ButtonKind,
    config: ReadSignal<Arc<SparrowConfig>>,
) -> impl View {
    M3Button::with_content(content)
        .kind(kind)
        .colors(move || m3_from_config(config))
        .into_view()
}

// ---------------------------------------------------------------------------
// Focus manager (unchanged)
// ---------------------------------------------------------------------------

// Floem dispatches the native button click before its KeyDown listeners. Stop
// activation from also reaching Sparrow's editor, and leave Tab traversal to Floem.
pub(super) fn native_button_keyboard(view: impl View + 'static) -> impl View {
    let id = view.id();
    view.on_event_cont(EventListener::FocusGained, move |_| {
        FOCUSED_BUTTONS.with_borrow_mut(|buttons| buttons.insert(root_view(id), id));
    })
    .on_event_cont(EventListener::FocusLost, move |_| forget_button(id))
    .on_cleanup(move || forget_button(id))
    .on_event(EventListener::KeyDown, move |event| {
        if let Event::KeyDown(key) = event {
            if matches!(
                key.key.physical_key,
                PhysicalKey::Code(
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space
                )
            ) {
                return EventPropagation::Stop;
            }
        }
        EventPropagation::Continue
    })
}

thread_local! {
    static FOCUSED_BUTTONS: RefCell<HashMap<ViewId, ViewId>> = RefCell::new(HashMap::new());
}

fn root_view(mut id: ViewId) -> ViewId {
    while let Some(parent) = id.parent() {
        id = parent;
    }
    id
}

fn forget_button(id: ViewId) {
    FOCUSED_BUTTONS
        .with_borrow_mut(|buttons| buttons.retain(|_, button| *button != id));
}

pub(crate) fn native_button_has_focus(window: ViewId) -> bool {
    FOCUSED_BUTTONS.with_borrow(|buttons| buttons.contains_key(&root_view(window)))
}
