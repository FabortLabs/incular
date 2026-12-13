//! EditableText configuration and measurement contracts.
//!
//! Covers the descriptor setters (order effects, clamping floors,
//! conflicting ranges), sizing under bounded and unbounded constraints,
//! paint output for text/placeholder/caret/selection, alignment,
//! obscuring, semantic exposure, and invalidation on content, style, and
//! identical updates. All assertions use public tree APIs only.

mod common;

use common::*;
use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, PaintCommand};
use incular_semantics::{SemanticActionKind, SemanticRole};
use incular_text::{TextAlign, TextEditingController, TextSelection, TextStyle};
use incular_widgets::internal::*;
use std::time::Instant;

fn mount_field(
    controller: TextEditingController,
    build: impl FnOnce(EditableText) -> EditableText,
) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Widget::from(build(
            EditableText::new(controller).text_direction(incular_widgets::TextDirection::Ltr),
        )))
        .expect("mount field");
    (tree, root)
}

fn layout_loose(tree: &mut WidgetTree) {
    tree.layout(Constraints::loose(Size::new(300., 300.)))
        .expect("layout");
}

fn field_size(tree: &WidgetTree, id: ElementId) -> Size {
    tree.element_bounds(id).expect("field bounds").size
}

fn semantic_id(tree: &mut WidgetTree, id: ElementId) -> incular_semantics::SemanticNodeId {
    tree.update_semantics();
    tree.semantic_node_for_element(id).expect("semantic node")
}

#[test]
fn multiline_tracks_max_lines_with_last_setter_winning() {
    let controller = TextEditingController::new();
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.multiline(true).max_lines(Some(3))
    });
    layout_loose(&mut tree);
    assert!(tree.is_multiline_text_field(root));

    tree.update(
        root,
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .max_lines(Some(1)),
        ),
    )
    .expect("update");
    layout_loose(&mut tree);
    assert!(!tree.is_multiline_text_field(root));

    tree.update(
        root,
        Widget::from(
            EditableText::new(controller)
                .text_direction(incular_widgets::TextDirection::Ltr)
                .multiline(true),
        ),
    )
    .expect("update");
    layout_loose(&mut tree);
    assert!(tree.is_multiline_text_field(root));
    let sid = semantic_id(&mut tree, root);
    assert_eq!(
        tree.semantics().node(sid).expect("node").role,
        SemanticRole::TextArea,
        "multiline fields expose the text-area role"
    );
}

#[test]
fn line_count_floor_is_one() {
    let controller = TextEditingController::with_text("hi");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.max_lines(Some(0)).min_lines(Some(0))
    });
    layout_loose(&mut tree);
    assert!(
        !tree.is_multiline_text_field(root),
        "a zero max-lines clamp must stay single-line"
    );
    let floored = field_size(&tree, root);

    let (mut tree_2, root_2) = mount_field(controller, |field| {
        field.max_lines(Some(1)).min_lines(Some(1))
    });
    layout_loose(&mut tree_2);
    assert_eq!(field_size(&tree_2, root_2), floored);
}

#[test]
fn conflicting_min_max_lines_stay_deterministic() {
    // min_lines above max_lines is not renormalized: the minimum height
    // wins over the capped intrinsic height, deterministically.
    let controller = TextEditingController::with_text("hi");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.min_lines(Some(5)).max_lines(Some(2))
    });
    layout_loose(&mut tree);
    let conflicted = field_size(&tree, root);

    let (mut plain, plain_root) = mount_field(controller.clone(), |field| {
        field.min_lines(Some(5)).max_lines(None)
    });
    layout_loose(&mut plain);
    assert_eq!(
        field_size(&plain, plain_root),
        conflicted,
        "a conflicting cap must not move the minimum-dominated height"
    );

    let (mut single, single_root) = mount_field(controller, |field| field.min_lines(Some(1)));
    layout_loose(&mut single);
    assert!(
        conflicted.height > field_size(&single, single_root).height,
        "five minimum lines must exceed one"
    );
}

