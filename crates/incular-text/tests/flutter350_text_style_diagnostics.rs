#![cfg(debug_assertions)]

use incular_core::{ChangeImpact, Invalidation, Lerp};
use incular_text::{TextStyle, TextStyleApply};

fn label(style: &TextStyle) -> Option<&str> {
    style.debug_label.as_deref()
}

#[test]
fn text_style_diagnostics_track_copy_merge_apply_and_lerp() {
    let unknown = TextStyle::new();
    let foo = TextStyle::new().font_size(1.).debug_label("foo");
    let bar = TextStyle::new().font_size(2.).debug_label("bar");
    let baz = TextStyle::new().font_size(3.).debug_label("baz");
    assert_eq!(label(&unknown), None);
    assert_eq!(unknown.to_string(), "TextStyle(<all styles inherited>)");
    assert_eq!(label(&unknown.copy_with(std::convert::identity)), None);
    assert_eq!(
        label(&unknown.copy_with(|copy| copy.debug_label("123"))),
        Some("123")
    );
    assert_eq!(
        label(&unknown.apply_options(TextStyleApply::default())),
        None
    );
    assert_eq!(label(&foo), Some("foo"));
    assert_eq!(
        foo.to_string(),
        "TextStyle(debugLabel: foo, inherit: true, size: 1.0)"
    );
    assert_eq!(label(&foo.merge(&bar)), Some("(foo).merge(bar)"));
    assert_eq!(
        label(&foo.merge(&bar).merge(&baz)),
        Some("((foo).merge(bar)).merge(baz)")
    );
    assert_eq!(
        label(&foo.copy_with(std::convert::identity)),
        Some("(foo).copyWith")
    );
    assert_eq!(
        label(&foo.apply_options(TextStyleApply::default())),
        Some("(foo).apply")
    );
    assert_eq!(label(&foo.lerp(&bar, 0.5)), Some("lerp(foo ⎯0.5→ bar)"));
    assert_eq!(
        label(
            &foo.merge(&bar)
                .lerp(&baz, 0.51)
                .copy_with(std::convert::identity)
        ),
        Some("(lerp((foo).merge(bar) ⎯0.5→ baz)).copyWith")
    );
}

#[test]
fn diagnostic_provenance_does_not_change_rendered_style_or_invalidation() {
    let first = TextStyle::new().font_size(14.).debug_label("original");
    let changed_label = first.clone().debug_label("provenance changed");
    assert_eq!(first, changed_label);
    assert_eq!(first.change_impact(&changed_label), ChangeImpact::None);
    assert_eq!(first.invalidation(&changed_label), Invalidation::NONE);
    assert_ne!(first.to_string(), changed_label.to_string());
    assert_eq!(
        label(&first.merge(&TextStyle::new())),
        Some("(original).merge(unknown)")
    );
    assert_eq!(
        label(&first.merge(&changed_label.clone().inherit(false))),
        Some("provenance changed")
    );
    assert_ne!(first, changed_label.font_size(12.));
}

