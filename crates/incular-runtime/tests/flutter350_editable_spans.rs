//! RenderEditable's literal TextSpan hits, before and after viewport scroll.

use incular_config::{Constraints, TextDirection};
use incular_core::Offset;
use incular_runtime::Runtime;
use incular_text::{TextAlign, TextEditingController, TextSpan, TextStyle};
use incular_widgets::EditableText;

fn ahem() -> TextStyle {
    const FAMILY: &str = "Pinned editable spans Ahem";
    let path = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-runtime"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    TextStyle::new()
        .font_family(FAMILY)
        .font_size(10.)
        .height(Some(1.))
}

fn runtime(span: TextSpan, width: f32, scroll: f32, max_lines: Option<usize>) -> Runtime {
    runtime_aligned(span, width, scroll, max_lines, TextAlign::Start)
}

fn runtime_aligned(
    span: TextSpan,
    width: f32,
    scroll: f32,
    max_lines: Option<usize>,
    align: TextAlign,
) -> Runtime {
    let value = TextEditingController::with_text(span.plain_text());
    let editor = EditableText::new(value)
        .text_direction(TextDirection::Ltr)
        .style(ahem())
        .text_align(align)
        .max_lines(max_lines)
        .fixed_scroll_offset(scroll)
        .literal_text_spans(span);
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime
        .run_frame(Constraints::new(width, width, 0., 500.))
        .unwrap();
    runtime
}

fn at(runtime: &Runtime, x: f32, y: f32) -> (bool, Vec<String>) {
    let route = runtime.tree().pointer_hit_test(Offset::new(x, y));
    (
        route.target().is_some(),
        route
            .text_span_targets()
            .map(|span| span.text.clone())
            .collect(),
    )
}

#[test]
fn editable_reads_literal_text_before_and_after_layout() {
    let controller = TextEditingController::new();
    let editor = || EditableText::new(controller.clone()).text_direction(TextDirection::Ltr);
    let mut runtime = Runtime::new(editor().into()).unwrap();
    let element = runtime.tree().root().unwrap();
    let plain = |runtime: &Runtime| runtime.tree().text_field_plain_text(element).unwrap();
    assert_eq!(plain(&runtime), "");
    controller.set_text("123");
    assert_eq!(plain(&runtime), "123");

    let spans = TextSpan::new("")
        .child(TextSpan::new("abc").style(TextStyle::new().font_size(12.)))
        .child(TextSpan::new("def").style(TextStyle::new().font_size(10.)));
    controller.set_text("abcdef");
    runtime
        .schedule_update(element, editor().literal_text_spans(spans).into())
        .unwrap();
    assert_eq!(plain(&runtime), "abcdef");
    runtime
        .run_frame(Constraints::new(200., 200., 0., 500.))
        .unwrap();
    assert_eq!(plain(&runtime), "abcdef");
}

#[test]
fn a_large_letter_spacing_gap_belongs_to_the_literal_span_on_its_line() {
    let span = TextSpan::new("")
        .child(TextSpan::new("AAAAAAAAAA"))
        .child(TextSpan::new("BC").style(TextStyle::new().letter_spacing(26.)));
    let runtime = runtime(span, 103., 0., None);
    for (x, y, span) in [
        (5., 5., "AAAAAAAAAA"),
        (95., 5., "AAAAAAAAAA"),
        (18., 15., "BC"),
        (31., 15., "BC"),
        (54., 15., "BC"),
    ] {
        assert_eq!(
            at(&runtime, x, y),
            (true, vec![span.to_owned()]),
            "({x},{y})"
        );
    }
    assert_eq!(at(&runtime, 100., 15.), (true, vec![]));
    assert_eq!(at(&runtime, 200., 5.), (false, vec![]));
    assert_eq!(at(&runtime, 9999., 9999.), (false, vec![]));
}

#[test]
fn unscrolled_and_horizontally_scrolled_literals_use_the_painted_glyphs() {
    let span = TextSpan::new("")
        .child(TextSpan::new("A"))
        .child(TextSpan::new("B"));
    let still = runtime(span.clone(), 500., 0., Some(1));
    assert_eq!(at(&still, 0., 0.), (true, vec!["A".into()]));
    assert_eq!(at(&still, 15., 0.), (true, vec!["B".into()]));
    let shifted = runtime(span, 500., 5., Some(1));
    assert_eq!(at(&shifted, 6., 0.), (true, vec!["B".into()]));
}