#[test]
fn desired_size_expands_and_unbounded_width() {
    let controller = TextEditingController::with_text("hi");
    let (mut tree, root) =
        mount_field(controller.clone(), |field| field.size(Size::new(120., 40.)));
    layout_loose(&mut tree);
    assert_eq!(field_size(&tree, root), Size::new(120., 40.));

    tree.update(
        root,
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .size(Size::new(120., 40.))
                .expands(true),
        ),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(field_size(&tree, root), Size::new(200., 200.));

    let (mut unbounded, unbounded_root) = mount_field(controller, |field| field);
    unbounded.layout(Constraints::unbounded()).expect("layout");
    assert_eq!(field_size(&unbounded, unbounded_root).width, 260.);

    // height() preserves the current width while replacing the height.
    let (mut sized, sized_root) = mount_field(TextEditingController::with_text("hi"), |field| {
        field.size(Size::new(120., 40.)).height(55.)
    });
    layout_loose(&mut sized);
    assert_eq!(field_size(&sized, sized_root), Size::new(120., 55.));
}

fn placeholder_gray_runs(list: &DisplayList) -> usize {
    list.expanded()
        .commands()
        .iter()
        .filter(|command| {
            matches!(
                command,
                PaintCommand::GlyphRun { color, .. }
                    if *color == Color::rgba(150, 154, 170, 255)
            )
        })
        .count()
}

#[test]
fn empty_field_paints_placeholder_then_text() {
    let controller = TextEditingController::new();
    let (mut tree, _) = mount_field(controller.clone(), |field| {
        field.placeholder("Name").size(Size::new(180., 32.))
    });
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    assert_eq!(
        placeholder_gray_runs(&tree.paint()),
        1,
        "empty field paints one gray placeholder run"
    );

    controller.set_text("Ada");
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let list = tree.paint();
    assert_eq!(
        placeholder_gray_runs(&list),
        0,
        "committed text replaces the placeholder"
    );
    assert!(
        list.expanded().commands().iter().any(|command| matches!(
            command,
            PaintCommand::GlyphRun { color, .. }
                if *color == TextStyle::default().color
        )),
        "committed text paints in the style color"
    );
}

#[test]
fn cursor_paints_geometry_and_color_when_focused() {
    let controller = TextEditingController::with_text("hi");
    let caret = Color::rgba(255, 0, 0, 255);
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .cursor_width(3.)
            .cursor_color(caret)
            .size(Size::new(180., 32.))
    });
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    controller.reset_caret(Instant::now());
    let caret_rects: Vec<Rect> = tree
        .paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color } if *color == caret => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(caret_rects.len(), 1, "one caret rect while focused");
    assert!((caret_rects[0].size.width - 3.).abs() < f32::EPSILON);
    assert!(caret_rects[0].size.height > 0.);

    // Zero width, hidden cursor, and lost focus all remove the caret.
    for build in [
        |field: EditableText| field.cursor_width(0.),
        |field: EditableText| field.show_cursor(false),
    ] {
        tree.update(
            root,
            Widget::from(
                build(
                    EditableText::new(controller.clone())
                        .text_direction(incular_widgets::TextDirection::Ltr),
                )
                .size(Size::new(180., 32.)),
            ),
        )
        .expect("update");
        tree.layout(Constraints::tight(Size::new(180., 32.)))
            .expect("layout");
        tree.set_focused(root, true, Instant::now())
            .expect("focus field");
        controller.reset_caret(Instant::now());
        assert!(
            !tree
                .paint()
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(
                    command,
                    PaintCommand::Rect { color, .. } if *color == caret
                )),
            "caret must disappear"
        );
    }

    tree.set_focused(root, false, Instant::now())
        .expect("unfocus field");
    assert!(
        !tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(
                command,
                PaintCommand::Rect { color, .. } if *color == caret
            )),
        "unfocused field paints no caret"
    );
}

