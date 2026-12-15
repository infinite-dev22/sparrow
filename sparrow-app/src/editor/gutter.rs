use floem::{
    Renderer, View, ViewId,
    context::PaintCx,
    peniko::kurbo::{Point, Rect, Size},
    reactive::{Memo, SignalGet, SignalWith},
    text::{Attrs, AttrsList, FamilyOwned, TextLayout},
};
use im::HashMap;
use serde::{Deserialize, Serialize};
use sparrow_core::{buffer::rope_text::RopeText, mode::Mode};

use super::EditorData;
use crate::config::{SparrowConfig, color::SparrowColor};

pub(crate) const CHANGE_MARKER_WIDTH: f64 = 4.5;
pub(crate) const CHANGE_MARKER_HIT_WIDTH: f64 = 6.0;
pub(crate) const CODE_ACTION_LANE_WIDTH: f64 = 22.0;
pub(crate) const GUTTER_LEFT_PADDING: f64 = 4.0;

pub struct EditorGutterView {
    id: ViewId,
    editor: EditorData,
    width: f64,
    gutter_padding_right: Memo<f32>,
    lanes: Memo<GutterLanes>,
    previews: Memo<(Vec<crate::dart::ColorSwatch>, Vec<crate::dart::IconSwatch>)>,
}

pub(crate) fn editor_gutter_view(
    editor: EditorData,
    gutter_padding_right: Memo<f32>,
    lanes: Memo<GutterLanes>,
    previews: Memo<(Vec<crate::dart::ColorSwatch>, Vec<crate::dart::IconSwatch>)>,
) -> EditorGutterView {
    let id = ViewId::new();
    let bookmarks = editor.common.bookmarks;
    floem::reactive::create_effect(move |_| {
        bookmarks.get();
        lanes.get();
        previews.get();
        id.request_paint();
    });

    EditorGutterView {
        id,
        editor,
        width: 0.0,
        gutter_padding_right,
        lanes,
        previews,
    }
}

impl EditorGutterView {
    fn paint_head_changes(
        &self,
        cx: &mut PaintCx,
        viewport: Rect,
        config: &SparrowConfig,
    ) {
        use super::view::diff_markers::{gutter_span, hunks};
        let doc = self.editor.doc();
        let right = (self.width - GUTTER_LEFT_PADDING).max(0.0);
        for hunk in doc
            .head_changes()
            .with_untracked(|changes| hunks(&doc, changes))
        {
            let (top, bottom) = gutter_span(&self.editor, &hunk);
            let marker = Rect::new(
                (right - CHANGE_MARKER_WIDTH).max(0.0),
                (top - viewport.y0 + 1.0).max(0.0),
                right,
                (bottom - viewport.y0 - 1.0).min(viewport.height()),
            );
            if marker.height() > 0.0 {
                cx.fill(
                    &marker.to_rounded_rect(CHANGE_MARKER_WIDTH / 2.0),
                    config.color(hunk.color),
                    0.0,
                );
            }
        }
    }

    fn paint_sticky_headers(
        &self,
        cx: &mut PaintCx,
        is_normal: bool,
        config: &SparrowConfig,
    ) {
        if !is_normal {
            return;
        }

        if !config.editor.sticky_header {
            return;
        }
        let sticky_header_height = self.editor.sticky_header_height.get_untracked();
        if sticky_header_height == 0.0 {
            return;
        }

        let sticky_area_rect =
            Size::new(self.width + 25.0 + 30.0, sticky_header_height)
                .to_rect()
                .with_origin(Point::new(-25.0, 0.0))
                .inflate(25.0, 0.0);
        cx.fill(
            &sticky_area_rect,
            config.color(SparrowColor::SPARROW_DROPDOWN_SHADOW),
            3.0,
        );
        cx.fill(
            &sticky_area_rect,
            config.color(SparrowColor::EDITOR_STICKY_HEADER_BACKGROUND),
            0.0,
        );
    }

