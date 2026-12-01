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