#[test]
fn cursor_height_and_radius_shape() {
    let controller = TextEditingController::with_text("hi");
    let caret = Color::rgba(255, 0, 0, 255);
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .cursor_height(Some(10.))
            .cursor_radius(2.)
            .cursor_color(caret)
            .size(Size::new(180., 32.))
    });
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    controller.reset_caret(Instant::now());
    let list = tree.paint();
    assert!(
        list.expanded().commands().iter().any(|command| matches!(
            command,
            PaintCommand::RRect { brush, .. } if *brush == Brush::Solid(caret)
        )),
        "rounded caret paints as a rounded rect"
    );
    let heights: Vec<f32> = list
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::RRect { rrect, .. } => Some(rrect.rect.size.height),
            _ => None,
        })
        .collect();
    assert_eq!(heights, vec![10.]);
}

#[test]
fn raw_selection_highlight_follows_the_range_and_color_not_focus() {
    let controller = TextEditingController::with_text("hello");
    controller.set_selection(TextSelection { base: 0, extent: 2 });
    let highlight = Color::rgba(0, 255, 0, 255);
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.selection_color(highlight).size(Size::new(180., 32.))
    });
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(
                command,
                PaintCommand::Rect { color, .. } if *color == highlight
            )),
        "focused selection paints the highlight"
    );

    tree.set_focused(root, false, Instant::now())
        .expect("unfocus field");
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(
                command,
                PaintCommand::Rect { color, .. } if *color == highlight
            )),
        "a valid controller range still paints after blur"
    );
    controller.set_selection(TextSelection::collapsed(2));
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .unwrap();
    assert!(
        !tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(
                command,
                PaintCommand::Rect { color, .. } if *color == highlight
            )),
        "a collapsed range has no highlight"
    );
}

#[test]
fn center_alignment_shifts_glyphs() {
    // Glyph-run origins stay zero; alignment lives in per-glyph offsets.
    fn first_glyph_x(list: &DisplayList) -> f32 {
        let mut shift = Offset::ZERO;
        for command in list.expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform } => {
                    shift = shift + transform.translation_offset();
                }
                PaintCommand::GlyphRun { run, .. } => {
                    if let Some(glyph) = run.glyphs.first() {
                        return shift.x + glyph.offset.x;
                    }
                }
                _ => {}
            }
        }
        panic!("expected a glyph run");
    }
    let controller = TextEditingController::with_text("hi");
    let origin_x = |align: TextAlign| {
        let (mut tree, _) = mount_field(controller.clone(), |field| {
            field.text_align(align).size(Size::new(200., 32.))
        });
        tree.layout(Constraints::tight(Size::new(200., 32.)))
            .expect("layout");
        first_glyph_x(&tree.paint())
    };
    let start = origin_x(TextAlign::Start);
    let centered = origin_x(TextAlign::Center);
    assert!(
        centered > start + 5.,
        "centered text must start right of start-aligned text"
    );
}

#[test]
fn obscure_masks_paint_keeps_semantics() {
    let controller = TextEditingController::with_text("é");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.obscure_text(true).size(Size::new(180., 32.))
    });
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    // Flutter uses one bullet per UTF-16 code unit, not UTF-8 byte.
    assert_eq!(glyph_count(&tree.paint()), 1);

    let (mut plain, _) = mount_field(controller.clone(), |field| field.size(Size::new(180., 32.)));
    plain
        .layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    assert_eq!(glyph_count(&plain.paint()), 1);

    let sid = semantic_id(&mut tree, root);
    let node = tree.semantics().node(sid).expect("node");
    assert_eq!(node.value.as_deref(), Some("•"));
    assert!(node.state.obscured);
}

#[test]
fn identical_reapplication_schedules_nothing() {
    let controller = TextEditingController::with_text("hi");
    let (mut tree, root) =
        mount_field(controller.clone(), |field| field.size(Size::new(180., 32.)));
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let _ = tree.paint();
    let before = tree.diagnostics();
    tree.update(
        root,
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .size(Size::new(180., 32.)),
        ),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let _ = tree.paint();
    let after = tree.diagnostics();
    assert_eq!(after.layouts, before.layouts);
    assert_eq!(after.paints, before.paints);
    assert_eq!(after.rebuilds, before.rebuilds);
    assert!(
        tree.text_controller(root)
            .is_some_and(|current| current == controller)
    );
}

