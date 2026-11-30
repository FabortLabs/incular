use std::borrow::Cow;

use incular_config::EdgeInsets;
use incular_core::Color;
use incular_widgets::{BoxDecoration, Decoration, FlutterLogoDecoration, FlutterLogoStyle};

fn start() -> FlutterLogoDecoration {
    FlutterLogoDecoration::new()
        .text_color(Color::from_argb32(0xffd4f144))
        .style(FlutterLogoStyle::Stacked)
        .margin(EdgeInsets::all(10.))
}

fn end() -> FlutterLogoDecoration {
    FlutterLogoDecoration::new()
        .text_color(Color::from_argb32(0xff81d4fa))
        .style(FlutterLogoStyle::Stacked)
        .margin(EdgeInsets::all(10.))
}

/// flutter_logo_test.dart:26
#[test]
fn two_absent_logos_have_no_decoration() {
    assert!(FlutterLogoDecoration::lerp_optional(None, None, 0.5).is_none());
}

/// flutter_logo_test.dart:31
#[test]
fn the_same_logo_is_returned_as_the_original_value() {
    let logo = FlutterLogoDecoration::new();
    assert!(FlutterLogoDecoration::lerp_optional(None, None, 0.).is_none());
    assert!(
        matches!(FlutterLogoDecoration::lerp_optional(Some(&logo), Some(&logo), 0.5),
        Some(Cow::Borrowed(value)) if std::ptr::eq(value, &logo))
    );
}

/// flutter_logo_test.dart:37
#[test]
fn fading_an_existing_logo_scales_margin_by_the_raw_factor() {
    let start = start();
    let logo = FlutterLogoDecoration::lerp_optional(Some(&start), None, 0.4).unwrap();
    assert_eq!(logo.text_color_value(), start.text_color_value());
    assert_eq!(logo.style_value(), start.style_value());
    assert_eq!(logo.margin_value(), EdgeInsets::all(4.));
    assert!(!logo.is_complex());
}

/// flutter_logo_test.dart:44
#[test]
fn fading_in_the_logo_also_scales_margin_by_the_raw_factor() {
    let end = end();
    let logo = FlutterLogoDecoration::lerp_optional(None, Some(&end), 0.6).unwrap();
    assert_eq!(logo.text_color_value(), end.text_color_value());
    assert_eq!(logo.style_value(), end.style_value());
    assert_eq!(logo.margin_value(), EdgeInsets::all(6.));
    assert!(!logo.is_complex());
}

/// flutter_logo_test.dart:51
#[test]
fn a_mixed_logo_interpolates_color_and_margin() {
    let (start, end) = (start(), end());
    let logo = FlutterLogoDecoration::lerp_optional(Some(&start), Some(&end), 0.5).unwrap();
    assert_eq!(logo.text_color_value().to_argb32(), 0xffabe39f);
    assert_eq!(logo.margin_value(), EdgeInsets::all(10.));
}

/// flutter_logo_test.dart:57
#[test]
fn all_box_logo_interpolation_endpoints_keep_their_original_type() {
    let (start, end) = (Decoration::from(start()), Decoration::from(end()));
    let square = Decoration::from(BoxDecoration::default());
    for (a, b, progress, expected) in [
        (&start, &square, 0., &start),
        (&start, &square, 1., &square),
        (&square, &end, 0., &square),
        (&square, &end, 1., &end),
    ] {
        assert!(
            matches!(Decoration::lerp_optional(Some(a), Some(b), progress),
            Some(Cow::Borrowed(value)) if std::ptr::eq(value, expected))
        );
    }
}

/// flutter_logo_test.dart:64
#[test]
fn the_public_style_switches_at_exactly_half() {
    let (start, end) = (start(), end().style(FlutterLogoStyle::Horizontal));
    assert_eq!(
        FlutterLogoDecoration::lerp_optional(Some(&start), Some(&end), 0.4)
            .unwrap()
            .style_value(),
        FlutterLogoStyle::Stacked
    );
    assert_eq!(
        FlutterLogoDecoration::lerp_optional(Some(&start), Some(&end), 0.5)
            .unwrap()
            .style_value(),
        FlutterLogoStyle::Horizontal
    );
}

/// flutter_logo_test.dart:72
#[test]
fn diagnostics_report_resting_style_and_active_transition() {
    let start = start();
    assert_eq!(
        start.to_string(),
        "FlutterLogoDecoration(textColor: Color(alpha: 1.0000, red: 0.8314, green: 0.9451, blue: 0.2667, colorSpace: ColorSpace.sRGB), style: stacked)"
    );
    let end = end();
    let half = FlutterLogoDecoration::lerp_optional(None, Some(&end), 0.5).unwrap();
    assert_eq!(
        half.to_string(),
        "FlutterLogoDecoration(textColor: Color(alpha: 1.0000, red: 0.5059, green: 0.8314, blue: 0.9804, colorSpace: ColorSpace.sRGB), style: stacked, transition -1.0:0.5)"
    );
}

/// decoration_test.dart:491
#[test]
fn unrelated_decorations_switch_type_at_the_midpoint() {
    let logo = Decoration::from(FlutterLogoDecoration::new());
    let square = Decoration::from(BoxDecoration::default());
    assert!(matches!(
        Decoration::lerp_optional(Some(&logo), Some(&square), 0.).as_deref(),
        Some(Decoration::Logo(_))
    ));
    assert!(matches!(
        Decoration::lerp_optional(Some(&logo), Some(&square), 0.25).as_deref(),
        Some(Decoration::Logo(_))
    ));
    assert!(matches!(
        Decoration::lerp_optional(Some(&logo), Some(&square), 0.75).as_deref(),
        Some(Decoration::Box(_))
    ));
    assert!(matches!(
        Decoration::lerp_optional(Some(&logo), Some(&square), 1.).as_deref(),
        Some(Decoration::Box(_))
    ));
}
