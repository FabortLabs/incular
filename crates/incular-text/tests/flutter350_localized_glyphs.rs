use incular_text::{
    StyledTextRun, TextAlign, TextEngine, TextLayout, TextLayoutOptions, TextStyle,
};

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