#[test]
fn vertical_scroll_projects_the_second_line_back_into_the_editable() {
    let span = TextSpan::new("")
        .child(TextSpan::new("A"))
        .child(TextSpan::new("B\n"))
        .child(TextSpan::new("C"));
    let runtime = runtime(span, 500., 5., None);
    assert_eq!(at(&runtime, 0., 0.), (true, vec!["A".into()]));
    assert_eq!(at(&runtime, 15., 0.), (true, vec!["B\n".into()]));
    assert_eq!(at(&runtime, 0., 6.), (true, vec!["C".into()]));
}

#[test]
fn changing_committed_text_does_not_leave_old_spans_hittable() {
    let controller = TextEditingController::with_text("AB");
    let field = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .style(ahem())
        .literal_text_spans(
            TextSpan::new("")
                .child(TextSpan::new("A"))
                .child(TextSpan::new("B")),
        );
    let mut runtime = Runtime::new(field.into()).unwrap();
    let viewport = Constraints::new(100., 100., 0., 500.);
    runtime.run_frame(viewport).unwrap();
    assert_eq!(at(&runtime, 15., 1.), (true, vec!["B".into()]));
    controller.set_text("CD");
    runtime.run_frame(viewport).unwrap();
    assert_eq!(at(&runtime, 15., 1.), (true, vec![]));
}

#[test]
fn justified_space_belongs_to_its_literal_span_and_not_the_next_glyph() {
    let span = TextSpan::new("")
        .child(TextSpan::new("A "))
        .child(TextSpan::new("B\u{200b}"))
        .child(TextSpan::new("CCCCCCCCCC"));
    let runtime = runtime_aligned(span, 103., 0., None, TextAlign::Justify);
    assert_eq!(at(&runtime, 5., 5.), (true, vec!["A ".into()]));
    assert_eq!(at(&runtime, 50., 5.), (true, vec!["A ".into()]));
    assert_eq!(at(&runtime, 95., 5.), (true, vec!["B\u{200b}".into()]));
}

#[test]
fn editable_literal_span_dispatches_its_actual_tap_callback() {
    use incular_core::{InputEvent, PointerPhase};
    use incular_text::{TextSpanGesture, TextSpanGestureKind};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let count = Arc::new(AtomicUsize::new(0));
    let signal = count.clone();
    let tap = TextSpanGesture::new(TextSpanGestureKind::Tap, move || {
        signal.fetch_add(1, Ordering::Relaxed);
    });
    let span = TextSpan::new("")
        .child(TextSpan::new("A"))
        .child(TextSpan::new("B").recognizer(tap));
    let editor = EditableText::new(TextEditingController::with_text("AB"))
        .text_direction(TextDirection::Ltr)
        .style(ahem())
        .read_only(true)
        .literal_text_spans(span);
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime
        .run_frame(Constraints::new(100., 100., 0., 500.))
        .unwrap();
    for (x, expected) in [(5., 0), (15., 1)] {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(x, 5.),
            });
        }
        assert_eq!(count.load(Ordering::Relaxed), expected);
    }
}

fn with_inline(text: &str, count: usize, scroll: f32, nested: bool) -> Runtime {
    use incular_text::WidgetSpan;
    use incular_widgets::{Text, Widget};

    let mut span = TextSpan::new(text);
    let mut inner = TextSpan::new("");
    let mut children = Vec::new();
    let inline_style = ahem().font_size(14.);
    for (index, letter) in ['a', 'b', 'c'].into_iter().take(count).enumerate() {
        let id = index as u64 + 1;
        if nested && index > 0 {
            inner = inner.child(WidgetSpan::new(id));
        } else {
            span = span.child(WidgetSpan::new(id));
        }
        let widget = Widget::from(
            Text::rich(TextSpan::new(letter.to_string()))
                .text_direction(TextDirection::Ltr)
                .style(inline_style.clone()),
        )
        .with_key(id);
        children.push((id, widget));
    }
    if nested && count > 1 {
        span = span.child(inner);
    }
    let editable = EditableText::new(TextEditingController::with_text(span.plain_text()))
        .text_direction(TextDirection::Ltr)
        .style(ahem())
        .max_lines(None)
        .fixed_scroll_offset(scroll)
        .inline_text_spans(span, children);
    let mut runtime = Runtime::new(editable.into()).unwrap();
    runtime
        .run_frame(Constraints::new(0., 500., 0., 500.))
        .unwrap();
    runtime
}

