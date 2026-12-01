//! Pinned Flutter 3.50.0 implicit tween defaults and zero-area cases.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use incular_animation::{AnimationController, Curve, DrivenAnimation, LerpTween, Matrix4Tween};
use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Matrix4, Offset, Size};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::{FontStyle, TextStyle};
use incular_widgets::{
    AnimatedDefaultTextStyle, AnimatedFractionallySizedBox, AnimatedOpacity, AnimatedPhysicalModel,
    AnimatedRotation, AnimatedScale, AnimatedSlide, BoxConstraintsTween, BoxDecoration, Center,
    DecorationTween, Directionality, EdgeInsetsTween, PhysicalModel, SizedBox, SlideTransition,
    Text, Widget, internal::Key,
};

const DURATION: Duration = Duration::from_millis(300);
const MARKER: Key = Key::Value(451);
const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

fn wrap(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

#[test]
fn the_box_constraints_tween_preserves_exact_tight_dimensions_at_a_quarter() {
    let begin = Constraints::tight(Size::new(20., 50.));
    let end = Constraints::tight(Size::new(10., 30.));
    assert_eq!(
        BoxConstraintsTween::new(begin, end).lerp(0.25),
        Constraints::tight(Size::new(17.5, 45.)),
    );
}

#[test]
fn the_decoration_tween_lerps_each_channel_instead_of_switching_style() {
    let begin = BoxDecoration::new().color(Color::from_argb32(0xff00ff00));
    let end = BoxDecoration::new().color(Color::from_argb32(0xffffff00));
    let tween = DecorationTween::new(begin, end);
    let color = tween.lerp(0.25).color.unwrap();
    // Flutter's isSameColorAs allows one 8-bit step for its floating color.
    assert!(color.red.abs_diff(63) <= 1, "{color:?}");
    assert_eq!((color.green, color.blue, color.alpha), (255, 0, 255));
}

#[test]
fn the_insets_tween_keeps_independent_top_and_bottom_edges() {
    let tween = EdgeInsetsTween::new(
        EdgeInsets::only(0., 50., 0., 50.),
        EdgeInsets::only(0., 10., 0., 30.),
    );
    assert_eq!(tween.lerp(0.25), EdgeInsets::only(0., 40., 0., 45.));
}

#[test]
fn the_matrix_tween_keeps_all_three_translated_coordinates() {
    let tween = Matrix4Tween::new(
        Matrix4::translation(10., 20., 30.),
        Matrix4::translation(14., 24., 34.),
    );
    assert_eq!(tween.lerp(0.25), Matrix4::translation(11., 21., 31.));
}

#[test]
fn implicit_boxes_remain_zero_sized_after_layout_and_settling() {
    let configurations: [(&str, Widget); 7] = [
        (
            "slide",
            AnimatedSlide::new(Offset::new(100., 0.), DURATION, SizedBox::shrink()).into(),
        ),
        (
            "scale",
            AnimatedScale::new(2., DURATION, Text::new("X")).into(),
        ),
        (
            "rotation",
            AnimatedRotation::new(0.75, DURATION, Text::new("X")).into(),
        ),
        (
            "opacity",
            AnimatedOpacity::new(0.5, DURATION, SizedBox::shrink()).into(),
        ),
        (
            "text style",
            AnimatedDefaultTextStyle::new(
                TextStyle::new().font_style(FontStyle::Italic),
                DURATION,
                Text::new("X"),
            )
            .into(),
        ),
        (
            "physical model",
            AnimatedPhysicalModel::new(
                Color::from_argb32(0xff009688),
                Color::from_argb32(0xff64ffda),
                0.,
                DURATION,
                Text::new("X"),
            )
            .into(),
        ),
        (
            "fractional size",
            AnimatedFractionallySizedBox::empty(DURATION)
                .width_factor(0.5)
                .height_factor(0.5)
                .into(),
        ),
    ];
    for (kind, child) in configurations {
        let scene = wrap(Center::new(
            SizedBox::shrink().child(child.with_key(MARKER)),
        ));
        let mut runtime = Runtime::new(scene).unwrap();
        let at = Instant::now();
        for time in [at, at + DURATION, at + DURATION + DURATION] {
            let (display, _) = runtime
                .run_frame_at(Constraints::tight(SIZE), time)
                .unwrap();
            let id = runtime.tree().element_with_key(&MARKER).unwrap();
            assert_eq!(
                runtime.tree().element_bounds(id).unwrap().size,
                Size::ZERO,
                "{kind}"
            );
            for command in display.commands() {
                if let PaintCommand::PushTransform { transform } = command {
                    assert!(
                        transform.coefficients().into_iter().all(f64::is_finite),
                        "{kind}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_completed_explicit_slide_has_zero_area_on_a_zero_sized_view() {
    let time = Instant::now();
    let animate = AnimationController::new(Duration::from_secs(2));
    animate.set_value(1.);
    let position =
        DrivenAnimation::new(animate, LerpTween::new(Offset::ZERO, Offset::new(1.5, 0.)));
    let slide = SlideTransition::from_animation(position, Widget::box_(SIZE, Color::WHITE))
        .with_key(MARKER);
    let mut runtime = Runtime::new(wrap(Center::new(slide))).unwrap();
    runtime
        .run_frame_at(Constraints::tight(Size::ZERO), time)
        .unwrap();
    let id = runtime.tree().element_with_key(&MARKER).unwrap();
    assert_eq!(runtime.tree().element_bounds(id).unwrap().size, Size::ZERO);
}

#[test]
fn the_animated_physical_model_matches_the_static_default_paint_and_clip() {
    let child = || Widget::box_(Size::new(30., 40.), Color::WHITE);
    let transparent = Color::TRANSPARENT;
    let make = |model: Widget| {
        let mut runtime = Runtime::new(wrap(Center::new(model))).unwrap();
        runtime.run_frame(Constraints::tight(SIZE)).unwrap().0
    };
    let reference = make(
        PhysicalModel::new(transparent, child())
            .shadow_color(transparent)
            .into(),
    );
    let animated = make(
        AnimatedPhysicalModel::new(transparent, transparent, 0., Duration::ZERO, child()).into(),
    );
    assert_eq!(reference, animated);
    assert!(!animated.commands().iter().any(|command| matches!(
        command,
        PaintCommand::PushClip { .. }
            | PaintCommand::PushClipPath { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
    )));
}

#[test]
fn replacing_an_implicit_curve_releases_the_old_capture_without_remounting() {
    let curve = |name, resource: Arc<()>| {
        Curve::custom(name, move |progress| {
            let _resource = &resource;
            progress
        })
    };
    let marker = || Widget::box_(Size::new(30., 40.), Color::WHITE).with_key(MARKER);
    let scene = |curve| wrap(AnimatedOpacity::new(1., DURATION, marker()).curve(curve));
    let first = Arc::new(());
    let second = Arc::new(());
    let old = Arc::downgrade(&first);
    let new = Arc::downgrade(&second);
    let mut runtime = Runtime::new(scene(curve("first opacity curve", first))).unwrap();
    let time = Instant::now();
    let view = Constraints::tight(SIZE);
    runtime.run_frame_at(view, time).unwrap();
    assert!(old.upgrade().is_some());
    let prior_child = runtime.tree().element_with_key(&MARKER).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(curve("second opacity curve", second)))
        .unwrap();
    runtime.run_frame_at(view, time + DURATION).unwrap();
    assert_eq!(runtime.tree().element_with_key(&MARKER), Some(prior_child));
    assert!(old.upgrade().is_none());
    assert!(new.upgrade().is_some());
    runtime
        .schedule_update(root, wrap(SizedBox::shrink()))
        .unwrap();
    runtime.run_frame_at(view, time + 2 * DURATION).unwrap();
    assert!(new.upgrade().is_none());
}
