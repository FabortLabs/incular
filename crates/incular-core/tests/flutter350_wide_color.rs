use incular_core::{Color, ColorSpace, FloatColor};

fn channels(color: FloatColor) -> [f64; 3] {
    [color.red, color.green, color.blue]
}

fn close(color: FloatColor, expected: [f64; 3]) {
    for (actual, expected) in channels(color).into_iter().zip(expected) {
        assert!((actual - expected).abs() <= 0.01, "{actual} != {expected}");
    }
}

#[test]
fn p3_teal_converts_in_linear_light_and_preserves_negative_red() {
    let teal = FloatColor::new(
        30. / 255.,
        202. / 255.,
        211. / 255.,
        1.,
        ColorSpace::DisplayP3,
    );
    let extended = teal.with_color_space(ColorSpace::ExtendedSrgb);
    assert_eq!(extended.color_space, ColorSpace::ExtendedSrgb);
    close(extended, [-0.376, 0.807, 0.837]);
    assert_eq!(extended.alpha, 1.);
}

#[test]
fn pure_p3_green_preserves_both_negative_components_and_superwhite_green() {
    let green = FloatColor::new(0., 1., 0., 1., ColorSpace::DisplayP3);
    let extended = green.with_color_space(ColorSpace::ExtendedSrgb);
    close(extended, [-0.512, 1.018, -0.311]);
    assert!(extended.red < 0. && extended.green > 1. && extended.blue < 0.);
}

#[test]
fn srgb_through_display_p3_returns_to_the_original_unquantized_channels() {
    let source = FloatColor::new(0.5, 0.3, 0.8, 1., ColorSpace::Srgb);
    let p3 = source.with_color_space(ColorSpace::DisplayP3);
    assert_eq!(p3.color_space, ColorSpace::DisplayP3);
    let extended = p3.with_color_space(ColorSpace::ExtendedSrgb);
    close(extended, channels(source));
}

#[test]
fn compact_output_clips_after_converting_and_uses_straight_alpha() {
    let teal = FloatColor::new(
        30. / 255.,
        202. / 255.,
        211. / 255.,
        0.5,
        ColorSpace::DisplayP3,
    );
    let unclipped = teal.with_color_space(ColorSpace::ExtendedSrgb);
    close(unclipped, [-0.376, 0.807, 0.837]);
    assert_eq!(unclipped.alpha, 0.5);
    assert_eq!(teal.to_srgba8(), unclipped.to_srgba8());
    let packed = teal.to_srgba8();
    assert_eq!(packed.to_argb32(), 0x8000ced5);
    assert_eq!(
        FloatColor::from(Color::from_argb32(0x801ecad3))
            .to_srgba8()
            .to_argb32(),
        0x801ecad3
    );
}

#[test]
fn floating_interpolation_preserves_exact_alpha_until_packing() {
    let blue = FloatColor::new(0., 0., 1., 1., ColorSpace::Srgb);
    let half = FloatColor::new(0., 0., 1., 0.5, ColorSpace::Srgb);
    assert_eq!(FloatColor::lerp(None, Some(blue), 0.5), Some(half));
    assert_eq!(FloatColor::lerp(Some(blue), None, 0.5), Some(half));
    assert_eq!(half.to_srgba8().to_argb32(), 0x800000ff);
    assert_ne!(half, FloatColor::from(half.to_srgba8()));
    assert_eq!(FloatColor::lerp(None, None, 0.5), None);
    assert_eq!(
        FloatColor::lerp(Some(blue), None, 2.).unwrap(),
        FloatColor::new(0., 0., 1., 0., ColorSpace::Srgb),
    );
}

#[test]
fn floating_interpolation_chooses_p3_and_clips_channels_after_extrapolating() {
    let black = FloatColor::from(Color::BLACK);
    let p3 = FloatColor::new(0.75, 0.5, 0.25, 0.25, ColorSpace::DisplayP3);
    let midpoint = FloatColor::new(0.375, 0.25, 0.125, 0.625, ColorSpace::DisplayP3);
    assert_eq!(FloatColor::lerp(Some(black), Some(p3), 0.5), Some(midpoint));
    assert_eq!(FloatColor::lerp(Some(p3), Some(black), 0.5), Some(midpoint));
    assert_eq!(
        FloatColor::lerp(Some(black), Some(p3), 2.),
        Some(FloatColor::new(1., 1., 0.5, 0., ColorSpace::DisplayP3)),
    );
    assert_eq!(
        FloatColor::lerp(Some(black), Some(p3), -1.),
        Some(FloatColor::new(0., 0., 0., 1., ColorSpace::DisplayP3)),
    );
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "convert extended sRGB")]
fn floating_interpolation_rejects_extended_srgb_before_converting() {
    let extended = FloatColor::new(-0.25, 0., 1., 1., ColorSpace::ExtendedSrgb);
    let _ = FloatColor::lerp(None, Some(extended), 0.5);
}
