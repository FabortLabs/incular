//! Incular's typed alternatives to Flutter's rejected generic arithmetic.

use incular_animation::TweenValue;
use incular_core::{Color, Offset, Rect, Size};

#[test]
fn color_uses_channel_interpolation_instead_of_arithmetic_on_argb_words() {
    let tween = TweenValue::new(Color::BLACK, Color::WHITE);
    assert_eq!(tween.evaluate(0.), Color::BLACK);
    assert_eq!(tween.evaluate(0.1), Color::rgba(26, 26, 26, 255));
    assert_eq!(tween.evaluate(0.5), Color::rgba(128, 128, 128, 255));
    assert_eq!(tween.evaluate(1.), Color::WHITE);
}

#[test]
fn rectangle_interpolates_the_four_actual_edges() {
    let begin = Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.));
    let end = Rect::from_origin_size(Offset::new(2., 2.), Size::new(2., 2.));
    let tween = TweenValue::new(begin, end);
    let at = tween.evaluate(0.1);
    assert!((at.origin.x - 0.2).abs() < 0.000001);
    assert!((at.origin.y - 0.2).abs() < 0.000001);
    assert!((at.origin.x + at.size.width - 9.4).abs() < 0.000001);
    assert!((at.origin.y + at.size.height - 9.4).abs() < 0.000001);
    assert_eq!(tween.evaluate(0.), begin);
    assert_eq!(tween.evaluate(1.), end);
}

#[test]
fn integer_tween_remains_integral_and_uses_nearest_rounding() {
    let tween = TweenValue::new(0_i32, 1_i32);
    let outputs: [i32; 6] = [0., 0.1, 0.49, 0.5, 0.9, 1.].map(|t| tween.evaluate(t));
    assert_eq!(outputs, [0, 0, 0, 1, 1, 1]);
    assert_eq!(TweenValue::new(0_i32, -1).evaluate(0.5), -1);
}
