//! What gradients become.

use incular_core::{Color, Offset};
use incular_rendering::{Brush, GradientStop, GradientStops, PaintCommand};
use incular_svg::{SvgColors, SvgFeature};

use super::support::{BLUE, LIME, RED, brush_at, color_at, commands, picture};

/// The brush a gradient fills the lower right quarter of a picture with.
fn brush(gradient: &str) -> Brush {
    let picture = picture(&format!(
        r##"{gradient}<rect x="50" y="50" width="50" height="50" fill="url(#g)"/>"##
    ));
    brush_at(&picture.draw(1., SvgColors::default()), 75., 75.).expect("a gradient")
}

/// The color of the stop at `offset`.
fn stop(stops: &GradientStops, offset: u8) -> Color {
    let at = |stop: &&GradientStop| stop.offset == f32::from(offset);
    stops
        .as_slice()
        .iter()
        .find(at)
        .expect("a stop there")
        .color
}

const STOPS: &str = r#"<stop stop-color="red"/><stop offset="1" stop-color="blue"/>"#;

#[test]
fn a_linear_gradient_runs_across_the_shape() {
    let Brush::LinearGradient(gradient) = brush(&format!(
        r#"<linearGradient id="g">{STOPS}</linearGradient>"#
    )) else {
        panic!("a linear gradient");
    };
    assert_eq!(gradient.start, Offset::new(50., 50.));
    assert_eq!(gradient.end.x, 100.);
    let ends = [stop(&gradient.stops, 0), stop(&gradient.stops, 1)];
    assert_eq!(ends, [RED, BLUE]);
}

#[test]
fn user_space_gradients_scale_with_the_picture() {
    let picture = picture(&format!(
        r##"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="10" x2="30">{STOPS}
        </linearGradient><rect width="50" height="50" fill="url(#g)"/>"##
    ));
    let list = picture.draw(3., SvgColors::default());
    let Some(Brush::LinearGradient(gradient)) = brush_at(&list, 75., 75.) else {
        panic!("a linear gradient");
    };
    assert_eq!((gradient.start.x, gradient.end.x), (30., 90.));
}

#[test]
fn a_radial_gradient_is_a_circle_in_a_square() {
    let Brush::RadialGradient(gradient) = brush(&format!(
        r#"<radialGradient id="g">{STOPS}</radialGradient>"#
    )) else {
        panic!("a radial gradient");
    };
    assert_eq!(gradient.center, Offset::new(75., 75.));
    assert_eq!(gradient.radius, 25.);
}

#[test]
fn stops_come_from_the_gradient_referred_to() {
    let Brush::LinearGradient(gradient) = brush(&format!(
        r##"<radialGradient id="stops">{STOPS}</radialGradient>
        <linearGradient id="g" href="#stops"/>"##
    )) else {
        panic!("a linear gradient");
    };
    assert_eq!(stop(&gradient.stops, 0), RED);
}

#[test]
fn a_circle_of_gradients_ends() {
    let content = r##"<linearGradient id="a" href="#b"/><linearGradient id="b" href="#a"/>
        <rect width="50" height="50" fill="url(#a)"/>"##;
    assert!(commands(&picture(content)).is_empty());
}

#[test]
fn one_stop_or_no_length_is_a_plain_color() {
    let rect = r##"<rect width="50" height="50" fill="url(#g)"/>"##;
    let one = format!(r#"<linearGradient id="g"><stop stop-color="lime"/></linearGradient>{rect}"#);
    assert_eq!(color_at(&one, 10., 10.), Some(LIME));
    let flat = format!(r#"<linearGradient id="g" x2="0">{STOPS}</linearGradient>{rect}"#);
    assert_eq!(color_at(&flat, 10., 10.), Some(BLUE));
}

#[test]
fn a_missing_gradient_leaves_its_fallback() {
    let rect = |fill: &str| format!(r#"<rect width="50" height="50" fill="{fill}"/>"#);
    assert_eq!(color_at(&rect("url(#no) lime"), 10., 10.), Some(LIME));
    assert_eq!(color_at(&rect("url(#no)"), 10., 10.), None);
}

#[test]
fn stop_opacity_and_current_color_reach_the_stops() {
    let picture = picture(
        r##"<linearGradient id="g"><stop stop-color="currentColor" stop-opacity=".5"/>
        <stop offset="1"/></linearGradient><rect width="50" height="50" fill="url(#g)"/>"##,
    );
    assert!(picture.uses_current_color());
    let colors = SvgColors {
        current: RED,
        tint: None,
    };
    let Some(Brush::LinearGradient(gradient)) = brush_at(&picture.draw(1., colors), 10., 10.)
    else {
        panic!("a linear gradient");
    };
    assert_eq!(stop(&gradient.stops, 0), Color::rgba(255, 0, 0, 128));
}

#[test]
fn a_skewed_circle_is_drawn_in_its_own_space() {
    let picture = picture(&format!(
        r##"<radialGradient id="g" gradientTransform="skewX(20)">{STOPS}</radialGradient>
        <rect width="50" height="50" fill="url(#g)"/>"##
    ));
    assert!(matches!(
        commands(&picture)[..],
        [
            PaintCommand::PushTransform { .. },
            PaintCommand::FillPath { .. },
            PaintCommand::PopTransform
        ]
    ));
}

#[test]
fn a_gradient_transform_that_is_not_read_is_reported() {
    for (transform, is_read) in [("rotate(9)", true), ("spin(9)", false)] {
        let picture = picture(&format!(
            r##"<linearGradient id="g" gradientTransform="{transform}">
            <stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>
            <rect width="9" height="9" fill="url(#g)"/>"##
        ));
        let skipped = picture.skipped();
        let is_reported = matches!(skipped, [value] if value.feature == SvgFeature::Value);
        assert_eq!((is_reported, skipped.is_empty()), (!is_read, is_read));
        assert_eq!(commands(&picture).len(), 1);
    }
}