#[test]
fn composing_bounds_cover_the_box_of_each_inline_widget() {
    use incular_core::{Rect, Size};
    use incular_text::TextRange;

    for (count, scroll) in [(1, 0.), (3, 0.), (1, 100.)] {
        let runtime = with_inline("test", count, scroll, false);
        let editor = runtime.tree().root().unwrap();
        let composing = runtime
            .tree()
            .editable_composing_rect(editor, TextRange::new(4, 4 + count * '\u{fffc}'.len_utf8()));
        assert_eq!(
            composing,
            Some(Rect::from_origin_size(
                Offset::new(40., -scroll),
                Size::new(14. * count as f32, 14.)
            )),
            "{count} inline widgets after viewport scroll {scroll}"
        );
    }
}

#[test]
fn widget_span_hit_paths_follow_both_retained_children_and_the_editor_scroll_transform() {
    use incular_core::{Rect, Size};

    for (text, offset) in [("test", 0.), ("\n\n\n\n\n\n\n\n\n\ntest", 100.)] {
        let runtime = with_inline(text, 3, offset, true);
        let tree = runtime.tree();
        let (x, y) = if offset == 0. { (1., 5.) } else { (0., 4.) };
        assert_eq!(at(&runtime, x, y), (true, vec![text.to_owned()]));
        assert_eq!(at(&runtime, 15., y), (true, vec![text.to_owned()]));
        for (index, (letter, x, y)) in [('a', 41., 0.), ('b', 55., 0.), ('c', 69., 5.)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                at(&runtime, x, y),
                (true, vec![letter.to_string()]),
                "{letter} at {offset}"
            );
            let child = tree.element_with_key(&(index as u64 + 1).into()).unwrap();
            assert_eq!(
                tree.element_bounds(child),
                Some(Rect::from_origin_size(
                    Offset::new(40. + 14. * index as f32, 0.),
                    Size::new(14., 14.)
                )),
            );
        }
        assert_eq!(at(&runtime, 5., 15.), (offset != 0., vec![]));
    }
}

#[test]
fn editable_inline_paint_tracks_fixed_scroll_without_relayout_and_hides_stale_content() {
    use incular_core::{Color, Rect, Size};
    use incular_rendering::PaintCommand;
    use incular_text::WidgetSpan;
    use incular_widgets::Widget;

    const BLUE: Color = Color::rgba(7, 29, 181, 255);
    let span = TextSpan::new("AB").child(WidgetSpan::new(1));
    let controller = TextEditingController::with_text(span.plain_text());
    let style = ahem();
    let scene = |scroll| -> Widget {
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .style(style.clone())
            .max_lines(None)
            .fixed_scroll_offset(scroll)
            .inline_text_spans(span.clone(), [(1, Widget::box_(Size::new(14., 14.), BLUE))])
            .into()
    };
    let mut runtime = Runtime::new(scene(0.)).unwrap();
    let viewport = Constraints::new(100., 100., 0., 500.);
    let find_blue = |display: &incular_rendering::DisplayList| {
        use incular_core::Transform;
        let mut transforms = vec![Transform::IDENTITY];
        for command in display.expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform } => {
                    transforms.push(transforms.last().unwrap().then(*transform));
                }
                PaintCommand::PopTransform => {
                    transforms.pop();
                }
                PaintCommand::Rect { rect, color } if *color == BLUE => {
                    return Some(transforms.last().unwrap().transform_rect_bbox(*rect));
                }
                _ => {}
            }
        }
        None
    };
    let (original, _) = runtime.run_frame(viewport).unwrap();
    assert_eq!(
        find_blue(&original),
        Some(Rect::from_origin_size(
            Offset::new(20., 0.),
            Size::new(14., 14.)
        ))
    );

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(3.)).unwrap();
    let (shifted, stats) = runtime.run_frame(viewport).unwrap();
    assert_eq!(stats.laid_out_render_objects, 0);
    assert_eq!(
        find_blue(&shifted),
        Some(Rect::from_origin_size(
            Offset::new(20., -3.),
            Size::new(14., 14.)
        ))
    );
    assert!(
        shifted
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushClip { .. }))
    );

    controller.set_text("AB");
    let (changed, _) = runtime.run_frame(viewport).unwrap();
    assert_eq!(find_blue(&changed), None);
}