#[test]
fn content_and_style_changes_repaint_with_layout() {
    let controller = TextEditingController::with_text("hi");
    let (mut tree, root) =
        mount_field(controller.clone(), |field| field.size(Size::new(180., 32.)));
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let _ = tree.paint();
    let before = tree.diagnostics();
    controller.set_text("hello, world");
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let _ = tree.paint();
    let after_content = tree.diagnostics();
    assert!(after_content.layouts > before.layouts);
    assert!(after_content.paints > before.paints);

    let style = TextStyle {
        color: Color::rgba(10, 20, 30, 255),
        ..TextStyle::default()
    };
    tree.update(
        root,
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .style(style)
                .size(Size::new(180., 32.)),
        ),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let _ = tree.paint();
    let after_style = tree.diagnostics();
    assert!(after_style.layouts > after_content.layouts);
    assert!(after_style.paints > after_content.paints);
}

#[test]
fn submit_invokes_current_callback_with_text() {
    use std::{cell::Cell, rc::Rc};
    let controller = TextEditingController::with_text("go");
    let first = Rc::new(Cell::new(0));
    let observed_first = first.clone();
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .on_submit(move |text| {
                assert_eq!(text, "go");
                observed_first.set(observed_first.get() + 1);
            })
            .size(Size::new(180., 32.))
    });
    layout_loose(&mut tree);
    assert!(tree.submit_text_field(root));
    assert_eq!(first.get(), 1);
}

#[test]
fn input_hints_reach_the_native_snapshot() {
    use incular_widgets::{TextInputActionHint, TextInputTypeHint};
    let controller = TextEditingController::new();
    let (mut tree, root) = mount_field(controller, |field| {
        field
            .input_type(TextInputTypeHint::Email)
            .input_action(TextInputActionHint::Send)
            .size(Size::new(180., 32.))
    });
    layout_loose(&mut tree);
    let snapshot = tree
        .text_field_input_snapshot(root)
        .expect("input snapshot");
    assert_eq!(snapshot.input_type, TextInputTypeHint::Email);
    assert_eq!(snapshot.input_action, TextInputActionHint::Send);
}

#[test]
fn input_geometry_is_the_snapshot_without_its_text() {
    let controller = TextEditingController::with_text("hello world");
    controller.set_selection(TextSelection { base: 2, extent: 7 });
    let (mut tree, root) =
        mount_field(controller.clone(), |field| field.size(Size::new(180., 32.)));
    layout_loose(&mut tree);
    let snapshot = tree
        .text_field_input_snapshot(root)
        .expect("input snapshot");
    let geometry = tree
        .text_field_input_geometry(root)
        .expect("input geometry");
    assert_eq!(&*snapshot.text, "hello world");
    assert_eq!(&*geometry.text, "");
    assert_eq!(
        geometry,
        incular_widgets::internal::TextFieldInputSnapshot {
            text: std::sync::Arc::default(),
            ..snapshot.clone()
        }
    );

    // A host compares its last snapshot against the field without copying.
    assert!(tree.text_field_value_matches(
        root,
        &snapshot.text,
        snapshot.selection,
        snapshot.composing
    ));
    assert!(!tree.text_field_value_matches(root, "hello", snapshot.selection, snapshot.composing));
    controller.set_selection(TextSelection::collapsed(3));
    assert!(!tree.text_field_value_matches(
        root,
        &snapshot.text,
        snapshot.selection,
        snapshot.composing
    ));
    controller.set_text("hello world");
    assert!(tree.text_field_value_matches(root, "hello world", TextSelection::collapsed(11), None));
}

