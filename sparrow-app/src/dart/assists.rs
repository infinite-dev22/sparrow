//! Flutter-specific quick fix assists (`Alt+Enter`).
//!
//! Provides context-aware Flutter assists (Wrap with Padding, Center, Align,
//! SafeArea, Column, Row, Wrap, Expanded, Flexible, ClipRRect, ClipOval, ClipRect,
//! ClipPath, Card, Material, RepaintBoundary, DecoratedBox, FittedBox,
//! ColoredBox,
//! FractionallySizedBox, IntrinsicHeight, IntrinsicWidth, ConstrainedBox,
//! LimitedBox, OverflowBox, SizedOverflowBox, UnconstrainedBox, RotatedBox, Transform,
//! IgnorePointer, AbsorbPointer,
//! Visibility, Offstage, GestureDetector, InkWell, Tooltip, AspectRatio, Opacity,
//! AnimatedOpacity, AnimatedContainer, AnimatedPadding, AnimatedAlign,
//! AnimatedSize, AnimatedSwitcher, Hero, AnimatedScale, AnimatedRotation, AnimatedSlide,
//! AnimatedPositioned, Positioned, Container, SizedBox, Builder, Stack,
//! SingleChildScrollView, ListView, GridView, PageView, SliverToBoxAdapter, SliverPadding,
//! SliverFillRemaining, SliverOpacity, SliverAnimatedOpacity, SliverFadeTransition,
//! SliverVisibility, SliverSafeArea,
//! SliverIgnorePointer, SliverLayoutBuilder, SliverMainAxisGroup, SliverCrossAxisGroup,
//! SliverOffstage, SliverClipRRect, SliverClipPath, SliverClipRect,
//! SliverConstrainedCrossAxis, SliverCrossAxisExpanded,
//! Scrollbar,
//! SelectionArea, Semantics,
//! ExcludeSemantics, MouseRegion, Listener, Focus, FocusTraversalGroup, FocusScope,
//! TickerMode, LayoutBuilder, Remove this widget)
//! matching Android Studio.

use std::{collections::HashMap, path::Path};

use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, Position, Range, TextEdit, Url,
    WorkspaceEdit,
};

use super::regex::{DartAnalysis, analyze_dart_file};

/// Represents the target widget under cursor to be assisted.
#[derive(Debug, Clone)]
pub struct WidgetAssistTarget {
    pub name: String,
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_pos: Position,
    pub end_pos: Position,
    pub indentation: String,
    pub full_snippet: String,
}

/// Find the deepest widget containing the given position (line, col) or byte offset.
pub fn find_widget_at_position(
    source: &str,
    line: usize,
    col: usize,
) -> Option<WidgetAssistTarget> {
    let analysis = analyze_dart_file(source);
    find_widget_at_position_in_analysis(source, line, col, &analysis)
}

fn find_widget_at_position_in_analysis(
    source: &str,
    line: usize,
    col: usize,
    analysis: &DartAnalysis,
) -> Option<WidgetAssistTarget> {
    let line_offsets: Vec<usize> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(i, _)| i + 1))
        .collect();

    let offset_to_pos = |offset: usize| -> Position {
        let l = match line_offsets.binary_search(&offset) {
            Ok(idx) => idx,
            Err(idx) => idx.saturating_sub(1),
        };
        let l_start = line_offsets.get(l).copied().unwrap_or(0);
        let c = offset.saturating_sub(l_start);
        Position {
            line: l as u32,
            character: c as u32,
        }
    };

    let target_offset = line_offsets.get(line).copied().unwrap_or(0) + col;

    // Filter widgets whose instantiation range contains target_offset
    let mut matching: Vec<_> = analysis
        .widgets
        .iter()
        .filter_map(|w| {
            let (s, e) = w.instantiation_range?;
            if target_offset >= s && target_offset <= e {
                Some((w, s, e, e - s))
            } else {
                None
            }
        })
        .collect();

    // Pick the most specific (smallest span) containing widget
    matching.sort_by_key(|(_, _, _, len)| *len);

    let (widget, start_byte, end_byte, _) = matching.first()?;
    let start_pos = offset_to_pos(*start_byte);
    let end_pos = offset_to_pos(*end_byte);

    let line_start = line_offsets
        .get(start_pos.line as usize)
        .copied()
        .unwrap_or(0);
    let prefix = &source[line_start..*start_byte];
    let indentation: String =
        prefix.chars().take_while(|c| c.is_whitespace()).collect();
    let full_snippet = source[*start_byte..*end_byte].to_string();

    Some(WidgetAssistTarget {
        name: widget.class_name.clone(),
        start_byte: *start_byte,
        end_byte: *end_byte,
        start_pos,
        end_pos,
        indentation,
        full_snippet,
    })
}

/// Indent a multi-line string by `indent` spaces/characters.
fn indent_lines(text: &str, indent: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut result = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i == 0 {
            result.push_str(line);
        } else {
            result.push('\n');
            if !line.trim().is_empty() {
                result.push_str(indent);
                result.push_str(line);
            }
        }
    }
    result
}

