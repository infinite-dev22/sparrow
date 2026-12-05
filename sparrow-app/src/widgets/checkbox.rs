//! Material 3 checkbox for floem 0.2.0.
//!
//! ```ignore
//! M3Checkbox::new(move || selected.get())
//!     .label(|| "Match case")
//!     .config(config)
//!     .on_change(move |checked| selected.set(checked))
//!
//! // tri-state (select-all style)
//! M3Checkbox::tri(move || CheckboxState::from_selection(total.get(), n.get()))
//!     .on_change(move |all| select_all(all))
//! ```
//!
use std::{fmt::Display, rc::Rc, sync::Arc, time::Duration};

use crate::{
    config::{SparrowConfig, icon::SparrowIcons},
    widgets::M3Colors,
};
use floem::{
    AnyView, IntoView,
    peniko::Color,
    reactive::{ReadSignal, SignalGet},
    style::{CursorStyle, Style, Transition},
    views::{
        Checkbox, CheckboxClass, Decorators, container, empty, h_stack, label,
        stack, svg,
    },
};
// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// The aggregate state of a checkbox representing several items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckboxState {
    Unchecked,
    Mixed,
    Checked,
}

impl CheckboxState {
    pub(crate) fn from_selection(total: usize, selected: usize) -> Self {
        if selected == 0 {
            Self::Unchecked
        } else if selected == total {
            Self::Checked
        } else {
            Self::Mixed
        }
    }
}

// ---------------------------------------------------------------------------
// Spec constants (dp)
// ---------------------------------------------------------------------------

const BOX: f32 = 16.0;
const STROKE: f32 = 1.2;
const RADIUS: f32 = 4.0;
const STATE_LAYER: f32 = 40.0;
const LABEL_GAP: f32 = 4.0;
const LABEL_SIZE: f32 = 14.0;
const HOVER: f32 = 0.08;
const PRESSED: f32 = 0.10;
const DISABLED: f32 = 0.38;
const CHECK_SVG: &str = include_str!("../../../icons/lucide/check.svg");
const MINUS_SVG: &str = include_str!("../../../icons/codicons/remove.svg");

fn icon_svg(
    config: Option<ReadSignal<Arc<SparrowConfig>>>,
    icon: &'static str,
    fallback: &'static str,
) -> impl Fn() -> String + 'static {
    move || {
        config
            .map(|config| config.get().ui_svg(icon))
            .unwrap_or_else(|| fallback.to_owned())
    }
}

fn anim() -> Transition {
    Transition::ease_in_out(Duration::from_millis(100))
}

// ---------------------------------------------------------------------------
// Colour resolution
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Look {
    /// Box fill (transparent when unchecked).
    fill: Color,
    /// Box border.
    border: Color,
    /// Check / dash colour.
    mark: Color,
    /// Focus ring.
    ring: Color,
    /// Hover state layer.
    hover: Color,
    /// Pressed state layer.
    pressed: Color,
    /// Label colour.
    text: Color,
}

fn look(c: M3Colors, state: CheckboxState, error: bool, disabled: bool) -> Look {
    let filled = state != CheckboxState::Unchecked;
    let accent = if error { c.error } else { c.primary };
    // unchecked layers use on-surface, checked ones use the accent
    let layer = if filled || error {
        accent
    } else {
        c.on_surface
    };

    if disabled {
        let dim = c.on_surface.multiply_alpha(DISABLED);
        return Look {
            fill: if filled { dim } else { Color::TRANSPARENT },
            border: dim,
            mark: c.surface,
            ring: dim,
            hover: Color::TRANSPARENT,
            pressed: Color::TRANSPARENT,
            text: dim,
        };
    }

    let outline = if error { c.error } else { c.on_surface_variant };
    Look {
        fill: if filled { accent } else { Color::TRANSPARENT },
        border: if filled { accent } else { outline },
        mark: if error { c.on_error } else { c.on_primary },
        ring: accent,
        hover: layer.multiply_alpha(HOVER),
        pressed: layer.multiply_alpha(PRESSED),
        text: c.on_surface,
    }
}