#[test]
fn semantic_text_selection_and_actions() {
    let controller = TextEditingController::with_text("hello");
    controller.set_selection(TextSelection { base: 1, extent: 3 });
    let (mut tree, root) =
        mount_field(controller.clone(), |field| field.size(Size::new(180., 32.)));
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let sid = semantic_id(&mut tree, root);
    let node = tree.semantics().node(sid).expect("node");
    assert_eq!(node.role, SemanticRole::TextField);
    assert_eq!(node.value.as_deref(), Some("hello"));
    assert_eq!(
        node.state
            .selection
            .map(|selection| (selection.base, selection.extent)),
        Some((1, 3))
    );
    assert!(node.actions.contains(&SemanticActionKind::Focus));
    // Flutter keeps selection metadata for a valid range, but both
    // mutation actions require input focus (rendering/editable.dart).
    for action in [
        SemanticActionKind::SetSelection,
        SemanticActionKind::SetText,
    ] {
        assert!(
            !node.actions.contains(&action),
            "unfocused field has {action:?}"
        );
    }
    assert!(node.state.editable);

    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    tree.update_semantics();
    let sid = semantic_id(&mut tree, root);
    let node = tree.semantics().node(sid).expect("node");
    for action in [
        SemanticActionKind::SetSelection,
        SemanticActionKind::SetText,
    ] {
        assert!(
            node.actions.contains(&action),
            "focused editable field lacks {action:?}"
        );
    }

    let snapshot = tree
        .text_field_input_snapshot(root)
        .expect("input snapshot");
    assert_eq!(&*snapshot.text, "hello");
    assert!(snapshot.enabled && !snapshot.read_only && !snapshot.obscure_text);

    tree.update(
        root,
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .enabled(false)
                .size(Size::new(180., 32.)),
        ),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    let sid = semantic_id(&mut tree, root);
    let node = tree.semantics().node(sid).expect("node");
    assert!(!node.actions.contains(&SemanticActionKind::SetText));
    assert!(!node.actions.contains(&SemanticActionKind::SetSelection));
    assert!(!node.state.editable);

    tree.update(
        root,
        Widget::from(
            EditableText::new(controller)
                .text_direction(incular_widgets::TextDirection::Ltr)
                .enabled(true)
                .read_only(true)
                .size(Size::new(180., 32.)),
        ),
    )
    .expect("update");
    tree.layout(Constraints::tight(Size::new(180., 32.)))
        .expect("layout");
    assert!(!tree.text_field_is_editable(root));
    assert!(tree.text_field_is_read_only(root));
    tree.set_focused(root, true, Instant::now())
        .expect("focus the read-only field");
    let sid = semantic_id(&mut tree, root);
    let node = tree.semantics().node(sid).expect("node");
    assert!(!node.actions.contains(&SemanticActionKind::SetText));
    assert!(node.actions.contains(&SemanticActionKind::SetSelection));
    assert!(node.state.read_only);
    assert!(!node.state.editable);
    tree.set_focused(root, false, Instant::now()).expect("blur");
    let sid = semantic_id(&mut tree, root);
    let node = tree.semantics().node(sid).expect("node");
    assert!(!node.actions.contains(&SemanticActionKind::SetSelection));
}

/// Flutter's `EditableText` has no inset: `maxLines: 3` over five lines is
/// three lines tall and `minLines: 2` two lines (scenarios
/// `text__editable_max_lines_sizing`, `text__editable_min_lines_sizing`). A
/// wrapper's content padding adds to that.
#[test]
fn the_bare_editor_is_its_lines_tall_and_content_padding_adds() {
    let line = {
        let (mut tree, id) = mount_field(TextEditingController::with_text("a"), |field| field);
        layout_loose(&mut tree);
        field_size(&tree, id).height
    };
    assert!(line > 0. && line.fract() == 0., "{line}");
    let (mut tree, id) = mount_field(TextEditingController::with_text("a\nb\nc\nd\ne"), |field| {
        field.max_lines(Some(3))
    });
    layout_loose(&mut tree);
    assert_eq!(field_size(&tree, id).height, 3. * line);
    let (mut tree, id) = mount_field(TextEditingController::with_text("a"), |field| {
        field.min_lines(Some(2)).max_lines(Some(4))
    });
    layout_loose(&mut tree);
    assert_eq!(field_size(&tree, id).height, 2. * line);
    let (mut tree, id) = mount_field(TextEditingController::with_text("a\nb\nc\nd\ne"), |field| {
        field
            .max_lines(Some(3))
            .content_padding(incular_config::EdgeInsets::all(8.))
    });
    layout_loose(&mut tree);
    assert_eq!(field_size(&tree, id).height, 3. * line + 16.);
}

