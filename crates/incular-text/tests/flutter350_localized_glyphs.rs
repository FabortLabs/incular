use incular_config::{Locale, TextDirection};
use incular_text::{
    StyledTextRun, TextAffinity, TextAlign, TextEngine, TextLayout, TextLayoutOptions, TextPainter,
    TextPainterError, TextRange, TextSpan, TextStyle,
};
use std::sync::Arc;

const FAMILY: &str = "Incular Locale Probe";
const FONT: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/render_localized_fonts_test/LocaleProbe.ttf"
);
const BONE: &str = "骨";

fn engine() -> TextEngine {
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(FAMILY, FONT.to_vec()));
    engine
}

fn style() -> TextStyle {
    TextStyle::default().font_family(FAMILY).font_size(100.)
}

fn shaped(layout: &TextLayout) -> Vec<(u16, i32)> {
    layout
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter())
        .map(|glyph| (glyph.id, glyph.advance.round() as i32))
        .collect()
}

#[test]
fn an_explicit_locale_selects_a_distinct_substitution_and_layout_cache_key() {
    let mut engine = engine();
    let default = style();
    let ja = default.clone().locale("ja");
    let zh = default.clone().locale("zh-CN");
    for (style, expected) in [
        (&default, (1, 60)),
        (&ja, (2, 70)),
        (&zh, (3, 90)),
        (&ja, (2, 70)),
        (&default, (1, 60)),
    ] {
        let layout = engine.layout(BONE, style, None, TextAlign::Start);
        assert_eq!(shaped(&layout), [expected]);
    }
}

#[test]
fn independent_locales_shape_each_range_without_carrying_into_the_neutral_range() {
    let mut engine = engine();
    let text = BONE.repeat(3);
    let bytes = BONE.len();
    let default = style();
    let runs: Vec<_> = [
        default.clone().locale("ja"),
        default.clone().locale("zh-CN"),
        default,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, style)| StyledTextRun {
        text: BONE.into(),
        range: index * bytes..(index + 1) * bytes,
        style,
    })
    .collect();
    let layout = engine.layout_runs_with_options(&text, &runs, TextLayoutOptions::default());
    assert_eq!(shaped(&layout), [(2, 70), (3, 90), (1, 60)]);
}

#[test]
fn direct_painter_locale_invalidates_measurement_without_changing_the_text() {
    let mut engine = engine();
    let span = TextSpan::new(BONE).style(style());
    let mut painter = TextPainter::with_span(span.clone(), TextDirection::Ltr);
    for (value, expected) in [
        (Some("ja"), (2, 70)),
        (Some("zh-CN"), (3, 90)),
        (None, (1, 60)),
    ] {
        let locale = value.map(|value| value.parse::<Locale>().unwrap());
        painter.set_locale(locale.clone());
        assert_eq!(painter.text(), Some(&span));
        assert_eq!(painter.locale(), locale.as_ref());
        assert!(matches!(
            painter.shaped_layout(),
            Err(TextPainterError::NeedsLayout)
        ));
        painter
            .layout_with_engine(&mut engine, 0., f32::INFINITY)
            .unwrap();
        assert!((painter.width().unwrap() - expected.1 as f32).abs() < 0.001);
        assert_eq!(shaped(painter.shaped_layout().unwrap()), [expected]);
        let caret = painter
            .caret_offset(BONE.len(), TextAffinity::Downstream, 0.)
            .unwrap();
        assert!((caret.x - expected.1 as f32).abs() < 0.001);
        let boxes = painter
            .tight_boxes_for_selection(TextRange::new(0, BONE.len()))
            .unwrap();
        assert_eq!(boxes.len(), 1);
        assert!((boxes[0].rect.size.width - expected.1 as f32).abs() < 0.001);

        let layout = Arc::clone(painter.shaped_layout().unwrap());
        painter.set_locale(locale);
        assert!(Arc::ptr_eq(&layout, painter.shaped_layout().unwrap()));
    }
}

#[test]
fn direct_painter_locale_is_a_fallback_not_an_override_of_span_style() {
    let mut engine = engine();
    let span = TextSpan::new("")
        .style(style())
        .child(TextSpan::new(BONE).style(TextStyle::default().locale("ja")))
        .child(TextSpan::new(BONE));
    let mut painter = TextPainter::with_span(span, TextDirection::Ltr);
    painter.set_locale(Some("zh-CN".parse().unwrap()));
    painter
        .layout_with_engine(&mut engine, 0., f32::INFINITY)
        .unwrap();
    assert_eq!(shaped(painter.shaped_layout().unwrap()), [(2, 70), (3, 90)]);
    assert!((painter.width().unwrap() - 160.).abs() < 0.001);
    painter.set_locale(None);
    painter
        .layout_with_engine(&mut engine, 0., f32::INFINITY)
        .unwrap();
    assert_eq!(shaped(painter.shaped_layout().unwrap()), [(2, 70), (1, 60)]);
    assert!((painter.width().unwrap() - 130.).abs() < 0.001);
}
