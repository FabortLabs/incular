//! Flutter 3.50.0 text style merge and interpolation behavior.

use incular_core::{Color, Lerp, Offset};
use incular_text::{FontFamily, TextShadow, TextStyle};

#[test]
fn text_style_lerp_interpolates_each_shadow_component() {
    let shadow = |distance, gray| {
        TextShadow::new(
            Color::rgba(gray, gray, gray, 255),
            Offset::new(distance, distance),
            distance,
        )
    };
    let a = TextStyle::new().shadows([shadow(1.0, 0), shadow(2.0, 0x11)]);
    let b = TextStyle::new().shadows([shadow(3.0, 0x22), shadow(4.0, 0x33)]);
    let mid = a.lerp(&b, 0.5);
    assert_eq!(mid.shadows.len(), 2);
    assert_eq!(
        mid.shadows.as_ref(),
        &[shadow(2.0, 0x11), shadow(3.0, 0x22)]
    );
}

#[test]
#[cfg(debug_assertions)]
fn text_style_rejects_nan_height_in_debug() {
    use incular_text::{LineHeight, ParagraphStyleOptions};
    use std::panic::{UnwindSafe, catch_unwind};

    fn rejects_nan(f: impl FnOnce() + UnwindSafe) {
        let error = catch_unwind(f).expect_err("must reject a NaN height");
        let message = error
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| error.downcast_ref::<String>().map(String::as_str))
            .expect("a meaningful diagnostic");
        assert!(
            message.contains("TextStyle.height must not be NaN."),
            "{message}"
        );
    }

    let inherited = TextStyle::new().height(Some(1.2));
    assert_eq!(
        inherited.get_paragraph_style(Default::default()).height,
        Some(LineHeight::Multiplier(1.2)),
    );
    rejects_nan(|| {
        let _ = TextStyle::new().height(Some(f32::NAN));
    });
    for invalid in [
        LineHeight::Multiplier(f32::NAN),
        LineHeight::Absolute(f32::NAN),
    ] {
        rejects_nan(move || {
            let _ = TextStyle::new().get_paragraph_style(ParagraphStyleOptions {
                height: Some(invalid),
                ..Default::default()
            });
        });
    }

    let override_height = Some(LineHeight::Multiplier(1.8));
    assert_eq!(
        inherited
            .get_paragraph_style(ParagraphStyleOptions {
                height: override_height,
                ..Default::default()
            })
            .height,
        override_height,
    );
}

#[test]
fn explicitly_zero_letter_spacing_overrides_inherited_spacing() {
    let inherited = TextStyle::new().letter_spacing(4.0);
    assert_eq!(inherited.merge(&TextStyle::new()).letter_spacing, 4.0);
    assert_eq!(
        inherited
            .merge(&TextStyle::new().letter_spacing(0.0))
            .letter_spacing,
        0.0
    );
}

#[test]
fn explicitly_empty_fallback_families_clear_inherited_fallbacks() {
    let inherited = TextStyle::new().fallback_families(["Fallback"]);
    assert_eq!(
        inherited
            .merge(&TextStyle::new())
            .fallback_families
            .as_ref(),
        &[FontFamily::named("Fallback")]
    );
    assert!(
        inherited
            .merge(&TextStyle::new().fallback_families([] as [&str; 0]))
            .fallback_families
            .is_empty()
    );
}

#[test]
fn unpaired_text_shadows_scale_geometry_but_not_their_color() {
    let color = Color::rgba(10, 20, 30, 128);
    let only = TextShadow::new(color, Offset::new(-8., 12.), 4.);
    let a = TextStyle::new().shadow(only);
    let b = TextStyle::new();
    assert_eq!(
        a.lerp(&b, 0.25).shadows.as_ref(),
        &[TextShadow::new(color, Offset::new(-6., 9.), 3.)],
    );
    assert_eq!(
        b.lerp(&a, 0.25).shadows.as_ref(),
        &[TextShadow::new(color, Offset::new(-2., 3.), 1.)],
    );
    assert_eq!(
        a.lerp(&b, 1.).shadows.as_ref(),
        &[TextShadow::new(color, Offset::ZERO, 0.)],
    );
    assert!(std::sync::Arc::ptr_eq(
        &a.shadows,
        &a.lerp(&a, 0.125).shadows
    ));
}

#[test]
fn paragraph_defaults_resolve_the_requested_direction_and_fourteen_logical_pixels() {
    use incular_config::TextDirection::{Ltr, Rtl};
    use incular_text::ParagraphStyleOptions;

    for direction in [Ltr, Rtl] {
        let paragraph = TextStyle::new().get_paragraph_style(ParagraphStyleOptions {
            text_direction: Some(direction),
            ..Default::default()
        });
        assert_eq!(paragraph.text_direction, Some(direction));
        assert_eq!(paragraph.font_size, 14.);
        assert_eq!(paragraph.font_weight, None);
        assert_eq!(paragraph.font_style, None);
        assert_eq!(paragraph.font_family, None);
        assert_eq!(paragraph.height, None);
    }
}