#[test]
fn an_obscured_editor_accepts_one_line_but_rejects_multiline_before_mount_or_update() {
    let controller = TextEditingController::with_text("secret");
    let make = |lines: Option<usize>, obscured| {
        Widget::from(
            EditableText::new(controller.clone())
                .text_direction(incular_widgets::TextDirection::Ltr)
                .max_lines(lines)
                .obscure_text(obscured),
        )
    };
    let mut tree = WidgetTree::new();
    let field = tree.mount(make(Some(1), true)).unwrap();
    for lines in [Some(2), None] {
        let bad = make(lines, true);
        let mut fresh = WidgetTree::new();
        for error in [
            fresh.mount(bad.clone()).unwrap_err(),
            tree.update(field, bad).unwrap_err(),
        ] {
            let TreeError::InvalidWidgetConfiguration { widget, reason } = error else {
                panic!("unexpected error {error:?}");
            };
            assert_eq!(widget, "EditableText");
            assert!(reason.contains("single line"));
        }
        assert!(fresh.root().is_none());
        assert_eq!(tree.root(), Some(field));
        assert_eq!(tree.text_controller(field), Some(controller.clone()));
    }
    tree.update(field, make(Some(2), false)).unwrap();
    assert!(tree.is_multiline_text_field(field));
}

#[test]
fn a_raw_editor_at_zero_area_keeps_selection_updates_safe() {
    let controller = TextEditingController::with_text("X");
    let (mut tree, field) = mount_field(controller.clone(), |field| field);
    let zero = Constraints::tight(Size::ZERO);
    tree.layout(zero).unwrap();
    assert_eq!(field_size(&tree, field), Size::ZERO);
    let _ = tree.paint();
    controller.set_selection(TextSelection::collapsed(0));
    tree.layout(zero).unwrap();
    let _ = tree.paint();
    assert_eq!(field_size(&tree, field), Size::ZERO);
    assert_eq!(
        controller.selection_if_set(),
        Some(TextSelection::collapsed(0))
    );
}

#[test]
fn the_local_caret_remains_finite_under_a_singular_affine_transform() {
    use incular_text::TextAffinity;
    use incular_widgets::{GlobalKey, Transform};

    let controller = TextEditingController::new();
    let key = GlobalKey::new();
    let field = Widget::from(
        EditableText::new(controller).text_direction(incular_widgets::TextDirection::Ltr),
    )
    .with_key(key);
    let root = Transform::scale(0., field);
    let mut tree = WidgetTree::new();
    tree.mount(root.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let id = tree.element_with_key(&key.into()).unwrap();
    let caret = tree
        .editable_local_caret_rect(id, 0, TextAffinity::Downstream)
        .unwrap();
    assert!(caret.origin.x.is_finite() && caret.origin.y.is_finite());
    assert!(caret.size.width.is_finite() && caret.size.height.is_finite());
}

#[test]
fn a_zero_homogeneous_transform_preserves_finite_local_caret_geometry_before_paint() {
    use incular_core::Matrix4;
    use incular_text::TextAffinity;
    use incular_widgets::{GlobalKey, Transform};

    let key = GlobalKey::new();
    let field = Widget::from(
        EditableText::new(TextEditingController::new())
            .text_direction(incular_widgets::TextDirection::Ltr),
    )
    .with_key(key);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Transform::from_matrix4(Matrix4::ZERO, field)
                .unwrap()
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();

    let id = tree.element_with_key(&key.into()).unwrap();
    let caret = tree
        .editable_local_caret_rect(id, 0, TextAffinity::Downstream)
        .unwrap();
    assert!(caret.origin.x.is_finite() && caret.origin.y.is_finite());
    assert!(caret.size.width.is_finite() && caret.size.height.is_finite());
    let parent = tree.render_id(root).unwrap();
    let child = tree.render_id(id).unwrap();
    let mut transform = Matrix4::IDENTITY;
    assert!(tree.apply_child_paint_transform(parent, child, &mut transform));
    assert_eq!(
        transform,
        Matrix4::ZERO,
        "the zero plane must not become an affine coordinate map"
    );
    assert_ne!(
        tree.hit_test(incular_core::Offset::new(10., 10.)),
        Some(child)
    );
}