#[test]
fn widget_spans_wrap_with_exact_nested_and_alternating_composing_boxes() {
    use incular_core::{Rect, Size};
    use incular_text::{TextRange, WidgetSpan, byte_offset_at_utf16_boundary};
    use incular_widgets::{Text, Widget};

    for (nested, alternating) in [(false, false), (true, false), (false, true)] {
        let mut span = TextSpan::new("test").child(WidgetSpan::new(1));
        if nested {
            span = span.child(
                TextSpan::new("")
                    .child(WidgetSpan::new(2))
                    .child(WidgetSpan::new(3)),
            );
        } else {
            span = span.child(WidgetSpan::new(2)).child(WidgetSpan::new(3));
        }
        let count = if alternating {
            span = span.child(TextSpan::new("HI")).child(WidgetSpan::new(4));
            4
        } else {
            3
        };
        let children: Vec<_> = (1..=count)
            .map(|id| {
                let label = ['a', 'b', 'c', 'd'][id as usize - 1];
                let child = Text::new(label.to_string())
                    .text_direction(TextDirection::Ltr)
                    .style(ahem().font_size(14.));
                (id, Widget::from(child))
            })
            .collect();
        let text = span.plain_text();
        let editor = EditableText::new(TextEditingController::with_text(&text))
            .text_direction(TextDirection::Ltr)
            .style(ahem())
            .min_lines(Some(2))
            .max_lines(Some(2))
            .inline_text_spans(span, children);
        let mut runtime = Runtime::new(editor.into()).unwrap();
        runtime
            .run_frame(Constraints::new(0., 75., 0., 500.))
            .unwrap();
        let root = runtime.tree().root().unwrap();
        let range = |start, end| {
            TextRange::new(
                byte_offset_at_utf16_boundary(&text, start),
                byte_offset_at_utf16_boundary(&text, end),
            )
        };
        let rect = |x, y, w, h| Some(Rect::from_origin_size(Offset::new(x, y), Size::new(w, h)));
        let bounds = |start, end| {
            runtime
                .tree()
                .editable_composing_rect(root, range(start, end))
        };
        if nested {
            assert_eq!(bounds(4, 5), rect(40., 0., 14., 14.));
            assert_eq!(bounds(5, 6), rect(54., 0., 14., 14.));
            assert_eq!(bounds(7, 8), None);
        } else {
            assert_eq!(bounds(4, 6), rect(40., 0., 28., 14.));
        }
        assert_eq!(bounds(6, 7), rect(0., 14., 14., 14.));
        if alternating {
            assert_eq!(bounds(7, 8), rect(14., 14., 10., 14.));
            assert_eq!(bounds(8, 9), rect(24., 14., 10., 14.));
            assert_eq!(bounds(9, 10), rect(34., 14., 14., 14.));
        }
    }
}

#[test]
fn editable_inline_intrinsics_scale_the_placeholder_not_the_child_layout() {
    use incular_text::{TextScaler, WidgetSpan};
    use incular_widgets::{Text, Widget};

    for (scale, min, max, height, painted_width) in
        [(1., 42., 139., 20., 98.), (2., 84., 277., 40., 196.)]
    {
        let span = TextSpan::new("test").child(WidgetSpan::new(1));
        let text = span.plain_text();
        let style = ahem();
        let child = Text::new("one two")
            .text_direction(TextDirection::Ltr)
            .style(style.clone().font_size(14.));
        let child = Widget::from(child).with_key("inline-words");
        let editor = EditableText::new(TextEditingController::with_text(text))
            .text_direction(TextDirection::Ltr)
            .style(style)
            .cursor_width(0.)
            .text_scaler(TextScaler::linear(scale))
            .min_lines(Some(2))
            .max_lines(Some(2))
            .inline_text_spans(span, [(1, child)]);
        let mut runtime = Runtime::new(editor.into()).unwrap();
        let root = runtime.tree().root().unwrap();
        let before = runtime.tree().diagnostics().layouts;
        let widths = runtime.tree_mut().editable_intrinsic_widths(root).unwrap();
        assert_eq!((widths.min, widths.max), (min, max));
        assert_eq!(
            runtime.tree_mut().editable_intrinsic_height(root, 1000.),
            Some(height)
        );
        assert_eq!(runtime.tree().diagnostics().layouts, before);

        runtime
            .run_frame(Constraints::new(0., 1000., 0., 1000.))
            .unwrap();
        assert_eq!(
            runtime.tree_mut().editable_max_intrinsic_width(root),
            Some(max)
        );
        let child = runtime
            .tree()
            .element_with_key(&"inline-words".into())
            .unwrap();
        let render = runtime.tree().render_id(child).unwrap();
        assert_eq!(runtime.tree().render_size(render).unwrap().width, 98.);
        assert_eq!(
            runtime.tree().element_bounds(child).unwrap().size.width,
            painted_width
        );
    }
}