/// Generate Flutter quick-fix code actions for the given file and position.
pub fn generate_flutter_code_actions(
    file_path: &Path,
    source: &str,
    line: usize,
    col: usize,
) -> Vec<CodeActionOrCommand> {
    let analysis = analyze_dart_file(source);
    let Some(target) =
        find_widget_at_position_in_analysis(source, line, col, &analysis)
    else {
        return Vec::new();
    };

    let Ok(uri) = Url::from_file_path(file_path) else {
        return Vec::new();
    };

    let base_range = Range {
        start: target.start_pos,
        end: target.end_pos,
    };

    let make_assist = |title: &str, new_text: String| -> CodeActionOrCommand {
        let text_edit = TextEdit {
            range: base_range,
            new_text,
        };
        let mut changes = HashMap::new();
        changes.insert(uri.clone(), vec![text_edit]);

        CodeActionOrCommand::CodeAction(CodeAction {
            title: title.to_string(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            diagnostics: None,
            edit: Some(WorkspaceEdit {
                changes: Some(changes),
                document_changes: None,
                change_annotations: None,
            }),
            command: None,
            is_preferred: Some(true),
            disabled: None,
            data: None,
        })
    };

    let mut actions = Vec::new();
    let child_indent = format!("{}  ", target.indentation);
    let indented_snippet = indent_lines(&target.full_snippet, "  ");

    // 1. Wrap with Padding
    let wrap_padding = format!(
        "Padding(\n{}padding: const EdgeInsets.all(8.0),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Padding", wrap_padding));

    // 2. Wrap with Center
    let wrap_center = format!(
        "Center(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Center", wrap_center));

    // 3. Wrap with Align
    let wrap_align = format!(
        "Align(\n{}alignment: Alignment.center,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Align", wrap_align));

    // 4. Wrap with SafeArea
    let wrap_safe_area = format!(
        "SafeArea(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with SafeArea", wrap_safe_area));

    // 4. Wrap with Column
    let wrap_column = format!(
        "Column(\n{}children: [\n{}  {},\n{}],\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with Column", wrap_column));

    // 5. Wrap with Row
    let wrap_row = format!(
        "Row(\n{}children: [\n{}  {},\n{}],\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with Row", wrap_row));

    // Wrap with Wrap
    let wrap_wrap = format!(
        "Wrap(\n{}children: [\n{}  {},\n{}],\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with Wrap", wrap_wrap));

    // Wrap with Stack
    let wrap_stack = format!(
        "Stack(\n{}children: [\n{}  {},\n{}],\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with Stack", wrap_stack));

    // Wrap box widgets with SliverToBoxAdapter when they are direct slivers
    if is_direct_child_of(&analysis, &target, &["CustomScrollView"]) {
        let wrap_sliver_to_box_adapter = format!(
            "SliverToBoxAdapter(\n{}child: {},\n{})",
            child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverToBoxAdapter",
            wrap_sliver_to_box_adapter,
        ));
    }

    // Wrap direct CustomScrollView children with SliverFillRemaining
    if is_direct_child_of(&analysis, &target, &["CustomScrollView"]) {
        let wrap_sliver_fill_remaining = format!(
            "SliverFillRemaining(\n{}hasScrollBody: false,\n{}child: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverFillRemaining",
            wrap_sliver_fill_remaining,
        ));
    }

    // Wrap direct sliver children with sliver-specific widgets
    if target.name.starts_with("Sliver")
        && is_direct_child_of(&analysis, &target, &["CustomScrollView"])
    {
        let wrap_sliver_padding = format!(
            "SliverPadding(\n{}padding: const EdgeInsets.all(8.0),\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist("Wrap with SliverPadding", wrap_sliver_padding));

        let wrap_sliver_opacity = format!(
            "SliverOpacity(\n{}opacity: 1.0,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist("Wrap with SliverOpacity", wrap_sliver_opacity));

        let wrap_sliver_animated_opacity = format!(
            "SliverAnimatedOpacity(\n{}opacity: 1.0,\n{}duration: const Duration(milliseconds: 300),\n{}sliver: {},\n{})",
            child_indent,
            child_indent,
            child_indent,
            indented_snippet,
            target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverAnimatedOpacity",
            wrap_sliver_animated_opacity,
        ));

        let wrap_sliver_fade_transition = format!(
            "SliverFadeTransition(\n{}opacity: const AlwaysStoppedAnimation<double>(1.0),\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverFadeTransition",
            wrap_sliver_fade_transition,
        ));

        let wrap_sliver_visibility = format!(
            "SliverVisibility(\n{}visible: true,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverVisibility",
            wrap_sliver_visibility,
        ));

        let wrap_sliver_safe_area = format!(
            "SliverSafeArea(\n{}sliver: {},\n{})",
            child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverSafeArea",
            wrap_sliver_safe_area,
        ));

        let wrap_sliver_ignore_pointer = format!(
            "SliverIgnorePointer(\n{}ignoring: false,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverIgnorePointer",
            wrap_sliver_ignore_pointer,
        ));

        let wrap_sliver_offstage = format!(
            "SliverOffstage(\n{}offstage: false,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverOffstage",
            wrap_sliver_offstage,
        ));

        let wrap_sliver_clip_rrect = format!(
            "SliverClipRRect(\n{}borderRadius: BorderRadius.circular(8.0),\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverClipRRect",
            wrap_sliver_clip_rrect,
        ));

        let wrap_sliver_clip_path = format!(
            "SliverClipPath(\n{}sliver: {},\n{})",
            child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverClipPath",
            wrap_sliver_clip_path,
        ));

        let wrap_sliver_clip_rect = format!(
            "SliverClipRect(\n{}sliver: {},\n{})",
            child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverClipRect",
            wrap_sliver_clip_rect,
        ));

        let wrap_sliver_layout_builder = format!(
            "SliverLayoutBuilder(\n{}builder: (context, constraints) {{\n{}  return {};\n{}}},\n{})",
            child_indent,
            child_indent,
            indented_snippet,
            child_indent,
            target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverLayoutBuilder",
            wrap_sliver_layout_builder,
        ));

        let wrap_sliver_main_axis_group = format!(
            "SliverMainAxisGroup(\n{}slivers: [\n{}  {},\n{}],\n{})",
            child_indent,
            child_indent,
            indented_snippet,
            child_indent,
            target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverMainAxisGroup",
            wrap_sliver_main_axis_group,
        ));

        let wrap_sliver_cross_axis_group = format!(
            "SliverCrossAxisGroup(\n{}slivers: [\n{}  {},\n{}],\n{})",
            child_indent,
            child_indent,
            indented_snippet,
            child_indent,
            target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverCrossAxisGroup",
            wrap_sliver_cross_axis_group,
        ));

        let wrap_sliver_constrained_cross_axis = format!(
            "SliverConstrainedCrossAxis(\n{}maxExtent: 600.0,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverConstrainedCrossAxis",
            wrap_sliver_constrained_cross_axis,
        ));

        let wrap_sliver_offstage = format!(
            "SliverOffstage(\n{}offstage: false,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverOffstage",
            wrap_sliver_offstage,
        ));
    }

    // SliverCrossAxisExpanded is valid only as a direct child of SliverCrossAxisGroup.
    if target.name.starts_with("Sliver")
        && is_direct_child_of(&analysis, &target, &["SliverCrossAxisGroup"])
    {
        let wrap_sliver_cross_axis_expanded = format!(
            "SliverCrossAxisExpanded(\n{}flex: 1,\n{}sliver: {},\n{})",
            child_indent, child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist(
            "Wrap with SliverCrossAxisExpanded",
            wrap_sliver_cross_axis_expanded,
        ));
    }

    // Wrap with SingleChildScrollView
    let wrap_single_child_scroll_view = format!(
        "SingleChildScrollView(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with SingleChildScrollView",
        wrap_single_child_scroll_view,
    ));

    // Wrap with ListView
    let wrap_list_view = format!(
        "ListView(\n{}children: [\n{}  {},\n{}],\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with ListView", wrap_list_view));

    // Wrap with GridView
    let wrap_grid_view = format!(
        "GridView.count(\n{}crossAxisCount: 2,\n{}children: [\n{}  {},\n{}],\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with GridView", wrap_grid_view));

    // Wrap with PageView
    let wrap_page_view = format!(
        "PageView(
{}children: [
{}  {},
{}],
{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with PageView", wrap_page_view));

    // Wrap scrollable widgets with Scrollbar
    if [
        "ListView",
        "GridView",
        "PageView",
        "SingleChildScrollView",
        "CustomScrollView",
        "ReorderableListView",
        "NestedScrollView",
        "ListWheelScrollView",
    ]
    .contains(&target.name.as_str())
    {
        let wrap_scrollbar = format!(
            "Scrollbar(\n{}child: {},\n{})",
            child_indent, indented_snippet, target.indentation
        );
        actions.push(make_assist("Wrap with Scrollbar", wrap_scrollbar));
    }

    // Wrap with SelectionArea
    let wrap_selection_area = format!(
        "SelectionArea(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with SelectionArea", wrap_selection_area));

    // Wrap with Semantics
    let wrap_semantics = format!(
        "Semantics(\n{}label: 'Describe this widget',\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Semantics", wrap_semantics));

    // Wrap with ExcludeSemantics
    let wrap_exclude_semantics = format!(
        "ExcludeSemantics(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with ExcludeSemantics",
        wrap_exclude_semantics,
    ));

    // Wrap with MouseRegion
    let wrap_mouse_region = format!(
        "MouseRegion(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with MouseRegion", wrap_mouse_region));

    // Wrap with Listener
    let wrap_listener = format!(
        "Listener(\n{}onPointerDown: (event) {{}},\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Listener", wrap_listener));

    // Wrap with Focus
    let wrap_focus = format!(
        "Focus(\n{}onFocusChange: (hasFocus) {{}},\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Focus", wrap_focus));

    // Wrap with FocusTraversalGroup
    let wrap_focus_traversal_group = format!(
        "FocusTraversalGroup(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with FocusTraversalGroup",
        wrap_focus_traversal_group,
    ));

    // Wrap with FocusScope
    let wrap_focus_scope = format!(
        "FocusScope(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with FocusScope", wrap_focus_scope));

    // Wrap with TickerMode
    let wrap_ticker_mode = format!(
        "TickerMode(\n{}enabled: false,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with TickerMode", wrap_ticker_mode));

    // 6. Wrap with Expanded or Flexible (valid only as a direct child of a flex widget)
    if is_direct_child_of(&analysis, &target, &["Row", "Column", "Flex"]) {
        for wrapper in ["Expanded", "Flexible"] {
            let wrap_flex = format!(
                "{wrapper}(\n{}child: {},\n{})",
                child_indent, indented_snippet, target.indentation
            );
            actions.push(make_assist(&format!("Wrap with {wrapper}"), wrap_flex));
        }
    }

    // 7. Wrap with ClipRRect
    let wrap_clip_rrect = format!(
        "ClipRRect(\n{}borderRadius: BorderRadius.circular(8.0),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with ClipRRect", wrap_clip_rrect));

    // Wrap with ClipOval
    let wrap_clip_oval = format!(
        "ClipOval(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with ClipOval", wrap_clip_oval));

    // Wrap with ClipRect
    let wrap_clip_rect = format!(
        "ClipRect(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with ClipRect", wrap_clip_rect));

    // Wrap with ClipPath
    let wrap_clip_path = format!(
        "ClipPath(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with ClipPath", wrap_clip_path));

    // Wrap with Card
    let wrap_card = format!(
        "Card(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Card", wrap_card));

    // Wrap with Material
    let wrap_material = format!(
        "Material(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Material", wrap_material));

    // Wrap with RepaintBoundary
    let wrap_repaint_boundary = format!(
        "RepaintBoundary(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with RepaintBoundary",
        wrap_repaint_boundary,
    ));

    // Wrap with DecoratedBox
    let wrap_decorated_box = format!(
        "DecoratedBox(\n{}decoration: const BoxDecoration(),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with DecoratedBox", wrap_decorated_box));

    // Wrap with ColoredBox
    let wrap_colored_box = format!(
        "ColoredBox(\n{}color: Colors.transparent,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with ColoredBox", wrap_colored_box));

    // Wrap with FittedBox
    let wrap_fitted_box = format!(
        "FittedBox(\n{}fit: BoxFit.contain,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with FittedBox", wrap_fitted_box));

    // Wrap with FractionallySizedBox
    let wrap_fractionally_sized_box = format!(
        "FractionallySizedBox(\n{}widthFactor: 1.0,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with FractionallySizedBox",
        wrap_fractionally_sized_box,
    ));

    // Wrap with IntrinsicHeight
    let wrap_intrinsic_height = format!(
        "IntrinsicHeight(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with IntrinsicHeight",
        wrap_intrinsic_height,
    ));

    // Wrap with IntrinsicWidth
    let wrap_intrinsic_width = format!(
        "IntrinsicWidth(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with IntrinsicWidth",
        wrap_intrinsic_width,
    ));

    // Wrap with ConstrainedBox
    let wrap_constrained_box = format!(
        "ConstrainedBox(\n{}constraints: const BoxConstraints(),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with ConstrainedBox",
        wrap_constrained_box,
    ));

    // Wrap with LimitedBox
    let wrap_limited_box = format!(
        "LimitedBox(\n{}maxWidth: 100.0,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with LimitedBox", wrap_limited_box));

    // Wrap with OverflowBox
    let wrap_overflow_box = format!(
        "OverflowBox(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with OverflowBox", wrap_overflow_box));

    // Wrap with SizedOverflowBox
    let wrap_sized_overflow_box = format!(
        "SizedOverflowBox(\n{}size: const Size(100.0, 100.0),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with SizedOverflowBox",
        wrap_sized_overflow_box,
    ));

    // Wrap with UnconstrainedBox
    let wrap_unconstrained_box = format!(
        "UnconstrainedBox(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with UnconstrainedBox",
        wrap_unconstrained_box,
    ));

    // Wrap with RotatedBox
    let wrap_rotated_box = format!(
        "RotatedBox(\n{}quarterTurns: 1,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with RotatedBox", wrap_rotated_box));

    // Wrap with Transform
    let wrap_transform = format!(
        "Transform.rotate(\n{}angle: 0.0,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Transform", wrap_transform));

    // Wrap with IgnorePointer
    let wrap_ignore_pointer = format!(
        "IgnorePointer(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with IgnorePointer", wrap_ignore_pointer));

    // Wrap with AbsorbPointer
    let wrap_absorb_pointer = format!(
        "AbsorbPointer(\n{}absorbing: true,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with AbsorbPointer", wrap_absorb_pointer));

    // Wrap with Visibility
    let wrap_visibility = format!(
        "Visibility(\n{}visible: true,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Visibility", wrap_visibility));

    // Wrap with Offstage
    let wrap_offstage = format!(
        "Offstage(\n{}offstage: false,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Offstage", wrap_offstage));

    // Wrap with GestureDetector
    let wrap_gesture_detector = format!(
        "GestureDetector(\n{}onTap: () {{}},\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with GestureDetector",
        wrap_gesture_detector,
    ));

    // Wrap with InkWell
    let wrap_ink_well = format!(
        "InkWell(\n{}onTap: () {{}},\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with InkWell", wrap_ink_well));

    // Wrap with Tooltip
    let wrap_tooltip = format!(
        "Tooltip(\n{}message: 'Tooltip',\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Tooltip", wrap_tooltip));

    // Wrap with AspectRatio
    let wrap_aspect_ratio = format!(
        "AspectRatio(\n{}aspectRatio: 1.0,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with AspectRatio", wrap_aspect_ratio));

    // Wrap with Opacity
    let wrap_opacity = format!(
        "Opacity(\n{}opacity: 0.5,\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Opacity", wrap_opacity));

    // Wrap with AnimatedOpacity
    let wrap_animated_opacity = format!(
        "AnimatedOpacity(\n{}opacity: 1.0,\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        target.indentation
    );
    actions.push(make_assist(
        "Wrap with AnimatedOpacity",
        wrap_animated_opacity,
    ));

    // Wrap with AnimatedContainer
    let wrap_animated_container = format!(
        "AnimatedContainer(\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with AnimatedContainer",
        wrap_animated_container,
    ));

    // Wrap with AnimatedPadding
    let wrap_animated_padding = format!(
        "AnimatedPadding(\n{}padding: const EdgeInsets.all(8.0),\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        target.indentation
    );
    actions.push(make_assist(
        "Wrap with AnimatedPadding",
        wrap_animated_padding,
    ));

    // Wrap with AnimatedAlign
    let wrap_animated_align = format!(
        "AnimatedAlign(\n{}alignment: Alignment.center,\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        target.indentation
    );
    actions.push(make_assist("Wrap with AnimatedAlign", wrap_animated_align));

    // Wrap with AnimatedSize
    let wrap_animated_size = format!(
        "AnimatedSize(\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with AnimatedSize", wrap_animated_size));

    // Wrap with AnimatedSwitcher
    let wrap_animated_switcher = format!(
        "AnimatedSwitcher(\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist(
        "Wrap with AnimatedSwitcher",
        wrap_animated_switcher,
    ));

    // Wrap with Hero
    let wrap_hero = format!(
        "Hero(\n{}tag: 'hero-tag',\n{}child: {},\n{})",
        child_indent, child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Hero", wrap_hero));

    // Wrap with AnimatedScale
    let wrap_animated_scale = format!(
        "AnimatedScale(\n{}scale: 1.0,\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        target.indentation
    );
    actions.push(make_assist("Wrap with AnimatedScale", wrap_animated_scale));

    // Wrap with AnimatedRotation
    let wrap_animated_rotation = format!(
        "AnimatedRotation(\n{}turns: 0.0,\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        target.indentation
    );
    actions.push(make_assist(
        "Wrap with AnimatedRotation",
        wrap_animated_rotation,
    ));

    // Wrap with AnimatedSlide
    let wrap_animated_slide = format!(
        "AnimatedSlide(\n{}offset: const Offset(0.0, 0.0),\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
        child_indent,
        child_indent,
        child_indent,
        indented_snippet,
        target.indentation
    );
    actions.push(make_assist("Wrap with AnimatedSlide", wrap_animated_slide));

    // Wrap with AnimatedPositioned (valid only as a direct child of Stack)
    if is_direct_child_of(&analysis, &target, &["Stack"]) {
        let wrap_positioned = format!(
            "Positioned(\n{}left: 0.0,\n{}top: 0.0,\n{}child: {},\n{})",
            child_indent,
            child_indent,
            child_indent,
            indented_snippet,
            target.indentation
        );
        actions.push(make_assist("Wrap with Positioned", wrap_positioned));

        let wrap_animated_positioned = format!(
            "AnimatedPositioned(\n{}left: 0.0,\n{}top: 0.0,\n{}duration: const Duration(milliseconds: 300),\n{}child: {},\n{})",
            child_indent,
            child_indent,
            child_indent,
            child_indent,
            indented_snippet,
            target.indentation
        );
        actions.push(make_assist(
            "Wrap with AnimatedPositioned",
            wrap_animated_positioned,
        ));
    }

    // 8. Wrap with Container
    let wrap_container = format!(
        "Container(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with Container", wrap_container));

    // 9. Wrap with SizedBox
    let wrap_sized_box = format!(
        "SizedBox(\n{}child: {},\n{})",
        child_indent, indented_snippet, target.indentation
    );
    actions.push(make_assist("Wrap with SizedBox", wrap_sized_box));

    // 10. Wrap with Builder
    let wrap_builder = format!(
        "Builder(\n{}builder: (context) {{\n{}  return {};\n{}}},\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with Builder", wrap_builder));

    // Wrap with LayoutBuilder
    let wrap_layout_builder = format!(
        "LayoutBuilder(\n{}builder: (context, constraints) {{\n{}  return {};\n{}}},\n{})",
        child_indent,
        child_indent,
        indented_snippet,
        child_indent,
        target.indentation
    );
    actions.push(make_assist("Wrap with LayoutBuilder", wrap_layout_builder));

    // 11. Remove this widget
    // If the widget has `child: X`, extract X; otherwise empty SizedBox / comment
    let remove_text = extract_child_widget(&target.full_snippet)
        .unwrap_or_else(|| "const SizedBox()".to_string());
    actions.push(make_assist(
        &format!("Remove this widget ({})", target.name),
        remove_text,
    ));

    actions
}

