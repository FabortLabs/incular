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
    let list = list.expanded();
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

fn assert_independent_shadow(list: &DisplayList, ink: Color, sigma: f32, banner_fill: bool) {
    use incular_rendering::BlurProfile;
    let list = list.expanded();
    let entries = list.commands();
    let blur_index = entries
        .iter()
        .enumerate()
        .find_map(|(index, item)| {
            let PaintCommand::PushBlur { blur, profile, .. } = item else {
                return None;
            };
            assert!((blur.sigma_x - sigma).abs() < 0.0001);
            assert!((blur.sigma_y - sigma).abs() < 0.0001);
            // A rotated mask is not eligible for a device-axis rectangle fast path.
            assert_eq!(*profile, BlurProfile::Gaussian);
            Some(index)
        })
        .expect("independent rectangle mask filter");
    let end = blur_index
        + 1
        + entries[blur_index + 1..]
            .iter()
            .position(|item| matches!(item, PaintCommand::PopEffect))
            .expect("mask blur is closed");
    let [
        PaintCommand::PushTransform { transform },
        PaintCommand::Rect { rect, color },
        PaintCommand::PopTransform,
    ] = &entries[blur_index + 1..end]
    else {
        panic!("the blur source must contain one colored rectangle and no text");
    };
    assert_eq!((*rect, *color), (banner_rect(), ink));
    assert_eq!(
        *transform,
        Transform::translation(Offset::new(800., 0.)).then(Transform::rotation(FRAC_PI_4)),
    );
    assert_eq!(entries[end + 1..].iter().any(
        |item| matches!(item, PaintCommand::Rect { rect, color } if *rect == banner_rect() && *color == INK)
    ), banner_fill);
    assert!(entries[end + 1..].iter().any(
        |item| matches!(item, PaintCommand::GlyphRun { color, .. } if *color == Color::WHITE)
    ));
}

#[test]
fn the_default_banner_and_widgets_app_use_the_same_separate_shadow() {
    use incular_widgets::WidgetsApp;
    let size = Size::new(800., 600.);
    let wrappers = [
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Banner::new("Hello", BannerLocation::TopEnd),
        )),
        WidgetsApp::new(Widget::box_(size, Color::WHITE)).into(),
    ];
    for wrapper in wrappers {
        let list = render(wrapper, size);
        assert_independent_shadow(&list, Color::rgba(0, 0, 0, 127), 6. * 0.57735 + 0.5, true);
    }
    let application = WidgetsApp::new(Widget::box_(size, Color::WHITE)).checked_mode_banner(false);
    let list = render(application, size);
    assert!(
        !list
            .expanded()
            .commands()
            .iter()
            .any(|item| matches!(item, PaintCommand::Rect { color, .. } if *color == INK))
    );
}

#[test]
fn the_shadow_does_not_depend_on_fill_opacity_or_box_offset_and_spread() {
    use incular_widgets::BoxShadow;
    let ink = Color::rgba(0, 128, 0, 255);
    let size = Size::new(800., 600.);
    for fill in [INK, Color::TRANSPARENT] {
        let list = render(
            Directionality::new(
                TextDirection::Ltr,
                Banner::new("Shadow banner", BannerLocation::TopEnd)
                    .color(fill)
                    .shadow(BoxShadow::new(ink, Offset::new(13., -7.), 8., 22.)),
            ),
            size,
        );
        assert_independent_shadow(&list, ink, 8. * 0.57735 + 0.5, fill == INK);
    }
}

#[test]
fn the_banner_mask_has_the_same_owned_layer_lifetime_as_its_banner() {
    use incular_widgets::{BlurStyle, BoxShadow};
    let size = Size::new(800., 600.);
    let view = Constraints::tight(size);
    let at = Instant::now();
    let blank = || Widget::box_(size, Color::WHITE);
    let scene = |child| Widget::from(Directionality::new(TextDirection::Ltr, child));
    let mut runtime = Runtime::new(scene(blank())).unwrap();
    runtime.run_frame_at(view, at).unwrap();
    let baseline = runtime.tree().compositor_diagnostics().layers;

    for style in [
        BlurStyle::Normal,
        BlurStyle::Solid,
        BlurStyle::Outer,
        BlurStyle::Inner,
    ] {
        let mut shadow = BoxShadow::new(Color::rgba(0, 128, 0, 113), Offset::ZERO, 8., 0.);
        shadow.blur_style = style;
        let banner: Widget = Banner::new("Hello", BannerLocation::TopEnd)
            .text_direction(TextDirection::Ltr)
            .layout_direction(TextDirection::Ltr)
            .shadow(shadow)
            .child(blank())
            .into();
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, scene(banner)).unwrap();
        let (list, _) = runtime.run_frame_at(view, at).unwrap();
        assert!(runtime.tree().compositor_diagnostics().layers > baseline);
        assert_eq!(
            list.expanded()
                .commands()
                .iter()
                .filter(|item| matches!(item, PaintCommand::PushBlur { .. }))
                .count(),
            1
        );
        let expected = match style {
            BlurStyle::Outer => Some(incular_rendering::BlendMode::DstOut),
            BlurStyle::Inner => Some(incular_rendering::BlendMode::SrcIn),
            _ => None,
        };
        if let Some(expected) = expected {
            assert!(list.expanded().commands().iter().any(
                |item| matches!(item, PaintCommand::PushBlend { mode, .. } if *mode == expected)
            ));
        }
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, scene(blank())).unwrap();
        let (list, _) = runtime.run_frame_at(view, at).unwrap();
        assert!(
            !list
                .expanded()
                .commands()
                .iter()
                .any(|item| matches!(item, PaintCommand::PushBlur { .. }))
        );
        assert_eq!(runtime.tree().compositor_diagnostics().layers, baseline);
    }
}

#[test]
fn the_pinned_test_face_centers_the_banner_paragraph_at_the_reference_offset() {
    use incular_text::TextEngine;
    use incular_widgets::internal::WidgetTree;
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let mut engine = TextEngine::with_system_fonts(false);
    const FAMILY: &str = "Pinned Flutter test face for banner";
    assert!(engine.register_font_bytes_as(FAMILY, std::fs::read(font).unwrap()));
    let mut tree = WidgetTree::with_text_engine(engine);
    let banner = Banner::new("Hello", BannerLocation::TopEnd);
    let style = banner.text_style_value().clone().font_family(FAMILY);
    let root = Directionality::new(TextDirection::Ltr, banner.text_style(style));
    tree.mount(root.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let display = tree.paint();
    let text_offset = display
        .expanded()
        .commands()
        .windows(2)
        .find_map(|commands| match commands {
            [
                PaintCommand::PushTransform { transform },
                PaintCommand::GlyphRun { color, .. },
            ] if *color == Color::WHITE => Some(transform.translation_offset()),
            _ => None,
        })
        .unwrap();
    assert_eq!(text_offset, Offset::new(-40., 29.));
}