#[test]
fn text_style_control_matches_flutter_nullable_endpoints_and_diagnostics() {
    use incular_core::Color;
    use incular_text::{
        FontWeight, LineHeight, ParagraphStyleOptions, TextAlign, TextLeadingDistribution,
        TextMetricAdjustment,
    };

    assert_eq!(
        TextStyle::new().inherit(false).to_string(),
        "TextStyle(inherit: false, <no style specified>)"
    );
    let first = TextStyle::new()
        .font_size(10.)
        .font_weight(FontWeight::W800)
        .line_height_multiplier(123.);
    assert!(!first.has_explicit_family);
    assert_eq!(
        first.to_string(),
        "TextStyle(inherit: true, size: 10.0, weight: 800, height: 123.0x)"
    );
    assert_eq!(
        first.copy_with(|style| style.inherit(false)).to_string(),
        "TextStyle(inherit: false, size: 10.0, weight: 800, height: 123.0x)"
    );
    let green = Color::rgba(0, 255, 0, 255);
    let second = first.copy_with(|style| {
        style
            .color(green)
            .line_height_multiplier(100.)
            .leading_distribution(TextLeadingDistribution::Even)
    });
    assert_eq!(
        second.to_string(),
        "TextStyle(inherit: true, color: Color(alpha: 1.0000, red: 0.0000, green: 1.0000, blue: 0.0000, colorSpace: ColorSpace.sRGB), size: 10.0, weight: 800, height: 100.0x, leadingDistribution: even)"
    );
    let applied = first.apply_options(TextStyleApply {
        font_size: TextMetricAdjustment::new(2., -2.),
        font_weight_delta: -4,
        ..Default::default()
    });
    assert_eq!(
        (applied.size, applied.weight, applied.line_height),
        (18., FontWeight::W400, Some(LineHeight::Multiplier(123.)))
    );
    assert!(!applied.has_explicit_color);
    for (delta, weight) in [(-10, FontWeight::W100), (2, FontWeight::W900)] {
        assert_eq!(
            first
                .apply_options(TextStyleApply {
                    font_weight_delta: delta,
                    ..Default::default()
                })
                .weight,
            weight
        );
    }
    assert_eq!(first.merge_optional(None), first);
    let merged = second.merge_optional(Some(&first));
    assert_eq!(merged.line_height, first.line_height);
    assert_eq!(merged.color, green);
    assert_eq!(
        merged.leading_distribution,
        Some(TextLeadingDistribution::Even)
    );

    let mixed = first.lerp(&applied, 0.25);
    assert_eq!(
        (mixed.size, mixed.weight, mixed.line_height),
        (12., FontWeight::W700, Some(LineHeight::Multiplier(123.)))
    );
    assert!(TextStyle::lerp_optional(None, None, 0.5).is_none());
    for (source, target, t, included) in [
        (None, Some(&applied), 0.25, false),
        (None, Some(&applied), 0.75, true),
        (Some(&applied), None, 0.25, true),
        (Some(&applied), None, 0.75, false),
    ] {
        let style = TextStyle::lerp_optional(source, target, t).unwrap();
        assert_eq!(style.weight, FontWeight::W400);
        assert!(style.has_explicit_weight);
        assert!(!style.has_explicit_family && !style.has_explicit_color);
        assert_eq!(style.has_explicit_size, included);
        assert_eq!(
            style.line_height,
            included.then_some(LineHeight::Multiplier(123.))
        );
        if included {
            assert_eq!(style, applied);
        }
    }

    let para = second.get_paragraph_style(ParagraphStyleOptions {
        text_align: Some(TextAlign::Center),
        ..Default::default()
    });
    assert_eq!(
        (
            para.text_align,
            para.font_weight,
            para.font_size,
            para.height
        ),
        (
            Some(TextAlign::Center),
            Some(FontWeight::W800),
            10.,
            Some(LineHeight::Multiplier(100.))
        )
    );
    assert_eq!(
        para.text_height_behavior.unwrap().leading_distribution,
        TextLeadingDistribution::Even
    );
    let para = mixed.get_paragraph_style(ParagraphStyleOptions::default());
    assert_eq!(
        (para.font_weight, para.font_size, para.height),
        (
            Some(FontWeight::W700),
            12.,
            Some(LineHeight::Multiplier(123.))
        )
    );
}

#[test]
fn nullable_styles_fade_colors_even_while_discrete_metrics_are_absent() {
    use incular_core::Color;
    use incular_text::{FontWeight, LineHeight};

    let source = TextStyle::new()
        .inherit(false)
        .font_size(20.)
        .font_weight(FontWeight::W800)
        .line_height_multiplier(2.)
        .color(Color::rgba(255, 0, 0, 255))
        .background_color(Color::rgba(0, 0, 255, 255))
        .decoration_color(Color::rgba(0, 255, 0, 255));
    let entering = TextStyle::lerp_optional(None, Some(&source), 0.25).unwrap();
    assert!(!entering.inherit);
    assert!(!entering.has_explicit_size);
    assert!(entering.line_height.is_none());
    assert_eq!(entering.weight, FontWeight::W500);
    assert_eq!(entering.color, Color::rgba(255, 0, 0, 64));
    assert_eq!(entering.background_color, Some(Color::rgba(0, 0, 255, 64)));
    assert_eq!(entering.decoration_color, Some(Color::rgba(0, 255, 0, 64)));

    let leaving = TextStyle::lerp_optional(Some(&source), None, 0.25).unwrap();
    assert!(leaving.has_explicit_size);
    assert_eq!(leaving.size, 20.);
    assert_eq!(leaving.line_height, Some(LineHeight::Multiplier(2.)));
    assert_eq!(leaving.weight, FontWeight::W700);
    assert_eq!(leaving.color, Color::rgba(255, 0, 0, 191));
    assert_eq!(leaving.background_color, Some(Color::rgba(0, 0, 255, 64)));
    assert_eq!(leaving.decoration_color, Some(Color::rgba(0, 255, 0, 191)));
}
