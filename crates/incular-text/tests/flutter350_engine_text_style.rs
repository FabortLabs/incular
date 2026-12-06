//! Typed run-style counterparts to Flutter painting/text_style_test.dart.

use incular_config::TextDirection;
use incular_core::{Color, Lerp};
use incular_text::{
    FontFamily, FontWeight, LineHeight, ParagraphStyleOptions, TextAlign, TextHeightBehavior,
    TextLeadingDistribution, TextMetricAdjustment, TextRunStyle, TextScaler, TextStyle,
    TextStyleApply,
};

const GREEN: Color = Color::rgba(0, 255, 0, 255);

#[test]
fn declared_plain_color_is_absent_whenever_foreground_paint_wins() {
    use incular_rendering::Paint;

    let red = Color::from_argb32(0xffff0000);
    let blue = Color::from_argb32(0xff0000ff);
    let red_text = TextStyle::new().color(red);
    let blue_text = TextStyle::new().color(blue);
    let red_paint = TextStyle::new()
        .try_foreground_paint(Paint::new().color(red))
        .unwrap();
    let blue_paint = TextStyle::new()
        .try_foreground_paint(Paint::new().color(blue))
        .unwrap();
    let apply_blue = TextStyleApply {
        color: Some(blue),
        ..Default::default()
    };
    for (style, color, foreground) in [
        (red_text.merge(&blue_text), Some(blue), None),
        (red_paint.merge(&blue_paint), None, Some(blue)),
        (red_paint.merge(&blue_text), None, Some(red)),
        (blue_text.merge(&red_paint), None, Some(red)),
        (red_paint.apply_options(apply_blue.clone()), None, Some(red)),
        (red_text.apply_options(apply_blue), Some(blue), None),
        (
            red_text.lerp(&blue_text, 0.25),
            Some(Color::from_argb32(0xffbf0040)),
            None,
        ),
        (red_text.lerp(&blue_paint, 0.25), None, Some(red)),
        (red_text.lerp(&blue_paint, 0.75), None, Some(blue)),
        (red_paint.lerp(&blue_paint, 0.25), None, Some(red)),
        (red_paint.lerp(&blue_paint, 0.75), None, Some(blue)),
    ] {
        assert_eq!(style.specified_color(), color);
        assert_eq!(style.get_text_style().color, color);
        assert_eq!(style.get_text_style().foreground, foreground);
    }
    assert_eq!(TextStyle::new().specified_color(), None);
    assert_eq!(
        TextStyle::new().color(Color::WHITE).specified_color(),
        Some(Color::WHITE)
    );
}

const GREEN_DESCRIPTION: &str =
    "Color(alpha: 1.0000, red: 0.0000, green: 1.0000, blue: 0.0000, colorSpace: ColorSpace.sRGB)";
const KEYS: &[&str] = &[
    "color",
    "decoration",
    "decorationColor",
    "decorationStyle",
    "decorationThickness",
    "fontWeight",
    "fontStyle",
    "textBaseline",
    "fontFamily",
    "fontFamilyFallback",
    "fontSize",
    "letterSpacing",
    "wordSpacing",
    "height",
    "leadingDistribution",
    "locale",
    "background",
    "foreground",
    "shadows",
    "fontFeatures",
    "fontVariations",
];

fn expect_ordered_engine_fields(style: &TextStyle, explicit: &[(&str, &str)]) {
    let expected: Vec<_> = KEYS
        .iter()
        .map(|key| {
            let value = explicit
                .iter()
                .find_map(|(name, value)| (name == key).then_some(*value));
            format!("{key}: {}", value.unwrap_or("unspecified"))
        })
        .collect();
    assert_eq!(
        style.get_text_style().to_string(),
        format!("TextStyle({})", expected.join(", "))
    );
}

#[test]
fn text_style_control_compares_real_projected_run_and_paragraph_values() {
    let original = TextStyle::new()
        .font_size(10.)
        .font_weight(FontWeight::W800)
        .height(Some(123.));
    let stronger = original
        .clone()
        .color(GREEN)
        .height(Some(100.))
        .leading_distribution(TextLeadingDistribution::Even);
    let grown = original.apply_options(TextStyleApply {
        font_size: TextMetricAdjustment::new(2., -2.),
        font_weight_delta: -4,
        ..Default::default()
    });
    let mixed = original.lerp(&grown, 0.25);
    assert_eq!(
        mixed.get_text_style(),
        TextRunStyle {
            font_size: Some(12.),
            font_weight: Some(FontWeight::W700),
            height: Some(LineHeight::Multiplier(123.)),
            ..Default::default()
        }
    );
    expect_ordered_engine_fields(
        &mixed,
        &[
            ("fontWeight", "FontWeight.w700"),
            ("fontSize", "12.0"),
            ("height", "123.0x"),
        ],
    );

    assert_eq!(
        stronger.get_text_style(),
        TextRunStyle {
            color: Some(GREEN),
            font_size: Some(10.),
            font_weight: Some(FontWeight::W800),
            height: Some(LineHeight::Multiplier(100.)),
            leading_distribution: Some(TextLeadingDistribution::Even),
            ..Default::default()
        }
    );
    expect_ordered_engine_fields(
        &stronger,
        &[
            ("color", GREEN_DESCRIPTION),
            ("fontWeight", "FontWeight.w800"),
            ("fontSize", "10.0"),
            ("height", "100.0x"),
            ("leadingDistribution", "TextLeadingDistribution.even"),
        ],
    );

    let para = stronger.get_paragraph_style(ParagraphStyleOptions {
        text_align: Some(TextAlign::Center),
        ..Default::default()
    });
    assert_eq!(para.text_direction, None::<TextDirection>);
    assert_eq!(para.text_align, Some(TextAlign::Center));
    assert_eq!(para.font_weight, Some(FontWeight::W800));
    assert_eq!(para.font_size, 10.);
    assert_eq!(para.height, Some(LineHeight::Multiplier(100.)));
    assert_eq!(
        para.text_height_behavior,
        Some(TextHeightBehavior {
            leading_distribution: TextLeadingDistribution::Even,
            ..Default::default()
        })
    );
}

