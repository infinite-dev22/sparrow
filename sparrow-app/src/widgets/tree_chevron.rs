use floem::{
    View,
    reactive::{ReadSignal, SignalGet, create_memo, untrack},
    views::{Decorators, svg},
};
use std::{f64::consts::FRAC_PI_2, sync::Arc};

use super::motion::{MotionToken, motion_progress};
use crate::config::{SparrowConfig, color::SparrowColor, icon::SparrowIcons};

pub(crate) fn tree_chevron(
    config: ReadSignal<Arc<SparrowConfig>>,
    expanded: impl Fn() -> bool + 'static,
    has_children: impl Fn() -> bool + 'static,
) -> impl View {
    let has_children = create_memo(move |_| has_children());
    let opened = create_memo(move |_| expanded());
    let reduced = create_memo(|_| crate::system_motion::workbench_reduces_motion());
    let progress = motion_progress(
        MotionToken::Micro,
        move || has_children.get() && opened.get(),
        untrack(|| has_children.get() && opened.get()),
    );
    let use_open_icon = create_memo(move |_| {
        if reduced.get() {
            opened.get()
        } else {
            progress.get() == 1.0
        }
    });
    svg(move || {
        config.get().ui_svg(if use_open_icon.get() {
            SparrowIcons::ITEM_OPENED
        } else {
            SparrowIcons::ITEM_CLOSED
        })
    })
    .style(move |s| {
        let progress = progress.get();
        let reduced = reduced.get();
        s.size(12, 12)
            .flex_shrink(0.0_f32)
            .apply_if(!reduced && progress < 1.0, |s| {
                s.rotate(FRAC_PI_2 * progress)
            })
            .color(if has_children.get() {
                let color = config.get().color(SparrowColor::SPARROW_ICON_ACTIVE);
                if reduced {
                    color.multiply_alpha(
                        1.0 - 0.8 * (progress * (1.0 - progress)) as f32,
                    )
                } else {
                    color
                }
            } else {
                floem::peniko::Color::TRANSPARENT
            })
    })
}
