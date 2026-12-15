use floem::{
    peniko::Color,
    style::{CursorStyle, Style},
};

use crate::config::{SparrowConfig, color::SparrowColor};

/// Shared interaction styling for rows that keep selection and navigation in
/// their owning list or tree.
pub(crate) fn selectable_row_style(
    style: Style,
    config: &SparrowConfig,
    selected: bool,
) -> Style {
    selectable_row_style_with_selection_color(
        style,
        config,
        selected,
        SparrowColor::PANEL_SELECTION_BACKGROUND,
    )
}

pub(crate) fn selectable_row_style_with_selection_color(
    style: Style,
    config: &SparrowConfig,
    selected: bool,
    selection_color: &'static str,
) -> Style {
    selectable_row_style_with_selection_background(
        style,
        config,
        selected,
        config.color(selection_color),
    )
}

pub(crate) fn selectable_row_style_with_selection_background(
    style: Style,
    config: &SparrowConfig,
    selected: bool,
    selection_background: Color,
) -> Style {
    style
        .apply_if(selected, |s| s.background(selection_background))
        .hover(|s| {
            s.cursor(CursorStyle::Pointer).apply_if(!selected, |s| {
                s.background(config.color(SparrowColor::PANEL_HOVERED_BACKGROUND))
            })
        })
}
