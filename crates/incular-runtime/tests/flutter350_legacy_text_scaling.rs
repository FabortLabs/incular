//! Concrete run, MediaQuery, and mounted widget cases from Flutter 3.50.0.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::{TextPainter, TextScaler, TextScalerKind, TextSpan, TextStyle};
use incular_widgets::{
    Builder, Directionality, EditableText, MediaQuery, RichText, Text, TextEditingController,
    Widget,
};

#[test]
fn a_legacy_run_style_scales_an_explicit_font_size_only() {
    let style = TextStyle::new().font_size(14.).letter_spacing(3.);
    assert_eq!(style.get_text_style().font_size, Some(14.));
    let scaled = style.get_text_style_with_scale_factor(2.);
    assert_eq!(scaled.font_size, Some(28.));
    assert_eq!(scaled.letter_spacing, Some(3.));
    assert_eq!(style.get_text_style().font_size, Some(14.));
}

#[test]
fn a_text_painter_keeps_linear_factor_and_scaler_in_sync() {
    let mut painter = TextPainter::with_span(TextSpan::new("text"), TextDirection::Ltr)
        .with_text_scale_factor(42.);
    assert_eq!(painter.text_scaler(), TextScaler::linear(42.));

    painter.set_text_scaler(TextScaler::linear(12.));
    assert_eq!(painter.text_scale_factor(), 12.);
    painter.layout(0., f32::INFINITY).unwrap();
    let wider = painter.width().unwrap();

    painter.set_text_scale_factor(10.);
    assert_eq!(painter.text_scaler(), TextScaler::linear(10.));
    assert!(
        painter.width().is_err(),
        "factor changes invalidate old geometry"
    );
    painter.layout(0., f32::INFINITY).unwrap();
    assert!(painter.width().unwrap() < wider);
}

fn verify_media_query(use_legacy: bool) {
    let captures = Rc::new(RefCell::new(Vec::new()));
    let record = captures.clone();
    let scene = Builder::new(move |context| {
        let record = record.clone();
        record.borrow_mut().push((
            MediaQuery::text_scale_factor_of(context),
            MediaQuery::text_scaler_of(context),
        ));
        let inside = Builder::new(move |context| {
            record.borrow_mut().push((
                MediaQuery::text_scale_factor_of(context),
                MediaQuery::text_scaler_of(context),
            ));
            incular_widgets::SizedBox::shrink().into()
        });
        if use_legacy {
            MediaQuery::new(
                RuntimeEnvironment {
                    text_scale: 4.,
                    ..Default::default()
                },
                inside,
            )
            .into()
        } else {
            MediaQuery::with_text_scaler(
                RuntimeEnvironment::default(),
                TextScaler::linear(4.),
                inside,
            )
        }
    });
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let captured = captures.borrow();
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[0].0, 1.);
    assert_eq!(captured[0].1.kind(), TextScalerKind::System);
    assert_eq!(captured[0].1.factor(), 1.);
    assert_eq!(captured[1].0, 4.);
    assert_eq!(captured[1].1.kind(), TextScalerKind::Linear);
    assert_eq!(captured[1].1.scale(10.), 40.);
}

#[test]
fn a_legacy_media_scope_exposes_the_same_linear_policy_to_migrated_readers() {
    verify_media_query(true);
}

#[test]
fn a_modern_media_scope_exposes_its_factor_to_legacy_readers() {
    verify_media_query(false);
}

fn painted_size(child: impl Into<Widget>) -> Vec<f32> {
    let scene = Directionality::new(
        TextDirection::Ltr,
        MediaQuery::new(RuntimeEnvironment::default(), child),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let (paint, _) = runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    paint
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { run, .. } => Some(run.font_size),
            _ => None,
        })
        .collect()
}

#[test]
fn rich_text_legacy_scaling_reaches_the_shaped_glyph_run() {
    let span = TextSpan::new("text").style(TextStyle::new().font_size(10.));
    let rich = RichText::new(span).text_scale_factor(2.);
    assert_eq!(rich.text_scaler, TextScaler::linear(2.));
    assert_eq!(painted_size(rich), [20.]);
}

#[test]
fn text_legacy_scaling_reaches_the_shaped_glyph_run() {
    let text = Text::new("text")
        .style(TextStyle::new().font_size(10.))
        .text_scale_factor(2.);
    assert_eq!(painted_size(text), [20.]);
}

#[test]
fn editable_legacy_scaling_overrides_the_scope_in_the_rendered_document() {
    let editor = EditableText::new(TextEditingController::with_text("test"))
        .text_direction(TextDirection::Rtl)
        .style(TextStyle::new().font_size(10.))
        .text_scale_factor(2.);
    assert_eq!(painted_size(editor), [20.]);
}

fn read_media(build: impl FnOnce(Builder) -> Widget) -> (RuntimeEnvironment, f32, TextScaler) {
    let captured = Rc::new(RefCell::new(None));
    let record = captured.clone();
    let child = Builder::new(move |context| {
        record.borrow_mut().replace((
            MediaQuery::of(context),
            MediaQuery::text_scale_factor_of(context),
            MediaQuery::text_scaler_of(context),
        ));
        incular_widgets::SizedBox::shrink().into()
    });
    let mut runtime = Runtime::new(build(child)).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();

    captured.borrow_mut().take().unwrap()
}