#[test]
fn read_only_literal_span_accessibility_uses_its_label_bounds_and_own_callback() {
    use incular_config::TargetPlatform;
    use incular_core::{Rect, Size};
    use incular_semantics::{SemanticAction, SemanticActionKind, SemanticRole, StringAttribute};
    use incular_text::{TextRange, TextSpanGesture, TextSpanGestureKind};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };

    let controller = TextEditingController::with_text("AB");
    let taps = Arc::new(AtomicUsize::new(0));
    let recognizer = TextSpanGesture::new(TextSpanGestureKind::Tap, {
        let taps = taps.clone();
        move || {
            taps.fetch_add(1, Relaxed);
        }
    });
    let scene = |alias: &str, obscure: bool| {
        let spans = TextSpan::new("A").child(
            TextSpan::new("B")
                .semantics_label(alias)
                .spell_out(true)
                .recognizer(recognizer.clone()),
        );
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .read_only(true)
            .obscure_text(obscure)
            .style(ahem())
            .literal_text_spans(spans)
            .into()
    };
    let view = Constraints::new(100., 100., 0., 100.);
    let mut runtime = Runtime::new(scene("Open help", false)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    runtime.set_text_target_platform(TargetPlatform::Linux);
    runtime.run_frame(view).unwrap();
    let editor = runtime.tree().root().unwrap();
    let parent = runtime.tree().semantic_node_for_element(editor).unwrap();
    let graph = runtime.tree().semantics();
    let parent_node = graph.node(parent).unwrap();
    assert_eq!(parent_node.value, None);
    let [plain, action] = parent_node.children.as_slice() else {
        panic!("expected the separately announced A and B fragments");
    };
    let (plain, action) = (*plain, *action);
    assert_eq!(graph.node(plain).unwrap().label.as_deref(), Some("A"));
    let node = graph.node(action).unwrap();
    assert_eq!(node.label.as_deref(), Some("Open help"));
    assert_eq!(node.role, SemanticRole::Link);
    assert_eq!(node.actions, [SemanticActionKind::Activate]);
    assert_eq!(
        node.state.text_attributes.as_ref().unwrap().label,
        [StringAttribute::spell_out(0..9)]
    );
    let render = runtime.tree().render_id(editor).unwrap();
    let layout = runtime.tree().text_layout(render).unwrap();
    let [box_] = layout
        .tight_selection_boxes(TextRange::new(1, 2))
        .try_into()
        .unwrap();
    let rect = box_.rect;
    let left = rect.origin.x.floor() - 4.;
    let top = rect.origin.y.floor() - 4.;
    let right = (rect.origin.x + rect.size.width).ceil() + 4.;
    let bottom = (rect.origin.y + rect.size.height).ceil() + 4.;
    assert_eq!(
        node.bounds,
        Rect::from_origin_size(
            Offset::new(left, top),
            Size::new(right - left, bottom - top)
        ),
    );
    assert!(!runtime.dispatch_semantic_action(plain, SemanticAction::Activate));
    assert!(runtime.dispatch_semantic_action(action, SemanticAction::Activate));
    assert_eq!(taps.load(Relaxed), 1);
    assert_eq!(controller.text(), "AB");

    runtime
        .tree_mut()
        .update(editor, scene("Help page", false))
        .unwrap();
    runtime.run_frame(view).unwrap();
    let graph = runtime.tree().semantics();
    assert_eq!(graph.node(parent).unwrap().children, [plain, action]);
    assert_eq!(
        graph.node(action).unwrap().label.as_deref(),
        Some("Help page")
    );

    // macOS cannot expose selectable text across multiple accessibility
    // nodes. The same editor then exposes one attributed value instead.
    runtime.set_text_target_platform(TargetPlatform::MacOs);
    runtime.run_frame(view).unwrap();
    let graph = runtime.tree().semantics();
    let node = graph.node(parent).unwrap();
    assert_eq!(node.role, SemanticRole::TextField);
    assert_eq!(node.value.as_deref(), Some("AHelp page"));
    assert!(node.children.is_empty());
    assert_eq!(
        node.state.text_attributes.as_ref().unwrap().value,
        [StringAttribute::spell_out(1..10)]
    );
    assert!(graph.node(action).is_none());
    assert!(!runtime.dispatch_semantic_action(action, SemanticAction::Activate));
    assert_eq!(taps.load(Relaxed), 1);

    // An obscuring update must publish only the mask, even with the old
    // committed spans still present and matching the controller.
    runtime.set_text_target_platform(TargetPlatform::Linux);
    runtime
        .tree_mut()
        .update(editor, scene("Help page", true))
        .unwrap();
    runtime.run_frame(view).unwrap();
    let graph = runtime.tree().semantics();
    let node = graph.node(parent).unwrap();
    assert_eq!(node.role, SemanticRole::TextField);
    assert_eq!(node.value.as_deref(), Some("••"));
    assert!(node.children.is_empty());
    assert!(node.state.text_attributes.is_none());
    assert_eq!(controller.text(), "AB");
}