    fn paint_flutter_swatches(
        &self,
        cx: &mut floem::context::PaintCx,
        viewport: Rect,
        is_normal: bool,
        config: &SparrowConfig,
    ) {
        if !is_normal {
            return;
        }

        let doc = self.editor.doc();
        let path = doc.content.with_untracked(|c| c.path().cloned());
        let Some(path) = path else { return };
        let (colors, icons) = self.previews.get_untracked();
        let lanes = self.lanes.get_untracked();
        let origin = self.width - self.gutter_padding_right.get_untracked() as f64;
        let line_height = config.editor.line_height() as f64;
        let bookmarks =
            self.editor.common.bookmarks.with_untracked(|items| {
                items.get(&path).cloned().unwrap_or_default()
            });
        self.editor.screen_lines().with_untracked(|lines| {
            for (line, y) in lines.iter_lines_y() {
                let top = y - viewport.y0;
                if bookmarks.contains(&line) {
                    let x = origin + lanes.bookmark as f64 + 2.0;
                    let y = top + (line_height - 13.0) / 2.0;
                    let mut shape = floem::peniko::kurbo::BezPath::new();
                    shape.move_to((x, y));
                    shape.line_to((x + 10.0, y));
                    shape.line_to((x + 10.0, y + 13.0));
                    shape.line_to((x + 5.0, y + 9.0));
                    shape.line_to((x, y + 13.0));
                    shape.close_path();
                    cx.fill(
                        &shape,
                        floem::peniko::Color::from_rgb8(230, 189, 96),
                        0.0,
                    );
                }
                for (slot, swatch) in
                    colors.iter().filter(|c| c.line == line).enumerate()
                {
                    let rect = Rect::from_origin_size(
                        (
                            (origin
                                + lanes.colors as f64
                                + slot as f64 * 14.0
                                + 1.0)
                                .round(),
                            (top + (line_height - 12.0) / 2.0).round(),
                        ),
                        (12.0, 12.0),
                    );
                    let [r, g, b, a] = swatch.rgba;
                    cx.fill(
                        &rect,
                        floem::peniko::Color::from_rgba8(r, g, b, a),
                        0.0,
                    );
                }
                for (slot, icon) in
                    icons.iter().filter(|i| i.line == line).enumerate()
                {
                    if let Some(glyph) = icon.codepoint.and_then(char::from_u32) {
                        let family = FamilyOwned::parse_list(if icon.is_cupertino {
                            "CupertinoIcons"
                        } else {
                            "Material Icons"
                        })
                        .collect::<Vec<_>>();
                        let mut layout = TextLayout::new();
                        layout.set_text(
                            &glyph.to_string(),
                            AttrsList::new(
                                Attrs::new().family(&family).font_size(14.0).color(
                                    config.color(SparrowColor::EDITOR_FOREGROUND),
                                ),
                            ),
                            None,
                        );
                        cx.draw_text(
                            &layout,
                            Point::new(
                                origin + lanes.icons as f64 + slot as f64 * 16.0,
                                top + (line_height - layout.size().height) / 2.0,
                            ),
                        );
                    }
                }
            }
        });
    }
}

impl View for EditorGutterView {
    fn id(&self) -> ViewId {
        self.id
    }

    fn compute_layout(
        &mut self,
        _cx: &mut floem::context::ComputeLayoutCx,
    ) -> Option<floem::peniko::kurbo::Rect> {
        if let Some(width) = self.id.get_layout().map(|l| l.size.width as f64) {
            self.width = width;
        }
        None
    }

