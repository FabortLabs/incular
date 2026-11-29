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
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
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
