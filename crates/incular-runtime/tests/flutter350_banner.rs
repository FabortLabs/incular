//! Native retained diagnostic banner geometry in pinned Flutter 3.50.0.

use std::{f32::consts::FRAC_PI_4, time::Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Banner, BannerLocation, CheckedModeBanner, Directionality, Widget, internal::Key,
};

const INK: Color = Color::rgba(183, 28, 28, 160);

fn render(widget: impl Into<Widget>, size: Size) -> DisplayList {
    Runtime::new(widget.into())
        .unwrap()
        .run_frame_at(Constraints::tight(size), Instant::now())
        .unwrap()
        .0
}

fn banner_rect() -> Rect {
    Rect::from_origin_size(Offset::new(-40., 28.), Size::new(80., 12.))
}

fn corner_geometry(list: &DisplayList) -> (Offset, Transform) {
    let commands = list.commands();
    let fill = commands.iter().position(
        |item| matches!(item, PaintCommand::Rect { rect, color } if *color == INK && *rect == banner_rect())
    ).expect("the Flutter-size filled rectangle");
    let [
        PaintCommand::PushTransform {
            transform: translate,
        },
        PaintCommand::PushTransform { transform: rotate },
    ] = &commands[fill - 2..fill]
    else {
        panic!("expected retained corner translation followed by 45-degree rotation");
    };
    assert!(translate.is_translation());
    (translate.translation_offset(), *rotate)
}

#[test]
fn each_corner_uses_layout_direction_not_message_direction() {
    use BannerLocation::{BottomEnd, BottomStart, TopEnd, TopStart};
    use TextDirection::{Ltr, Rtl};

    let size = Size::new(1000., 1000.);
    let near = 40. + 12. * std::f32::consts::FRAC_1_SQRT_2;
    let far = 1000. - near;
    for (location, layout, x, y, sign) in [
        (TopStart, Ltr, 0., 0., -1.),
        (TopStart, Rtl, 1000., 0., 1.),
        (TopEnd, Ltr, 1000., 0., 1.),
        (TopEnd, Rtl, 0., 0., -1.),
        (BottomStart, Ltr, near, far, 1.),
        (BottomStart, Rtl, far, far, -1.),
        (BottomEnd, Ltr, far, far, -1.),
        (BottomEnd, Rtl, near, far, 1.),
    ] {
        for direction in [Ltr, Rtl] {
            let display = render(
                Banner::new("foo", location)
                    .layout_direction(layout)
                    .text_direction(direction),
                size,
            );
            let (origin, rotation) = corner_geometry(&display);
            assert_eq!(origin, Offset::new(x, y), "{location:?} {layout:?}");
            assert_eq!(rotation, Transform::rotation(sign * FRAC_PI_4));
        }
    }
}

#[test]
fn bare_and_checked_banners_accept_zero_area() {
    let root = Key::Value(1450);
    for banner in [
        Widget::from(
            Banner::new("X", BannerLocation::BottomEnd)
                .layout_direction(TextDirection::Ltr)
                .text_direction(TextDirection::Ltr),
        ),
        CheckedModeBanner::new(incular_widgets::Text::new("X")).into(),
    ] {
        let mut runtime = Runtime::new(
            Directionality::new(TextDirection::Ltr, banner.with_key(root.clone())).into(),
        )
        .unwrap();
        runtime
            .run_frame_at(Constraints::tight(Size::ZERO), Instant::now())
            .unwrap();
        let tree = runtime.tree();
        let id = tree.element_with_key(&root).unwrap();
        assert_eq!(tree.element_bounds(id).unwrap().size, Size::ZERO);
    }
}
