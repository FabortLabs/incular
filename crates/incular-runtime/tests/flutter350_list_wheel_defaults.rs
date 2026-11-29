use std::time::{Duration, Instant};

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{ClipCoverage, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    ColoredBox, Directionality, FixedExtentScrollController, ListWheelScrollView, SizedBox,
    WheelChildDelegate, WheelConfigError, WheelProjection, Widget, internal::Key,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const WHEEL: Key = Key::Value(9910);

fn wrap(wheel: ListWheelScrollView<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Widget::from(wheel).with_key(WHEEL)).into()
}

#[test]
fn wheel_paints_with_its_default_and_updated_clip_on_the_same_render_object() {
    let controller = FixedExtentScrollController::default();
    let scene = |clip, extent| {
        let mut wheel = ListWheelScrollView::new(
            controller.controller(),
            extent,
            WheelChildDelegate::children(vec![
                ColoredBox::new(Color::WHITE, SizedBox::expand()).into(),
            ]),
        );
        if let Some(clip) = clip {
            wheel.viewport_mut().set_rendering_policy(false, clip);
        }
        wrap(wheel)
    };
    let mut runtime = Runtime::new(scene(None, 2_000.)).unwrap();
    let viewport = Rect::from_origin_size(Offset::ZERO, SIZE);
    let clips = |display: &incular_rendering::DisplayList| {
        display
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } if *rect == viewport => {
                    Some(ClipCoverage::HardEdge)
                }
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } if rrect.rect == viewport => Some(*coverage),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let now = Instant::now();
    let first = runtime
        .run_frame_at(Constraints::tight(SIZE), now)
        .unwrap()
        .0;
    let element = runtime.tree().element_with_key(&WHEEL).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    assert_eq!(clips(&first), [ClipCoverage::HardEdge]);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(Some(Clip::AntiAlias), 2_000.))
        .unwrap();
    let second = runtime
        .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(16))
        .unwrap()
        .0;
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_eq!(clips(&second), [ClipCoverage::AntiAlias]);

    for (time, policy, extent, expected) in [
        (32, Some(Clip::None), 2_000., vec![]),
        (48, None, 50., vec![]),
        (64, None, 2_000., vec![ClipCoverage::HardEdge]),
    ] {
        runtime
            .schedule_update(root, scene(policy, extent))
            .unwrap();
        let paint = runtime
            .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(time))
            .unwrap()
            .0;
        assert_eq!(runtime.tree().render_id(element), Some(render));
        assert_eq!(clips(&paint), expected);
    }
}

#[test]
fn an_empty_wheel_still_has_the_full_viewport_geometry() {
    let controller = FixedExtentScrollController::default();
    let wheel = ListWheelScrollView::new(
        controller.controller(),
        50.,
        WheelChildDelegate::children(vec![]),
    );
    let mut runtime = Runtime::new(wrap(wheel)).unwrap();
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
    let element = runtime.tree().element_with_key(&WHEEL).unwrap();
    assert_eq!(
        runtime.tree().element_bounds(element),
        Some(Rect::from_origin_size(Offset::ZERO, SIZE))
    );
}

#[test]
fn wheel_rejects_nonpositive_projection_and_magnification_and_invalid_opacity() {
    assert_eq!(
        WheelProjection::try_new(-2., 0.003, 0., 1.),
        Err(WheelConfigError::InvalidDiameterRatio),
    );
    let mut wheel = ListWheelScrollView::<Widget>::new(
        FixedExtentScrollController::default().controller(),
        20.,
        WheelChildDelegate::children(vec![]),
    );
    assert_eq!(
        wheel.viewport_mut().try_set_magnifier(true, -1.),
        Err(WheelConfigError::InvalidMagnification)
    );
    for invalid in [-1., 2.] {
        assert_eq!(
            wheel
                .viewport_mut()
                .try_set_over_under_center_opacity(invalid),
            Err(WheelConfigError::InvalidOpacity)
        );
    }
    assert!(
        wheel
            .viewport_mut()
            .try_set_over_under_center_opacity(0.)
            .is_ok()
    );
    let mut runtime = Runtime::new(wrap(wheel)).unwrap();
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
}