    fn paint(&mut self, cx: &mut floem::context::PaintCx) {
        let viewport = self.editor.viewport().get_untracked();
        let cursor = self.editor.cursor();
        let screen_lines = self.editor.screen_lines();
        let config = self.editor.common.config;

        let kind_is_normal =
            self.editor.kind.with_untracked(|kind| kind.is_normal());
        let (offset, mode) = cursor.with_untracked(|c| (c.offset(), c.get_mode()));
        let config = config.get_untracked();
        let line_height = config.editor.line_height() as f64;
        let last_line = self.editor.editor.last_line();
        let current_line = self
            .editor
            .doc()
            .buffer
            .with_untracked(|buffer| buffer.line_of_offset(offset));

        let family: Vec<FamilyOwned> =
            FamilyOwned::parse_list(&config.editor.font_family).collect();
        let attrs = Attrs::new()
            .family(&family)
            .color(config.color(SparrowColor::EDITOR_DIM))
            .font_size(config.editor.font_size() as f32);
        let attrs_list = AttrsList::new(attrs.clone());
        let current_line_attrs_list = AttrsList::new(
            attrs
                .clone()
                .color(config.color(SparrowColor::EDITOR_FOREGROUND)),
        );
        let show_relative = config.core.modal
            && config.editor.modal_mode_relative_line_numbers
            && mode != Mode::Insert
            && kind_is_normal;

        screen_lines.with_untracked(|screen_lines| {
            for (line, y) in screen_lines.iter_lines_y() {
                // If it ends up outside the bounds of the file, stop trying to display line numbers
                if line > last_line {
                    break;
                }
                let marked = self.editor.doc().content.with_untracked(|c| {
                    c.path().is_some_and(|path| {
                        self.editor.common.breakpoints.with_untracked(|all| {
                            all.get(path)
                                .is_some_and(|points| points.contains_key(&line))
                        })
                    })
                });
                if marked {
                    continue;
                }

                let text = if show_relative {
                    if line == current_line {
                        line + 1
                    } else {
                        line.abs_diff(current_line)
                    }
                } else {
                    line + 1
                }
                .to_string();

                let mut text_layout = TextLayout::new();
                if line == current_line {
                    text_layout.set_text(
                        &text,
                        current_line_attrs_list.clone(),
                        None,
                    );
                } else {
                    text_layout.set_text(&text, attrs_list.clone(), None);
                }
                let size = text_layout.size();
                let height = size.height;

                cx.draw_text(
                    &text_layout,
                    Point::new(
                        (self.width
                            - size.width
                            - self.gutter_padding_right.get_untracked() as f64)
                            .max(0.0),
                        y + (line_height - height) / 2.0 - viewport.y0,
                    ),
                );
            }
        });

        if kind_is_normal {
            self.paint_head_changes(cx, viewport, &config);
        }
        self.paint_flutter_swatches(cx, viewport, kind_is_normal, &config);
        self.paint_sticky_headers(cx, kind_is_normal, &config);
    }

    fn debug_name(&self) -> std::borrow::Cow<'static, str> {
        "Editor Gutter".into()
    }
}

#[derive(Default, Clone)]
pub struct FoldingRanges(pub Vec<FoldingRange>);

#[derive(Default, Clone)]
pub struct FoldedRanges(pub Vec<FoldedRange>);

impl FoldingRanges {
    pub fn set_all_folded(&mut self, folded: bool) {
        for range in &mut self.0 {
            range.status = if folded {
                FoldingRangeStatus::Fold
            } else {
                FoldingRangeStatus::Unfold
            };
        }
    }

    pub fn replace(&mut self, mut ranges: Vec<FoldingRange>) {
        let statuses: HashMap<_, _> = self
            .0
            .iter()
            .map(|range| ((range.start, range.end), range.status.clone()))
            .collect();
        for range in &mut ranges {
            if let Some(status) = statuses.get(&(range.start, range.end)) {
                range.status = status.clone();
            }
        }
        ranges.sort_by(|left, right| {
            left.start
                .line
                .cmp(&right.start.line)
                .then_with(|| right.end.line.cmp(&left.end.line))
                .then_with(|| left.start.character.cmp(&right.start.character))
        });
        self.0 = ranges;
    }

    pub fn unfold_containing_line(&mut self, line: u32) -> bool {
        let Some(range) = self.0.iter_mut().find(|range| {
            range.status.is_folded()
                && range.start.line < line
                && range.end.line > line
        }) else {
            return false;
        };
        range.status.click();
        true
    }