#[test]
fn copying_media_data_can_replace_the_factor_or_explicit_scaler() {
    let original = RuntimeEnvironment {
        text_scale: 2.,
        scale_factor: 3.,
        brightness: incular_config::Brightness::Dark,
        ..Default::default()
    };
    let (media, legacy, scaler) = read_media(|child| {
        MediaQuery::new(
            RuntimeEnvironment {
                text_scale: 42.,
                ..original.clone()
            },
            child,
        )
        .into()
    });
    assert_eq!((legacy, scaler), (42., TextScaler::linear(42.)));
    assert_eq!(media.brightness, original.brightness);
    assert_eq!(media.scale_factor, original.scale_factor);

    let (media, legacy, scaler) = read_media(|child| {
        MediaQuery::with_text_scaler(original.clone(), TextScaler::no_scaling(), child)
    });
    assert_eq!((legacy, scaler), (1., TextScaler::no_scaling()));
    assert_eq!(media.brightness, original.brightness);
    assert_eq!(media.scale_factor, original.scale_factor);
    assert_eq!(original.text_scale, 2.);
}

#[test]
fn an_explicit_scope_replaces_the_previous_scalar_snapshot_without_rejecting_it() {
    let original = RuntimeEnvironment {
        text_scale: 2.,
        ..Default::default()
    };
    for factor in [2., 4.] {
        let (media, legacy, scaler) = read_media(|child| {
            MediaQuery::with_text_scaler(original.clone(), TextScaler::linear(factor), child)
        });
        assert_eq!(media.text_scale, factor);
        assert_eq!((legacy, scaler), (factor, TextScaler::linear(factor)));
    }
    assert_eq!(original.text_scale, 2.);
}

#[test]
fn paragraph_and_editable_relayout_at_one_three_and_four_without_recreating_render_objects() {
    use incular_core::Color;
    use incular_text::TextSelection;
    use incular_widgets::FocusNode;
    const CURSOR: Color = Color::rgba(144, 21, 39, 255);

    for editable in [false, true] {
        let controller = TextEditingController::with_text("test");
        controller.set_selection(TextSelection::collapsed(3));
        let focus = FocusNode::new();
        let key = incular_widgets::internal::Key::from("scaled render object");
        let scene = |factor, legacy| {
            let style = TextStyle::new().font_size(10.).line_height_multiplier(1.);
            let widget = if editable {
                let input = EditableText::new(controller.clone())
                    .text_direction(TextDirection::Ltr)
                    .style(style)
                    .autofocus(true)
                    .focus_node(focus.clone())
                    .cursor_color(CURSOR);
                if legacy {
                    Widget::from(input.text_scale_factor(factor))
                } else {
                    Widget::from(input.text_scaler(TextScaler::linear(factor)))
                }
            } else {
                let paragraph = Text::new("test")
                    .text_direction(TextDirection::Ltr)
                    .style(style);
                if legacy {
                    Widget::from(paragraph.text_scale_factor(factor))
                } else {
                    Widget::from(paragraph.text_scaler(TextScaler::linear(factor)))
                }
            };
            Directionality::new(TextDirection::Ltr, widget.with_key(key.clone())).into()
        };
        let constraints = Constraints::tight(Size::new(800., 600.));
        let mut runtime = Runtime::new(scene(1., false)).unwrap();
        let mut identity = None;
        let mut caret_heights = Vec::new();
        for (factor, legacy) in [(1., false), (3., true), (4., false)] {
            if factor != 1. {
                runtime
                    .schedule_update(runtime.tree().root().unwrap(), scene(factor, legacy))
                    .unwrap();
            }
            let (paint, _) = runtime.run_frame(constraints).unwrap();
            let glyphs: Vec<_> = paint
                .expanded()
                .commands()
                .iter()
                .filter_map(|command| {
                    if let PaintCommand::GlyphRun { run, .. } = command {
                        Some(run.font_size)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(glyphs, [factor * 10.]);
            let element = runtime.tree().element_with_key(&key).unwrap();
            let render = runtime.tree().render_id(element).unwrap();
            if let Some(old) = identity {
                assert_eq!((element, render), old);
            }
            identity = Some((element, render));
            if editable {
                assert_eq!(controller.selection(), TextSelection::collapsed(3));
                let caret = paint
                    .expanded()
                    .commands()
                    .iter()
                    .find_map(|command| match command {
                        PaintCommand::Rect {
                            rect,
                            color: CURSOR,
                        } => Some(rect.size.height),
                        _ => None,
                    })
                    .expect("the focused caret must survive a scaling change");
                caret_heights.push(caret);
            }
        }
        if editable {
            assert!(
                caret_heights
                    .windows(2)
                    .all(|heights| heights[0] < heights[1])
            );
        }
    }
}
