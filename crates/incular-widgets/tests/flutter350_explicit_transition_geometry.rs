//! Mounted geometry for Flutter's Align and RelativePositioned transitions.
use std::time::{Duration, Instant};

use incular_animation::{AnimationController, Curve};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_widgets::{
    AlignTransition, Alignment, Center, Directionality, FadeTransition,
    RelativePositionedTransition, Stack, Text, TweenAnimation, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LEAF: Key = Key::Value(733_001);
const TRANSITION: Key = Key::Value(733_002);

fn mount(widget: impl Into<Widget>) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget.into()).unwrap();
    tree
}

fn frame(tree: &mut WidgetTree, constraints: Constraints) {
    tree.layout(constraints).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
}

fn bounds(tree: &WidgetTree, key: &Key) -> Rect {
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn controller() -> AnimationController {
    AnimationController::new(Duration::from_secs(2))
}

#[test]
fn formatting_a_completed_fade_descriptor_does_not_throw() {
    let complete = controller();
    complete.set_value(1.);
    let widget = FadeTransition::from_animation(
        complete,
        Text::new("Ready").text_direction(TextDirection::Ltr),
    );
    assert!(!format!("{widget:?}").is_empty());
}

#[test]
fn align_transition_moves_the_retained_child_through_the_linear_midpoint() {
    let drive = controller();
    let mut tree = mount(AlignTransition::new(
        TweenAnimation::new(
            drive.clone(),
            Alignment::CENTER_LEFT,
            Alignment::BOTTOM_RIGHT,
        ),
        Widget::box_(Size::new(120., 40.), Color::WHITE).with_key(LEAF),
    ));
    frame(&mut tree, Constraints::tight(VIEW));
    let retained = tree.element_with_key(&LEAF).unwrap();
    for (position, target) in [
        (0., rect(0., 280., 120., 40.)),
        (0.5, rect(340., 420., 120., 40.)),
        (1., rect(680., 560., 120., 40.)),
    ] {
        drive.set_value(position);
        frame(&mut tree, Constraints::tight(VIEW));
        assert_eq!(bounds(&tree, &LEAF), target);
        assert_eq!(tree.element_with_key(&LEAF), Some(retained));
    }
}

#[test]
fn align_transition_preserves_independent_size_factors_and_zero_area() {
    let drive = controller();
    let animation = TweenAnimation::new(
        drive.clone(),
        Alignment::CENTER_LEFT,
        Alignment::BOTTOM_RIGHT,
    );
    let mut tree = mount(
        Widget::from(
            AlignTransition::new(
                animation,
                Widget::box_(Size::new(80., 50.), Color::WHITE).with_key(LEAF),
            )
            .width_factor(0.3)
            .height_factor(0.4),
        )
        .with_key(TRANSITION),
    );
    for value in [0., 0.5, 1.] {
        drive.set_value(value);
        frame(&mut tree, Constraints::loose(VIEW));
        assert_eq!(bounds(&tree, &TRANSITION).size, Size::new(24., 20.));
        assert_eq!(bounds(&tree, &LEAF).size, Size::new(80., 50.));
    }
    let drive = controller();
    drive.set_value(1.);
    let zero = AlignTransition::new(
        TweenAnimation::new(drive, Alignment::BOTTOM_CENTER, Alignment::BOTTOM_RIGHT)
            .curve(Curve::FastOutSlowIn),
        Widget::box_(Size::new(80., 50.), Color::WHITE),
    );
    let mut zero_tree = mount(Directionality::new(
        TextDirection::Ltr,
        Center::new(Widget::from(zero).with_key(TRANSITION)),
    ));
    frame(&mut zero_tree, Constraints::tight(Size::ZERO));
    assert_eq!(bounds(&zero_tree, &TRANSITION).size, Size::ZERO);
}

#[test]
fn relative_positioned_transition_propagates_all_four_insets_to_the_stack() {
    let drive = controller();
    let motion = TweenAnimation::new(
        drive.clone(),
        rect(0., 0., 30., 40.),
        rect(100., 200., 100., 200.),
    );
    let widget = RelativePositionedTransition::new(
        motion,
        Size::new(200., 300.),
        Widget::box_(Size::new(10., 10.), Color::WHITE).with_key(LEAF),
    );
    let mut tree = mount(Directionality::new(
        TextDirection::Rtl,
        Stack::new([Widget::from(widget)]).alignment(Alignment::CENTER_LEFT),
    ));
    frame(&mut tree, Constraints::tight(VIEW));
    let retained = tree.element_with_key(&LEAF).unwrap();
    for (sample, target) in [
        (0., rect(0., 0., 630., 340.)),
        (0.5, rect(50., 100., 665., 420.)),
    ] {
        drive.set_value(sample);
        frame(&mut tree, Constraints::tight(VIEW));
        assert_eq!(bounds(&tree, &LEAF), target, "sample {sample}");
        assert_eq!(tree.element_with_key(&LEAF), Some(retained));
    }
}

#[test]
fn size_transition_clamps_negative_samples_without_scaling_the_cross_axis() {
    use incular_animation::{DoubleAnimation, LinearTween};
    use incular_config::Axis;
    use incular_widgets::SizeTransition;
    for (axis, cross) in [(Axis::Vertical, 2.), (Axis::Horizontal, 1.)] {
        let drive = controller();
        let motion = DoubleAnimation::from(drive.clone()).drive(LinearTween {
            begin: -1.0_f32,
            end: 1.,
        });
        let transition = SizeTransition::new(
            motion,
            Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(LEAF),
        )
        .axis(axis)
        .fixed_cross_axis_size_factor(cross);
        let mut tree = mount(Widget::from(transition).with_key(TRANSITION));
        for (sample, extent) in [(0., 0.), (0.5, 0.), (0.75, 50.), (1., 100.)] {
            drive.set_value(sample);
            frame(&mut tree, Constraints::loose(VIEW));
            assert_eq!(
                bounds(&tree, &TRANSITION).size,
                axis.size(extent, 100. * cross)
            );
            assert_eq!(bounds(&tree, &LEAF).size, Size::new(100., 100.));
        }
    }
}

#[test]
fn size_transition_keeps_the_cross_axis_size_on_expansion_and_collapse() {
    use incular_config::Axis;
    use incular_widgets::{SizeTransition, SizedBox};
    for axis in [Axis::Vertical, Axis::Horizontal] {
        let drive = controller();
        let transition =
            SizeTransition::new(drive.clone(), SizedBox::new().width(100.).height(100.))
                .axis(axis)
                .fixed_cross_axis_size_factor(1.);
        let mut tree = mount(Center::new(
            Widget::from(SizedBox::new().child(transition)).with_key(TRANSITION),
        ));
        for sample in [0., 0.5, 1., 0.5, 0.] {
            drive.set_value(sample);
            frame(&mut tree, Constraints::tight(VIEW));
            assert_eq!(
                bounds(&tree, &TRANSITION).size,
                axis.size(100. * sample, 100.)
            );
        }
    }
}

#[test]
fn explicit_size_transition_alignment_is_physical_while_the_default_remains_directional() {
    use incular_widgets::SizeTransition;
    for explicit in [false, true] {
        let drive = controller();
        let mut transition = SizeTransition::new(
            drive.clone(),
            Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(LEAF),
        )
        .fixed_cross_axis_size_factor(2.);
        if explicit {
            transition = transition.alignment(Alignment::TOP_LEFT);
        }
        let mut tree = mount(Directionality::new(
            TextDirection::Rtl,
            Widget::from(transition).with_key(TRANSITION),
        ));
        for sample in [0., 0.5, 1.] {
            drive.set_value(sample);
            frame(&mut tree, Constraints::loose(VIEW));
            let (x, y) = if explicit {
                (0., 0.)
            } else {
                (100., 50. * (sample - 1.))
            };
            assert_eq!(bounds(&tree, &LEAF), rect(x, y, 100., 100.));
            assert_eq!(
                bounds(&tree, &TRANSITION).size,
                Size::new(200., 100. * sample)
            );
        }
    }
}

#[test]
fn an_explicitly_aligned_size_transition_paints_at_zero_area_without_panicking() {
    use incular_animation::DoubleAnimation;
    use incular_config::Axis;
    use incular_widgets::SizeTransition;
    let drive = controller();
    drive.set_value(1.);
    let transition = SizeTransition::new(
        DoubleAnimation::from(drive).curved(Curve::FastOutSlowIn),
        Widget::box_(Size::new(100., 100.), Color::WHITE),
    )
    .axis(Axis::Horizontal)
    .alignment(Alignment::TOP_LEFT);
    let mut tree = mount(Center::new(Widget::from(transition).with_key(TRANSITION)));
    frame(&mut tree, Constraints::tight(Size::ZERO));
    assert_eq!(bounds(&tree, &TRANSITION).size, Size::ZERO);
}

#[test]
fn matrix_transition_preserves_the_full_translation_and_chosen_pivot() {
    use incular_core::Matrix4;
    use incular_widgets::{MatrixTransition, internal::RenderKind};
    let drive = controller();
    let transition = MatrixTransition::from_matrix4(
        drive.clone(),
        |sample| {
            let value = f64::from(sample);
            Matrix4::translation(value, value, value)
        },
        Widget::box_(Size::new(100., 100.), Color::WHITE).with_key(LEAF),
    )
    .alignment(Alignment::TOP_RIGHT);
    let mut tree = mount(transition);
    for sample in [0., 0.5, 0.75] {
        drive.set_value(sample);
        frame(&mut tree, Constraints::loose(VIEW));
        let leaf = tree.element_with_key(&LEAF).unwrap();
        let parent = tree.render_id(tree.parent(leaf).unwrap()).unwrap();
        let render = tree.render_id(leaf).unwrap();
        assert!(matches!(
            tree.render_object_kind(parent),
            Some(RenderKind::Transform {
                alignment: Some(Alignment::TOP_RIGHT),
                ..
            })
        ));
        let mut matrix = Matrix4::IDENTITY;
        assert!(tree.apply_child_paint_transform(parent, render, &mut matrix));
        let t = f64::from(sample);
        assert_eq!(matrix, Matrix4::translation(t, t, t));
    }
}

#[test]
fn turns_keep_the_top_right_pivot_and_animate_the_actual_child_coordinates() {
    use incular_widgets::RotationTransition;
    let drive = controller();
    let mut tree = mount(RotationTransition::from_animation_aligned(
        drive.clone(),
        Alignment::TOP_RIGHT,
        Widget::box_(Size::new(100., 80.), Color::WHITE).with_key(LEAF),
    ));
    frame(&mut tree, Constraints::loose(VIEW));
    let leaf = tree.element_with_key(&LEAF).unwrap();
    for (sample, origin, baseline) in [
        (0., Offset::new(0., 0.), Offset::new(0., 80.)),
        (0.5, Offset::new(200., 0.), Offset::new(200., -80.)),
        (0.75, Offset::new(100., 100.), Offset::new(180., 100.)),
    ] {
        drive.set_value(sample);
        frame(&mut tree, Constraints::loose(VIEW));
        for (local, expect) in [
            (Offset::ZERO, origin),
            (Offset::new(0., 80.), baseline),
            (Offset::new(100., 0.), Offset::new(100., 0.)),
        ] {
            let actual = tree.element_local_to_global(leaf, local, None).unwrap();
            assert!(
                (actual.x - expect.x).abs() < 0.0001 && (actual.y - expect.y).abs() < 0.0001,
                "sample {sample}, point {local:?}: got {actual:?}, expected {expect:?}"
            );
        }
        assert_eq!(tree.element_with_key(&LEAF), Some(leaf));
    }
}

#[test]
fn curved_rotation_can_paint_a_zero_area_viewport() {
    use incular_animation::DoubleAnimation;
    use incular_widgets::RotationTransition;
    let drive = controller();
    drive.set_value(1.);
    let turn = RotationTransition::from_animation(
        DoubleAnimation::from(drive).curved(Curve::EaseOutElastic),
        Widget::box_(Size::new(100., 80.), Color::WHITE),
    )
    .with_key(TRANSITION);
    let mut tree = mount(Center::new(turn));
    frame(&mut tree, Constraints::tight(Size::ZERO));
    assert_eq!(bounds(&tree, &TRANSITION).size, Size::ZERO);
}