#[test]
fn plain_and_packaged_fonts_keep_their_canonical_names_in_the_run() {
    let plain = TextStyle::new().font_family("test");
    assert_eq!(plain.get_text_style().font_family, Some("test"));
    expect_ordered_engine_fields(&plain, &[("fontFamily", "test")]);

    let packaged = TextStyle::new().packaged_font_family("p", "test");
    assert_eq!(
        packaged.get_text_style().font_family,
        Some("packages/p/test")
    );
    expect_ordered_engine_fields(&packaged, &[("fontFamily", "packages/p/test")]);

    let fallback_only = TextStyle::new()
        .fallback_families(["test", "test2"])
        .font_package("p");
    let run = fallback_only.get_text_style();
    assert_eq!(run.font_family, None);
    assert_eq!(
        run.font_family_fallback
            .unwrap()
            .iter()
            .map(FontFamily::name)
            .collect::<Vec<_>>(),
        ["packages/p/test", "packages/p/test2"]
    );
    let copied = fallback_only.clone();
    let applied = fallback_only.apply_options(TextStyleApply::default());
    assert_eq!(fallback_only.get_text_style(), copied.get_text_style());
    assert_eq!(fallback_only.get_text_style(), applied.get_text_style());

    let empty = TextStyle::new().font_package("p");
    assert_eq!(empty.get_text_style().font_family_fallback, None);
    let explicit_empty = TextStyle::new()
        .fallback_families([] as [&str; 0])
        .font_package("p");
    assert_eq!(
        explicit_empty.get_text_style().font_family_fallback,
        Some([].as_slice())
    );
}

#[test]
fn fallback_projection_distinguishes_order_and_explicit_empty_lists() {
    let fallback_names = ["Roboto", "test"];
    let fallback_only = TextStyle::new().fallback_families(fallback_names);
    let with_primary = fallback_only.clone().font_family("foo");
    let absent = TextStyle::new().font_family("foo");
    let empty = absent.clone().fallback_families([] as [&str; 0]);

    for (style, primary) in [(&fallback_only, None), (&with_primary, Some("foo"))] {
        let run = style.get_text_style();
        assert_eq!(run.font_family, primary);
        let fallbacks = run.font_family_fallback.unwrap();
        assert_eq!(
            fallbacks.iter().map(FontFamily::name).collect::<Vec<_>>(),
            fallback_names
        );
        assert!(std::ptr::eq(fallbacks, &*style.fallback_families));
    }
    expect_ordered_engine_fields(
        &with_primary,
        &[
            ("fontFamily", "foo"),
            ("fontFamilyFallback", "[Roboto, test]"),
        ],
    );
    assert_eq!(absent.get_text_style().font_family_fallback, None);
    assert_eq!(
        empty.get_text_style().font_family_fallback,
        Some([].as_slice())
    );
    assert_eq!(empty.get_text_style().font_family, Some("foo"));
    assert_eq!(
        with_primary
            .apply_options(Default::default())
            .get_text_style(),
        with_primary.get_text_style()
    );

    let changed = with_primary.apply_options(TextStyleApply {
        font_family: Some(FontFamily::named("bar")),
        ..Default::default()
    });
    expect_ordered_engine_fields(
        &changed,
        &[
            ("fontFamily", "bar"),
            ("fontFamilyFallback", "[Roboto, test]"),
        ],
    );
    let changed_list = with_primary.apply_options(TextStyleApply {
        font_family_fallback: Some(&[FontFamily::named("Banana")]),
        ..Default::default()
    });
    expect_ordered_engine_fields(
        &changed_list,
        &[("fontFamily", "foo"), ("fontFamilyFallback", "[Banana]")],
    );
}

#[test]
fn background_color_projects_to_a_solid_run_paint_without_a_foreground() {
    let blank = TextStyle::new();
    assert_eq!(blank.background_color, None);
    assert_eq!(blank.to_string(), "TextStyle(<all styles inherited>)");
    assert_eq!(blank.get_text_style(), TextRunStyle::default());

    let green = TextStyle::new().background_color(GREEN);
    assert_eq!(green.background_color, Some(GREEN));
    assert_eq!(
        green.to_string(),
        format!("TextStyle(inherit: true, backgroundColor: {GREEN_DESCRIPTION})")
    );
    assert_eq!(green.get_text_style().background, Some(GREEN));
    assert_eq!(green.get_text_style().foreground, None);
    expect_ordered_engine_fields(
        &green,
        &[("background", &format!("Paint({GREEN_DESCRIPTION})"))],
    );
    assert_eq!(
        green.get_text_style(),
        TextStyle::new().background(GREEN).get_text_style()
    );
}

#[test]
fn run_scaling_changes_only_an_explicit_font_size() {
    let blank = TextStyle::new();
    let scaler = TextScaler::linear(2.);
    assert_eq!(blank.get_scaled_text_style(scaler).font_size, None);
    let source = TextStyle::new()
        .font_size(13.)
        .letter_spacing(2.)
        .height(Some(1.25));
    let scaled = source.get_scaled_text_style(scaler);
    let unscaled = source.get_text_style();
    assert_eq!(scaled.font_size, Some(26.));
    assert_eq!(
        scaled,
        TextRunStyle {
            font_size: Some(26.),
            ..unscaled
        }
    );
}