    pub fn get_folded_range(&self) -> FoldedRanges {
        let mut range = Vec::new();
        let mut limit_line = 0;
        for item in &self.0 {
            if item.start.line < limit_line && limit_line > 0 {
                continue;
            }
            if item.status.is_folded() {
                range.push(crate::editor::gutter::FoldedRange {
                    start: item.start,
                    end: item.end,
                });
                limit_line = item.end.line;
            }
        }

        FoldedRanges(range)
    }
    pub fn to_display_items(&self) -> Vec<FoldingDisplayItem> {
        let mut folded = HashMap::new();
        let mut unfold_start: HashMap<u32, FoldingDisplayItem> = HashMap::new();
        let mut unfold_end = HashMap::new();
        let mut limit_line = 0;
        for item in &self.0 {
            if item.start.line < limit_line && limit_line > 0 {
                continue;
            }
            match item.status {
                FoldingRangeStatus::Fold => {
                    folded.insert(
                        item.start.line,
                        FoldingDisplayItem::Folded(item.start),
                    );
                    limit_line = item.end.line;
                }
                FoldingRangeStatus::Unfold => {
                    unfold_start.insert(
                        item.start.line,
                        FoldingDisplayItem::UnfoldStart(item.start),
                    );
                    unfold_end.insert(
                        item.end.line,
                        FoldingDisplayItem::UnfoldEnd(item.end),
                    );
                    limit_line = 0;
                }
            };
        }
        for (key, val) in unfold_end {
            unfold_start.insert(key, val);
        }
        for (key, val) in folded {
            unfold_start.insert(key, val);
        }

        let mut items: Vec<_> =
            unfold_start.into_iter().map(|(_, item)| item).collect();
        items.sort_by_key(|item| {
            let position = item.position();
            (position.line, position.character)
        });
        items
    }
}

impl FoldedRanges {
    pub fn contains_line(&self, line: u32) -> bool {
        self.0
            .iter()
            .any(|range| range.start.line < line && range.end.line > line)
    }

    pub fn contain_line(&self, start_index: usize, line: u32) -> (bool, usize) {
        if start_index >= self.0.len() {
            return (false, start_index);
        }
        let mut last_index = start_index;
        for range in self.0[start_index..].iter() {
            if range.start.line >= line {
                return (false, last_index);
            } else if range.start.line < line && range.end.line > line {
                return (true, last_index);
            } else if range.end.line <= line {
                last_index += 1;
            }
        }
        (false, last_index)
    }
}

#[derive(Debug, Clone)]
pub struct FoldedRange {
    pub start: FoldingPosition,
    pub end: FoldingPosition,
}

#[derive(Debug, Clone)]
pub struct FoldingRange {
    pub start: FoldingPosition,
    pub end: FoldingPosition,
    pub status: FoldingRangeStatus,
    pub collapsed_text: Option<String>,
    pub kind: Option<FoldingRangeKind>,
}