/// Styles floem's checkbox svg (class `CheckboxClass`) as the M3 18dp box.
/// Floem's default theme sets hover, active, focus and disabled backgrounds on
/// the same class, so each is pinned to the resolved fill here.
fn box_class_style(s: Style, l: Look, disabled: bool) -> Style {
    s.class(CheckboxClass, move |s| {
        s.size(BOX, BOX)
            .min_width(BOX)
            .flex_shrink(0.0_f32)
            .padding(0.0)
            .background(l.fill)
            .border(STROKE)
            .border_color(l.border)
            .border_radius(RADIUS)
            .color(l.mark)
            .cursor(if disabled {
                CursorStyle::Default
            } else {
                CursorStyle::Pointer
            })
            .transition_background(anim())
            .hover(move |s| s.background(l.fill))
            .active(move |s| s.background(l.fill))
            .focus(move |s| {
                s.background(l.fill).hover(move |s| s.background(l.fill))
            })
            .focus_visible(move |s| s.outline(2.0).outline_color(l.ring))
            .disabled(move |s| s.background(l.fill).color(l.mark))
    })
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub struct M3Checkbox {
    state: Rc<dyn Fn() -> CheckboxState>,
    colors: Rc<dyn Fn() -> M3Colors>,
    colors_explicit: bool,
    config: Option<ReadSignal<Arc<SparrowConfig>>>,
    label: Option<AnyView>,
    compact: bool,
    error: Option<Rc<dyn Fn() -> bool>>,
    disabled: Option<Rc<dyn Fn() -> bool>>,
    on_change: Option<Rc<dyn Fn(bool)>>,
}

impl M3Checkbox {
    /// Two-state checkbox.
    pub fn new(checked: impl Fn() -> bool + 'static) -> Self {
        Self::tri(move || {
            if checked() {
                CheckboxState::Checked
            } else {
                CheckboxState::Unchecked
            }
        })
    }

    /// Checked / unchecked / indeterminate. Activating a mixed box reports `true`.
    pub(crate) fn tri(state: impl Fn() -> CheckboxState + 'static) -> Self {
        let fallback = M3Colors::derive(
            Color::from_rgb8(0x14, 0x12, 0x18),
            Color::from_rgb8(0xE6, 0xE0, 0xE9),
            Color::from_rgb8(0xD0, 0xBC, 0xFF),
            Color::from_rgb8(0x93, 0x8F, 0x99),
        );
        Self {
            state: Rc::new(state),
            colors: Rc::new(move || fallback),
            colors_explicit: false,
            config: None,
            label: None,
            compact: false,
            error: None,
            disabled: None,
            on_change: None,
        }
    }

    pub fn colors(mut self, colors: impl Fn() -> M3Colors + 'static) -> Self {
        self.colors = Rc::new(colors);
        self.colors_explicit = true;
        self
    }

    /// Resolves checkbox marks and default colors using the active app theme.
    pub fn config(mut self, config: ReadSignal<Arc<SparrowConfig>>) -> Self {
        self.config = Some(config);
        if !self.colors_explicit {
            self.colors = Rc::new(move || crate::widgets::m3_from_config(config));
        }
        self
    }

    /// Clicking the label toggles the box, as in M3.
    pub fn label<T: Display + 'static>(
        mut self,
        text: impl Fn() -> T + 'static,
    ) -> Self {
        self.label = Some(label(text).style(|s| s.selectable(false)).into_any());
        self
    }

    /// Use the compact hit target for dense tree and list rows.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn error(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.error = Some(Rc::new(f));
        self
    }

    pub fn disabled(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.disabled = Some(Rc::new(f));
        self
    }

    /// Receives the new checked value. Store it; the box is controlled.
    pub fn on_change(mut self, f: impl Fn(bool) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

// ---------------------------------------------------------------------------
// View construction
// ---------------------------------------------------------------------------

impl M3Checkbox {
    pub fn into_view(self) -> AnyView {
        let M3Checkbox {
            state,
            colors,
            colors_explicit: _,
            config,
            label,
            compact,
            error,
            disabled,
            on_change,
        } = self;

        let is_disabled = {
            let d = disabled.clone();
            move || d.as_ref().is_some_and(|f| f())
        };
        let is_error = move || error.as_ref().is_some_and(|f| f());

        let resolve = {
            let state = state.clone();
            let is_disabled = is_disabled.clone();
            move || look(colors(), state(), is_error(), is_disabled())
        };

        // --- the box (floem's checkbox, restyled) --------------------------
        // Clicks on the box itself arrive through `on_update`; clicks on the
        // state layer and label arrive through the row handler below. Both
        // report the same value.

        let mut core = Checkbox::new_custom(
            {
                let state = state.clone();
                move || state() == CheckboxState::Checked
            },
            "",
        );
        if let Some(f) = on_change.clone() {
            core = core.on_update(move |v| f(v));
        }

        let check_mark = svg(icon_svg(config, SparrowIcons::CHECK, CHECK_SVG))
            .style({
                let resolve = resolve.clone();
                move |s| s.size(BOX, BOX).color(resolve().mark)
            })
            .style({
                let state = state.clone();
                move |s| {
                    s.absolute()
                        .size(BOX, BOX)
                        .items_center()
                        .justify_center()
                        .pointer_events_none()
                        .apply_if(state() != CheckboxState::Checked, |s| s.hide())
                }
            });

        // Indeterminate minus drawn over the box (floem's svg only draws a tick).
        let dash = svg(icon_svg(config, SparrowIcons::REMOVE, MINUS_SVG))
            .style({
                let resolve = resolve.clone();
                move |s| s.size(BOX, BOX).color(resolve().mark)
            })
            .style({
                let state = state.clone();
                move |s| {
                    s.absolute()
                        .size(BOX, BOX)
                        .items_center()
                        .justify_center()
                        .pointer_events_none()
                        .apply_if(state() != CheckboxState::Mixed, |s| s.hide())
                }
            });

        let box_stack = stack((core, check_mark, dash))
            .style(|s| s.size(BOX, BOX).flex_shrink(0.0_f32));

        let state_layer = if compact { 22.0 } else { STATE_LAYER };

        let halo = container(box_stack).style({
            let resolve = resolve.clone();
            let is_disabled = is_disabled.clone();
            move |s| {
                let l = resolve();
                let s = s
                    .size(state_layer, state_layer)
                    .flex_shrink(0.0_f32)
                    .items_center()
                    .justify_center()
                    .border_radius(state_layer / 2.0)
                    .transition_background(anim());
                if is_disabled() {
                    s
                } else {
                    s.hover(move |s| s.background(l.hover))
                        .active(move |s| s.background(l.pressed))
                }
            }
        });

        // --- row -------------------------------------------------------------

        let has_label = label.is_some();
        let label_view: AnyView = match label {
            Some(l) => container(l)
                .style({
                    let resolve = resolve.clone();
                    move |s| s.color(resolve().text).font_size(LABEL_SIZE)
                })
                .into_any(),
            None => empty().into_any(),
        };

        let click_state = state.clone();
        let click_change = on_change.clone();
        let dis = is_disabled.clone();
        h_stack((halo, label_view))
            .on_click_stop(move |_| {
                if let Some(f) = &click_change {
                    f(click_state() != CheckboxState::Checked);
                }
            })
            .disabled(move || dis())
            .style(move |s| {
                let l = resolve();
                box_class_style(
                    s.items_center()
                        .gap(if has_label { LABEL_GAP } else { 0.0 })
                        .cursor(if is_disabled() {
                            CursorStyle::Default
                        } else {
                            CursorStyle::Pointer
                        }),
                    l,
                    is_disabled(),
                )
            })
            .into_any()
    }
}

impl IntoView for M3Checkbox {
    type V = AnyView;

    fn into_view(self) -> AnyView {
        M3Checkbox::into_view(self)
    }
}

#[cfg(test)]
mod tests {
    use super::CheckboxState::{self, *};
    use std::sync::Arc;

    use floem::{peniko::Color, reactive::create_rw_signal};

    use crate::config::{SparrowConfig, color::SparrowColor};

    #[test]
    fn group_checkbox_reports_empty_none_partial_and_full_selection() {
        for (total, selected, state) in [
            (0, 0, Unchecked),
            (2, 0, Unchecked),
            (2, 1, Mixed),
            (2, 2, Checked),
        ] {
            assert_eq!(CheckboxState::from_selection(total, selected), state);
        }
    }

    #[test]
    fn checkbox_mark_sources_are_svg_markup() {
        let check_svg =
            super::icon_svg(None, super::SparrowIcons::CHECK, super::CHECK_SVG)();
        let minus_svg =
            super::icon_svg(None, super::SparrowIcons::REMOVE, super::MINUS_SVG)();
        assert!(check_svg.trim_start().starts_with("<svg"));
        assert!(minus_svg.trim_start().starts_with("<svg"));
    }

    #[test]
    fn config_sets_the_checkbox_palette_from_the_app_theme() {
        let mut app_config = SparrowConfig::default();
        app_config.color.ui.insert(
            SparrowColor::PANEL_BACKGROUND.to_owned(),
            Color::from_rgb8(0x12, 0x34, 0x56),
        );
        app_config.color.ui.insert(
            SparrowColor::PANEL_FOREGROUND.to_owned(),
            Color::from_rgb8(0xAB, 0xCD, 0xEF),
        );
        app_config.color.ui.insert(
            SparrowColor::SPARROW_BUTTON_PRIMARY_BACKGROUND.to_owned(),
            Color::from_rgb8(0x23, 0x45, 0x67),
        );
        app_config.color.ui.insert(
            SparrowColor::SPARROW_BUTTON_PRIMARY_FOREGROUND.to_owned(),
            Color::from_rgb8(0xFE, 0xDC, 0xBA),
        );
        app_config.color.ui.insert(
            SparrowColor::SPARROW_BORDER.to_owned(),
            Color::from_rgb8(0x45, 0x67, 0x89),
        );
        app_config.color.ui.insert(
            SparrowColor::SPARROW_ERROR.to_owned(),
            Color::from_rgb8(0xCD, 0x34, 0x56),
        );
        let config = create_rw_signal(Arc::new(app_config)).read_only();

        let checkbox = super::M3Checkbox::new(|| false).config(config);
        let colors = (checkbox.colors)();

        assert_eq!(colors.primary, Color::from_rgb8(0x23, 0x45, 0x67));
        assert_eq!(colors.on_primary, Color::from_rgb8(0xFE, 0xDC, 0xBA));
    }
}