fn is_direct_child_of(
    analysis: &DartAnalysis,
    target: &WidgetAssistTarget,
    parent_names: &[&str],
) -> bool {
    let Some(target_widget) = analysis.widgets.iter().find(|widget| {
        widget.instantiation_range == Some((target.start_byte, target.end_byte))
    }) else {
        return false;
    };

    analysis.widgets.iter().any(|parent| {
        let Some((start, end)) = parent.instantiation_range else {
            return false;
        };
        parent_names.contains(&parent.class_name.as_str())
            && parent.depth.checked_add(1) == Some(target_widget.depth)
            && start < target.start_byte
            && end >= target.end_byte
    })
}

/// Helper to extract the `child: <Widget>` body from a widget instantiation snippet.
fn extract_child_widget(snippet: &str) -> Option<String> {
    let child_idx = snippet.find("child:")?;
    let after = &snippet[child_idx + "child:".len()..];
    let trimmed = after.trim_start();
    // Find either comma or end parenthesis
    let end_idx = trimmed.rfind(')').unwrap_or(trimmed.len());
    let candidate = trimmed[..end_idx].trim().trim_end_matches(',').trim();
    if candidate.is_empty() {
        None
    } else {
        Some(candidate.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_assists_for_widget() {
        let code = r#"
Widget build(BuildContext context) {
  return Text("Hello");
}
"#;
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 2, 10);
        assert!(!actions.is_empty());

        let titles: Vec<&str> = actions
            .iter()
            .map(|a| match a {
                CodeActionOrCommand::CodeAction(c) => c.title.as_str(),
                CodeActionOrCommand::Command(c) => c.title.as_str(),
            })
            .collect();

        assert!(!titles.contains(&"Wrap with widget..."));
        assert!(titles.contains(&"Wrap with Padding"));
        assert!(titles.contains(&"Wrap with Center"));
        assert!(titles.contains(&"Wrap with Align"));
        assert!(titles.contains(&"Wrap with SafeArea"));
        assert!(!titles.contains(&"Wrap with Expanded"));
        assert!(!titles.contains(&"Wrap with Flexible"));
        assert!(!titles.contains(&"Wrap with AnimatedPositioned"));
        assert!(titles.contains(&"Wrap with Column"));
        assert!(titles.contains(&"Wrap with Row"));
        assert!(titles.contains(&"Wrap with Wrap"));
        assert!(titles.contains(&"Wrap with Stack"));
        assert!(!titles.contains(&"Wrap with SliverToBoxAdapter"));
        assert!(!titles.contains(&"Wrap with SliverFillRemaining"));
        assert!(!titles.contains(&"Wrap with SliverPadding"));
        assert!(!titles.contains(&"Wrap with SliverOpacity"));
        assert!(!titles.contains(&"Wrap with SliverAnimatedOpacity"));
        assert!(!titles.contains(&"Wrap with SliverFadeTransition"));
        assert!(!titles.contains(&"Wrap with SliverVisibility"));
        assert!(!titles.contains(&"Wrap with SliverSafeArea"));
        assert!(!titles.contains(&"Wrap with SliverIgnorePointer"));
        assert!(!titles.contains(&"Wrap with SliverLayoutBuilder"));
        assert!(!titles.contains(&"Wrap with SliverMainAxisGroup"));
        assert!(!titles.contains(&"Wrap with SliverCrossAxisGroup"));
        assert!(!titles.contains(&"Wrap with SliverOffstage"));
        assert!(!titles.contains(&"Wrap with SliverClipRRect"));
        assert!(!titles.contains(&"Wrap with SliverClipPath"));
        assert!(!titles.contains(&"Wrap with SliverClipRect"));
        assert!(!titles.contains(&"Wrap with SliverConstrainedCrossAxis"));
        assert!(!titles.contains(&"Wrap with SliverCrossAxisExpanded"));
        assert!(titles.contains(&"Wrap with SingleChildScrollView"));
        assert!(titles.contains(&"Wrap with ListView"));
        assert!(titles.contains(&"Wrap with GridView"));
        assert!(titles.contains(&"Wrap with PageView"));
        assert!(titles.contains(&"Wrap with SelectionArea"));
        assert!(titles.contains(&"Wrap with Semantics"));
        assert!(titles.contains(&"Wrap with ExcludeSemantics"));
        assert!(titles.contains(&"Wrap with MouseRegion"));
        assert!(titles.contains(&"Wrap with Listener"));
        assert!(titles.contains(&"Wrap with Focus"));
        assert!(titles.contains(&"Wrap with FocusTraversalGroup"));
        assert!(titles.contains(&"Wrap with FocusScope"));
        assert!(titles.contains(&"Wrap with TickerMode"));
        assert!(!titles.contains(&"Wrap with Scrollbar"));
        assert!(titles.contains(&"Wrap with ClipRRect"));
        assert!(titles.contains(&"Wrap with ClipOval"));
        assert!(titles.contains(&"Wrap with ClipRect"));
        assert!(titles.contains(&"Wrap with ClipPath"));
        assert!(titles.contains(&"Wrap with Card"));
        assert!(titles.contains(&"Wrap with Material"));
        assert!(titles.contains(&"Wrap with RepaintBoundary"));
        assert!(titles.contains(&"Wrap with DecoratedBox"));
        assert!(titles.contains(&"Wrap with ColoredBox"));
        assert!(titles.contains(&"Wrap with FittedBox"));
        assert!(titles.contains(&"Wrap with FractionallySizedBox"));
        assert!(titles.contains(&"Wrap with IntrinsicHeight"));
        assert!(titles.contains(&"Wrap with IntrinsicWidth"));
        assert!(titles.contains(&"Wrap with ConstrainedBox"));
        assert!(titles.contains(&"Wrap with LimitedBox"));
        assert!(titles.contains(&"Wrap with OverflowBox"));
        assert!(titles.contains(&"Wrap with SizedOverflowBox"));
        assert!(titles.contains(&"Wrap with UnconstrainedBox"));
        assert!(titles.contains(&"Wrap with RotatedBox"));
        assert!(titles.contains(&"Wrap with Transform"));
        assert!(titles.contains(&"Wrap with IgnorePointer"));
        assert!(titles.contains(&"Wrap with AbsorbPointer"));
        assert!(titles.contains(&"Wrap with Visibility"));
        assert!(titles.contains(&"Wrap with GestureDetector"));
        assert!(titles.contains(&"Wrap with InkWell"));
        assert!(titles.contains(&"Wrap with Tooltip"));
        assert!(titles.contains(&"Wrap with AspectRatio"));
        assert!(titles.contains(&"Wrap with Opacity"));
        assert!(titles.contains(&"Wrap with AnimatedOpacity"));
        assert!(titles.contains(&"Wrap with AnimatedContainer"));
        assert!(titles.contains(&"Wrap with AnimatedPadding"));
        assert!(titles.contains(&"Wrap with AnimatedAlign"));
        assert!(titles.contains(&"Wrap with AnimatedSize"));
        assert!(titles.contains(&"Wrap with AnimatedSwitcher"));
        assert!(titles.contains(&"Wrap with Hero"));
        assert!(titles.contains(&"Wrap with AnimatedScale"));
        assert!(titles.contains(&"Wrap with AnimatedRotation"));
        assert!(titles.contains(&"Wrap with AnimatedSlide"));
        assert!(titles.contains(&"Wrap with Container"));
        assert!(titles.contains(&"Wrap with LayoutBuilder"));

        let align = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Align" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            align,
            Some(
                "Align(\n    alignment: Alignment.center,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let safe_area = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SafeArea" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            safe_area,
            Some("SafeArea(\n    child: Text(\"Hello\"),\n  )")
        );

        let clip_rrect = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ClipRRect" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            clip_rrect,
            Some(
                "ClipRRect(\n    borderRadius: BorderRadius.circular(8.0),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let clip_oval = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ClipOval" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            clip_oval,
            Some("ClipOval(\n    child: Text(\"Hello\"),\n  )")
        );

        let clip_rect = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ClipRect" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            clip_rect,
            Some("ClipRect(\n    child: Text(\"Hello\"),\n  )")
        );

        let clip_path = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ClipPath" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            clip_path,
            Some("ClipPath(\n    child: Text(\"Hello\"),\n  )")
        );

        let card = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Card" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(card, Some("Card(\n    child: Text(\"Hello\"),\n  )"));

        let material = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Material" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            material,
            Some("Material(\n    child: Text(\"Hello\"),\n  )")
        );

        let repaint_boundary = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with RepaintBoundary" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            repaint_boundary,
            Some("RepaintBoundary(\n    child: Text(\"Hello\"),\n  )")
        );

        let decorated_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with DecoratedBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            decorated_box,
            Some(
                "DecoratedBox(\n    decoration: const BoxDecoration(),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let colored_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ColoredBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            colored_box,
            Some(
                "ColoredBox(\n    color: Colors.transparent,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let fitted_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with FittedBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            fitted_box,
            Some(
                "FittedBox(\n    fit: BoxFit.contain,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let fractionally_sized_box =
            actions.iter().find_map(|action| match action {
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with FractionallySizedBox" =>
                {
                    action
                        .edit
                        .as_ref()?
                        .changes
                        .as_ref()?
                        .values()
                        .next()?
                        .first()
                        .map(|edit| edit.new_text.as_str())
                }
                _ => None,
            });
        assert_eq!(
            fractionally_sized_box,
            Some(
                "FractionallySizedBox(\n    widthFactor: 1.0,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let intrinsic_height = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with IntrinsicHeight" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            intrinsic_height,
            Some("IntrinsicHeight(\n    child: Text(\"Hello\"),\n  )")
        );

        let intrinsic_width = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with IntrinsicWidth" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            intrinsic_width,
            Some("IntrinsicWidth(\n    child: Text(\"Hello\"),\n  )")
        );

        let constrained_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ConstrainedBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            constrained_box,
            Some(
                "ConstrainedBox(\n    constraints: const BoxConstraints(),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let limited_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with LimitedBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            limited_box,
            Some(
                "LimitedBox(\n    maxWidth: 100.0,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let overflow_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with OverflowBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            overflow_box,
            Some("OverflowBox(\n    child: Text(\"Hello\"),\n  )")
        );

        let sized_overflow_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SizedOverflowBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            sized_overflow_box,
            Some(
                "SizedOverflowBox(\n    size: const Size(100.0, 100.0),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let unconstrained_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with UnconstrainedBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            unconstrained_box,
            Some("UnconstrainedBox(\n    child: Text(\"Hello\"),\n  )")
        );

        let rotated_box = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with RotatedBox" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            rotated_box,
            Some(
                "RotatedBox(\n    quarterTurns: 1,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let transform = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Transform" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            transform,
            Some(
                "Transform.rotate(\n    angle: 0.0,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let ignore_pointer = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with IgnorePointer" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            ignore_pointer,
            Some("IgnorePointer(\n    child: Text(\"Hello\"),\n  )")
        );

        let absorb_pointer = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AbsorbPointer" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            absorb_pointer,
            Some(
                "AbsorbPointer(\n    absorbing: true,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let visibility = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Visibility" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            visibility,
            Some(
                "Visibility(\n    visible: true,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let gesture_detector = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with GestureDetector" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            gesture_detector,
            Some(
                "GestureDetector(\n    onTap: () {},\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let ink_well = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with InkWell" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            ink_well,
            Some("InkWell(\n    onTap: () {},\n    child: Text(\"Hello\"),\n  )")
        );

        let tooltip = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Tooltip" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            tooltip,
            Some(
                "Tooltip(\n    message: 'Tooltip',\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let aspect_ratio = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AspectRatio" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            aspect_ratio,
            Some(
                "AspectRatio(\n    aspectRatio: 1.0,\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let opacity = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Opacity" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            opacity,
            Some("Opacity(\n    opacity: 0.5,\n    child: Text(\"Hello\"),\n  )")
        );

        let animated_opacity = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedOpacity" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_opacity,
            Some(
                "AnimatedOpacity(\n    opacity: 1.0,\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_container = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedContainer" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_container,
            Some(
                "AnimatedContainer(\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_padding = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedPadding" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_padding,
            Some(
                "AnimatedPadding(\n    padding: const EdgeInsets.all(8.0),\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_align = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedAlign" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_align,
            Some(
                "AnimatedAlign(\n    alignment: Alignment.center,\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_size = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedSize" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_size,
            Some(
                "AnimatedSize(\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_switcher = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedSwitcher" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_switcher,
            Some(
                "AnimatedSwitcher(\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let hero = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Hero" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            hero,
            Some("Hero(\n    tag: 'hero-tag',\n    child: Text(\"Hello\"),\n  )")
        );

        let animated_scale = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedScale" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_scale,
            Some(
                "AnimatedScale(\n    scale: 1.0,\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_rotation = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedRotation" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_rotation,
            Some(
                "AnimatedRotation(\n    turns: 0.0,\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let animated_slide = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedSlide" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_slide,
            Some(
                "AnimatedSlide(\n    offset: const Offset(0.0, 0.0),\n    duration: const Duration(milliseconds: 300),\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let wrap = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Wrap" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            wrap,
            Some("Wrap(\n    children: [\n      Text(\"Hello\"),\n    ],\n  )")
        );

        let stack = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Stack" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            stack,
            Some("Stack(\n    children: [\n      Text(\"Hello\"),\n    ],\n  )")
        );

        let single_child_scroll_view =
            actions.iter().find_map(|action| match action {
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SingleChildScrollView" =>
                {
                    action
                        .edit
                        .as_ref()?
                        .changes
                        .as_ref()?
                        .values()
                        .next()?
                        .first()
                        .map(|edit| edit.new_text.as_str())
                }
                _ => None,
            });
        assert_eq!(
            single_child_scroll_view,
            Some("SingleChildScrollView(\n    child: Text(\"Hello\"),\n  )")
        );

        let list_view = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ListView" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            list_view,
            Some("ListView(\n    children: [\n      Text(\"Hello\"),\n    ],\n  )")
        );

        let grid_view = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with GridView" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            grid_view,
            Some(
                "GridView.count(\n    crossAxisCount: 2,\n    children: [\n      Text(\"Hello\"),\n    ],\n  )"
            )
        );

        let page_view = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with PageView" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            page_view,
            Some("PageView(\n    children: [\n      Text(\"Hello\"),\n    ],\n  )")
        );

        let selection_area = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SelectionArea" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            selection_area,
            Some("SelectionArea(\n    child: Text(\"Hello\"),\n  )")
        );

        let semantics = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Semantics" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            semantics,
            Some(
                "Semantics(\n    label: 'Describe this widget',\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let exclude_semantics = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with ExcludeSemantics" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            exclude_semantics,
            Some("ExcludeSemantics(\n    child: Text(\"Hello\"),\n  )")
        );

        let mouse_region = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with MouseRegion" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            mouse_region,
            Some("MouseRegion(\n    child: Text(\"Hello\"),\n  )")
        );

        let listener = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Listener" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            listener,
            Some(
                "Listener(\n    onPointerDown: (event) {},\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let focus = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Focus" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            focus,
            Some(
                "Focus(\n    onFocusChange: (hasFocus) {},\n    child: Text(\"Hello\"),\n  )"
            )
        );

        let focus_traversal_group = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with FocusTraversalGroup" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            focus_traversal_group,
            Some("FocusTraversalGroup(\n    child: Text(\"Hello\"),\n  )")
        );

        let focus_scope = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with FocusScope" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            focus_scope,
            Some("FocusScope(\n    child: Text(\"Hello\"),\n  )")
        );

        let ticker_mode = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with TickerMode" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            ticker_mode,
            Some(
                "TickerMode(\n    enabled: false,\n    child: Text(\"Hello\"),\n  )"
            )
        );
    }

    #[test]
    fn extracts_child_widget_on_remove() {
        let code = r#"
Widget build(BuildContext context) {
  return Center(
    child: Text("Hello"),
  );
}
"#;
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 2, 10);
        let remove = actions.iter().find(|a| match a {
            CodeActionOrCommand::CodeAction(c) => {
                c.title.starts_with("Remove this widget")
            }
            _ => false,
        });
        assert!(remove.is_some());
        if let Some(CodeActionOrCommand::CodeAction(c)) = remove {
            let edit = c.edit.as_ref().unwrap();
            let changes = edit.changes.as_ref().unwrap();
            let edits = changes.values().next().unwrap();
            assert_eq!(edits[0].new_text, "Text(\"Hello\")");
        }
    }

    #[test]
    fn wraps_with_builder_and_sized_box() {
        let code = "Widget build(c) => Container();";
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 0, 20);
        let titles: Vec<&str> = actions
            .iter()
            .map(|a| match a {
                CodeActionOrCommand::CodeAction(c) => c.title.as_str(),
                CodeActionOrCommand::Command(c) => c.title.as_str(),
            })
            .collect();
        assert!(titles.contains(&"Wrap with SizedBox"));
        assert!(titles.contains(&"Wrap with Builder"));
        let layout_builder = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with LayoutBuilder" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            layout_builder,
            Some(
                "LayoutBuilder(\n  builder: (context, constraints) {\n    return Container();\n  },\n)"
            )
        );
    }

    #[test]
    fn wraps_with_offstage_without_hiding_widget() {
        let code = "Widget build(c) => Container();";
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 0, 20);
        let offstage = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Offstage" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            offstage,
            Some("Offstage(\n  offstage: false,\n  child: Container(),\n)")
        );
    }

    #[test]
    fn wraps_scrollable_widgets_with_scrollbar() {
        let code = "Widget build(c) => ListView();";
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 0, 20);
        let scrollbar = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Scrollbar" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(scrollbar, Some("Scrollbar(\n  child: ListView(),\n)"));
    }

    #[test]
    fn wraps_direct_flex_children_with_expanded_and_flexible() {
        let code = r#"
Widget build(BuildContext context) {
  return Row(
    children: [
      Text("Hello"),
    ],
  );
}
"#;
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 4, 12);
        let expanded = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Expanded" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            expanded,
            Some("Expanded(\n        child: Text(\"Hello\"),\n      )")
        );

        let flexible = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Flexible" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            flexible,
            Some("Flexible(\n        child: Text(\"Hello\"),\n      )")
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return Row(
    children: [
      Padding(
        child: Text("Hello"),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 5, 20);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Expanded"
                    || action.title == "Wrap with Flexible"
        )));
    }

    #[test]
    fn wraps_only_direct_stack_children_with_positioned_widgets() {
        let code = r#"
Widget build(BuildContext context) {
  return Stack(
    children: [
      Text("Hello"),
    ],
  );
}
"#;
        let path = Path::new("/workspace/lib/main.dart");
        let actions = generate_flutter_code_actions(path, code, 4, 12);
        let positioned = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Positioned" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            positioned,
            Some(
                "Positioned(\n        left: 0.0,\n        top: 0.0,\n        child: Text(\"Hello\"),\n      )"
            )
        );

        let animated_positioned = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with AnimatedPositioned" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            animated_positioned,
            Some(
                "AnimatedPositioned(\n        left: 0.0,\n        top: 0.0,\n        duration: const Duration(milliseconds: 300),\n        child: Text(\"Hello\"),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return Stack(
    children: [
      Padding(
        child: Text("Hello"),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 5, 20);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Positioned"
                    || action.title == "Wrap with AnimatedPositioned"
        )));

        let non_stack_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      Text("Hello"),
    ],
  );
}
"#;
        let non_stack_actions =
            generate_flutter_code_actions(path, non_stack_code, 4, 12);
        assert!(!non_stack_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with Positioned"
                    || action.title == "Wrap with AnimatedPositioned"
        )));
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_children_with_sliver_to_box_adapter() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      Text("Hello"),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 12);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverToBoxAdapter" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some("SliverToBoxAdapter(\n        child: Text(\"Hello\"),\n      )")
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      Padding(
        child: Text("Hello"),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 5, 20);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverToBoxAdapter"
        )));

        let non_sliver_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      Text("Hello"),
    ],
  );
}
"#;
        let non_sliver_actions =
            generate_flutter_code_actions(path, non_sliver_code, 4, 12);
        assert!(!non_sliver_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverToBoxAdapter"
        )));
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_padding() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverPadding" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverPadding(\n        padding: const EdgeInsets.all(8.0),\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverPadding"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverPadding"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_opacity() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverOpacity" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverOpacity(\n        opacity: 1.0,\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverOpacity"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverOpacity"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_animated_opacity() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverAnimatedOpacity" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverAnimatedOpacity(\n        opacity: 1.0,\n        duration: const Duration(milliseconds: 300),\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverAnimatedOpacity"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverAnimatedOpacity"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_visibility() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverVisibility" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverVisibility(\n        visible: true,\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverVisibility"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverVisibility"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_safe_area() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverSafeArea" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverSafeArea(\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverSafeArea"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverSafeArea"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_ignore_pointer() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverIgnorePointer" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverIgnorePointer(\n        ignoring: false,\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverIgnorePointer"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverIgnorePointer"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_layout_builder() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverLayoutBuilder" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverLayoutBuilder(\n        builder: (context, constraints) {\n          return SliverToBoxAdapter(child: Text(\"Hello\"));\n        },\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverLayoutBuilder"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverLayoutBuilder"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_cross_axis_group() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverCrossAxisGroup" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverCrossAxisGroup(\n        slivers: [\n          SliverToBoxAdapter(child: Text(\"Hello\")),\n        ],\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverCrossAxisGroup"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverCrossAxisGroup"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_offstage() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverOffstage" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverOffstage(\n        offstage: false,\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverOffstage"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverOffstage"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_main_axis_group() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverMainAxisGroup" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverMainAxisGroup(\n        slivers: [\n          SliverToBoxAdapter(child: Text(\"Hello\")),\n        ],\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverMainAxisGroup"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverMainAxisGroup"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_children_with_sliver_fill_remaining() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      Text("Hello"),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 12);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverFillRemaining" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverFillRemaining(\n        hasScrollBody: false,\n        child: Text(\"Hello\"),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      Padding(
        child: Text("Hello"),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 5, 20);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverFillRemaining"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      Text("Hello"),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 12);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverFillRemaining"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_clip_rrect() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverClipRRect" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverClipRRect(\n        borderRadius: BorderRadius.circular(8.0),\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverClipRRect"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverClipRRect"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_clip_path() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverClipPath" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverClipPath(\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverClipPath"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverClipPath"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_clip_rect() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverClipRect" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverClipRect(\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverClipRect"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverClipRect"
            ))
        );
    }

    #[test]
    fn wraps_direct_slivers_with_constrained_cross_axis() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverConstrainedCrossAxis" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverConstrainedCrossAxis(\n        maxExtent: 600.0,\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverConstrainedCrossAxis"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverConstrainedCrossAxis"
            ))
        );
    }

    #[test]
    fn wraps_only_direct_sliver_cross_axis_group_children_with_cross_axis_expanded()
    {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverCrossAxisGroup(
        slivers: [
          SliverToBoxAdapter(child: Text("Hello")),
        ],
      ),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 6, 11);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverCrossAxisExpanded" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverCrossAxisExpanded(\n            flex: 1,\n            sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n          )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverCrossAxisGroup(
        slivers: [
          SliverPadding(
            sliver: SliverToBoxAdapter(child: Text("Hello")),
          ),
        ],
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 8, 23);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverCrossAxisExpanded"
        )));

        let non_group_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_group_actions =
            generate_flutter_code_actions(path, non_group_code, 4, 7);
        assert!(!non_group_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverCrossAxisExpanded"
        )));
    }

    #[test]
    fn wraps_only_direct_custom_scroll_view_slivers_with_sliver_fade_transition() {
        let path = Path::new("/workspace/lib/main.dart");
        let code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let actions = generate_flutter_code_actions(path, code, 4, 7);
        let replacement = actions.iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverFadeTransition" =>
            {
                action
                    .edit
                    .as_ref()?
                    .changes
                    .as_ref()?
                    .values()
                    .next()?
                    .first()
                    .map(|edit| edit.new_text.as_str())
            }
            _ => None,
        });
        assert_eq!(
            replacement,
            Some(
                "SliverFadeTransition(\n        opacity: const AlwaysStoppedAnimation<double>(1.0),\n        sliver: SliverToBoxAdapter(child: Text(\"Hello\")),\n      )"
            )
        );

        let nested_code = r#"
Widget build(BuildContext context) {
  return CustomScrollView(
    slivers: [
      SliverPadding(
        sliver: SliverToBoxAdapter(child: Text("Hello")),
      ),
    ],
  );
}
"#;
        let nested_actions = generate_flutter_code_actions(path, nested_code, 6, 18);
        assert!(!nested_actions.iter().any(|action| matches!(
            action,
            CodeActionOrCommand::CodeAction(action)
                if action.title == "Wrap with SliverFadeTransition"
        )));

        let non_custom_scroll_view_code = r#"
Widget build(BuildContext context) {
  return Column(
    children: [
      SliverToBoxAdapter(child: Text("Hello")),
    ],
  );
}
"#;
        let non_custom_scroll_view_actions =
            generate_flutter_code_actions(path, non_custom_scroll_view_code, 4, 7);
        assert!(
            !non_custom_scroll_view_actions.iter().any(|action| matches!(
                action,
                CodeActionOrCommand::CodeAction(action)
                    if action.title == "Wrap with SliverFadeTransition"
            ))
        );
    }
}