impl FoldingRange {
    pub fn from_lsp(value: lsp_types::FoldingRange) -> Self {
        let lsp_types::FoldingRange {
            start_line,
            start_character,
            end_line,
            end_character,
            collapsed_text,
            kind,
            ..
        } = value;
        let status = FoldingRangeStatus::Unfold;
        Self {
            start: FoldingPosition {
                line: start_line,
                character: start_character,
                // kind: kind.clone().map(|x| FoldingRangeKind::from(x)),
            },
            end: FoldingPosition {
                line: end_line,
                character: end_character,
                // kind: kind.map(|x| FoldingRangeKind::from(x)),
            },
            status,
            collapsed_text,
            kind: kind.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Hash, Copy)]
pub struct FoldingPosition {
    pub line: u32,
    pub character: Option<u32>,
    // pub kind: Option<FoldingRangeKind>,
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub enum FoldingRangeStatus {
    Fold,
    #[default]
    Unfold,
}

impl FoldingRangeStatus {
    pub fn click(&mut self) {
        *self = if self.is_folded() {
            Self::Unfold
        } else {
            Self::Fold
        };
    }
    pub fn is_folded(&self) -> bool {
        *self == Self::Fold
    }
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum FoldingDisplayItem {
    UnfoldStart(FoldingPosition),
    Folded(FoldingPosition),
    UnfoldEnd(FoldingPosition),
}

impl FoldingDisplayItem {
    pub fn position(&self) -> FoldingPosition {
        match self {
            FoldingDisplayItem::UnfoldStart(x) => *x,
            FoldingDisplayItem::Folded(x) => *x,
            FoldingDisplayItem::UnfoldEnd(x) => *x,
        }
    }
}

#[derive(Debug, Eq, PartialEq, Deserialize, Serialize, Clone, Hash, Copy)]
pub enum FoldingRangeKind {
    Comment,
    Imports,
    Region,
}

impl From<lsp_types::FoldingRangeKind> for FoldingRangeKind {
    fn from(value: lsp_types::FoldingRangeKind) -> Self {
        match value {
            lsp_types::FoldingRangeKind::Comment => FoldingRangeKind::Comment,
            lsp_types::FoldingRangeKind::Imports => FoldingRangeKind::Imports,
            lsp_types::FoldingRangeKind::Region => FoldingRangeKind::Region,
        }
    }
}

/// Positions relative to the right edge of the line-number column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GutterLanes {
    pub breakpoint: f32,
    pub bookmark: f32,
    pub colors: f32,
    pub icons: f32,
    pub run: f32,
    pub padding: f32,
}
impl GutterLanes {
    pub fn new(
        colors: usize,
        icons: usize,
        bookmarks: bool,
        run: bool,
        tests: bool,
    ) -> Self {
        let breakpoint = -12.0;
        let icons_x = 4.0;
        let colors_x = icons_x + icons as f32 * 16.0;
        let bookmark = colors_x + colors as f32 * 14.0;
        let run_x = bookmark + if bookmarks { 14.0 } else { 0.0 };
        let padding = run_x
            + if run { 24.0 } else { 0.0 }
            + if tests { 48.0 } else { 0.0 }
            + CODE_ACTION_LANE_WIDTH as f32
            + CHANGE_MARKER_HIT_WIDTH as f32;
        Self {
            breakpoint,
            bookmark,
            colors: colors_x,
            icons: icons_x,
            run: run_x,
            padding,
        }
    }
}
#[cfg(test)]
mod lane_tests {
    use super::*;
    #[test]
    fn simultaneous_decorations_have_independent_nonoverlapping_space() {
        let minimal = GutterLanes::new(0, 0, false, false, false);
        let full = GutterLanes::new(2, 2, true, true, true);
        assert!(full.breakpoint < 0.0);
        assert_eq!(full.colors, full.icons + 32.0);
        assert_eq!(full.bookmark, full.colors + 28.0);
        assert_eq!(full.run, full.bookmark + 14.0);
        assert!(full.padding > minimal.padding + 100.0);
    }
}

#[cfg(test)]
mod folding_tests {
    use super::*;

    fn folding_range(
        start: u32,
        end: u32,
        status: FoldingRangeStatus,
    ) -> FoldingRange {
        FoldingRange {
            start: FoldingPosition {
                line: start,
                character: None,
            },
            end: FoldingPosition {
                line: end,
                character: None,
            },
            status,
            collapsed_text: None,
            kind: None,
        }
    }

    #[test]
    fn folding_state_toggles_and_persists_across_lsp_refreshes() {
        let mut ranges =
            FoldingRanges(vec![folding_range(2, 8, FoldingRangeStatus::Unfold)]);
        ranges.0[0].status.click();
        ranges.replace(vec![folding_range(2, 8, FoldingRangeStatus::Unfold)]);

        assert!(ranges.0[0].status.is_folded());
        ranges.0[0].status.click();
        assert!(!ranges.0[0].status.is_folded());
    }

    #[test]
    fn folded_ranges_hide_only_the_lines_between_the_boundaries() {
        let ranges = FoldingRanges(vec![
            folding_range(2, 10, FoldingRangeStatus::Fold),
            folding_range(4, 7, FoldingRangeStatus::Fold),
        ]);
        let folded = ranges.get_folded_range();

        assert!(!folded.contains_line(2));
        assert!(folded.contains_line(3));
        assert!(folded.contains_line(9));
        assert!(!folded.contains_line(10));
        assert_eq!(folded.0.len(), 1);
    }

    #[test]
    fn moving_into_a_folded_range_unfolds_it() {
        let mut ranges =
            FoldingRanges(vec![folding_range(2, 8, FoldingRangeStatus::Fold)]);

        assert!(ranges.unfold_containing_line(5));
        assert!(!ranges.0[0].status.is_folded());
        assert!(!ranges.unfold_containing_line(5));
    }
}