#[test]
fn scaled_paragraph_equates_to_an_explicit_font_and_strut_size() {
    use incular_config::TextDirection;
    use incular_text::{
        ParagraphStyleOptions, StrutStyle, TextEngine, TextPainter, TextScaler, TextSpan,
    };

    let scale = TextScaler::linear(2.5);
    let scaled = TextStyle::new().font_size(10.);
    let explicit = TextStyle::new().font_size(25.);
    let options = ParagraphStyleOptions {
        text_scaler: scale,
        ..Default::default()
    };
    assert_eq!(
        scaled.get_paragraph_style(options),
        explicit.get_paragraph_style(Default::default())
    );

    let strut = |font_size| {
        let mut style = StrutStyle::new();
        style.font_size = Some(font_size);
        style.force_strut_height = Some(true);
        style
    };
    let options = |text_scaler, font_size| ParagraphStyleOptions {
        text_direction: Some(TextDirection::Ltr),
        text_scaler,
        strut_style: Some(strut(font_size)),
        ..Default::default()
    };
    assert_eq!(
        scaled.get_paragraph_style(options(scale, 12.)),
        explicit.get_paragraph_style(options(TextScaler::default(), 30.))
    );

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        eprintln!("Pinned Ahem is unavailable; only style values were compared");
        return;
    };
    let mut engine = TextEngine::new();
    assert!(engine.register_font_bytes_as("Paragraph Style Ahem", std::fs::read(font).unwrap()));
    let model = |size: f32, scaler, strut_size| {
        let style = TextStyle::new()
            .font_family("Paragraph Style Ahem")
            .font_size(size);
        let mut painter =
            TextPainter::with_span(TextSpan::new("AAA\nAAAA").style(style), TextDirection::Ltr);
        painter.set_text_scaler(scaler);
        painter.set_strut_style(Some(strut(strut_size).font_family("Paragraph Style Ahem")));
        painter
    };
    let mut scaled = model(10., scale, 12.);
    let mut explicit = model(25., TextScaler::default(), 30.);
    for painter in [&mut scaled, &mut explicit] {
        painter.layout_with_engine(&mut engine, 0., 250.).unwrap();
    }
    assert_eq!(scaled.width(), explicit.width());
    assert_eq!(scaled.height(), explicit.height());
    assert_eq!(scaled.alphabetic_baseline(), explicit.alphabetic_baseline());
    assert_eq!(
        scaled.preferred_line_height(),
        explicit.preferred_line_height()
    );
    assert_eq!(explicit.width().unwrap(), 100.);
}

#[test]
fn nullable_style_lerp_keeps_the_identical_reference_but_not_an_equal_copy() {
    use std::borrow::Cow;

    assert!(TextStyle::lerp_borrowed(None, None, 0.).is_none());
    let style = TextStyle::new();
    let other = style.clone();
    assert_eq!(style, other);
    let Some(Cow::Borrowed(output)) = TextStyle::lerp_borrowed(Some(&style), Some(&style), 0.5)
    else {
        panic!("identical endpoints should borrow the original style");
    };
    assert!(std::ptr::eq(output, &style));
    assert!(matches!(
        TextStyle::lerp_borrowed(Some(&style), Some(&other), 0.5),
        Some(Cow::Owned(_))
    ));

    let styled = TextStyle::new().font_size(20.);
    let Some(Cow::Owned(faded)) = TextStyle::lerp_borrowed(None, Some(&styled), 0.75) else {
        panic!("a missing endpoint requires constructing the interpolated style");
    };
    assert_eq!(faded.size, 20.);
    let Some(Cow::Owned(midpoint)) = TextStyle::lerp_borrowed(Some(&style), Some(&styled), 0.5)
    else {
        panic!("distinct endpoints require interpolation");
    };
    assert_eq!(midpoint.size, 20.);
}

#[test]
fn weight_interpolation_rounds_and_clamps_the_extrapolated_result() {
    use incular_text::FontWeight;

    assert_eq!(FontWeight::lerp_optional(None, None, -0.5), None);
    let lightest = FontWeight::new(1);
    let heaviest = FontWeight::new(1000);
    assert_eq!(lightest.lerp(&heaviest, 0.).value(), 100);
    assert_eq!(lightest.lerp(&heaviest, 1.).value(), 900);
    assert_eq!(
        FontWeight::W400
            .lerp(&FontWeight::new(656), 1. / 512.)
            .value(),
        401
    );

    let normal = TextStyle::new().font_weight(FontWeight::W400);
    let bold = TextStyle::new().font_weight(FontWeight::W700);
    for (t, expected) in [(-2., 100), (-0.5, 250), (1.5, 850), (2., 900)] {
        assert_eq!(
            FontWeight::W400.lerp(&FontWeight::W700, t).value(),
            expected
        );
        assert_eq!(normal.lerp(&bold, t).weight.value(), expected);
        assert_eq!(
            TextStyle::lerp_optional(None, Some(&bold), t)
                .unwrap()
                .weight
                .value(),
            expected
        );
        assert_eq!(
            TextStyle::lerp_optional(Some(&bold), None, 1. - t)
                .unwrap()
                .weight
                .value(),
            expected
        );
    }
    let absent = TextStyle::new();
    let red = TextStyle::new().color(Color::rgba(255, 0, 0, 255));
    let output = absent.lerp(&red, 0.5);
    assert!(!output.has_explicit_weight);
    assert_eq!(output.weight, FontWeight::W400);
}
