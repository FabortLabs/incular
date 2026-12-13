use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::PaintCommand;
use incular_widgets::{ErrorWidget, Widget, internal::WidgetTree};

fn default_background() -> Color {
    if cfg!(debug_assertions) {
        Color::rgba(0x90, 0, 0, 0xf0)
    } else {
        Color::rgba(0xc0, 0xc0, 0xc0, 0xf0)
    }
}

fn paint(tree: &mut WidgetTree, size: Size) -> (Rect, Color, Option<Offset>) {
    tree.layout(Constraints::tight(size)).unwrap();
    let list = tree.paint();
    let mut transforms = vec![Transform::IDENTITY];
    let mut background = None;
    let mut first_glyph = None;
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop().unwrap();
            }
            PaintCommand::Rect { rect, color } => {
                assert!(
                    background
                        .replace((
                            *rect,
                            *color,
                            transforms.last().unwrap().transform_point(Offset::ZERO)
                        ))
                        .is_none(),
                    "only one background"
                );
            }
            PaintCommand::GlyphRun { run, .. } if first_glyph.is_none() => {
                first_glyph = Some(transforms.last().unwrap().transform_point(run.origin));
            }
            _ => {}
        }
    }
    let (rect, color, backdrop_origin) = background.expect("painted error backdrop");
    (
        rect,
        color,
        first_glyph.map(|origin| origin - backdrop_origin),
    )
}

#[test]
fn the_error_box_uses_conditional_insets_without_an_ambient_direction_or_theme() {
    let mut tree = WidgetTree::new();
    tree.mount(ErrorWidget::with_message("oops").into())
        .unwrap();
    let baseline = paint(&mut tree, Size::new(100., 100.)).2.unwrap();
    for (size, offset) in [
        (Size::new(800., 600.), Offset::new(64., 96.)),
        (Size::new(100., 600.), Offset::new(0., 96.)),
        (Size::new(800., 100.), Offset::new(64., 0.)),
        (Size::new(328., 100.), Offset::ZERO),
        (Size::new(329., 100.), Offset::new(64., 0.)),
    ] {
        let (rect, color, glyph) = paint(&mut tree, size);
        assert_eq!(rect, Rect::from_origin_size(Offset::ZERO, size));
        assert_eq!(color, default_background());
        assert_eq!(glyph.unwrap() - baseline, offset);
    }
}

#[test]
fn changing_a_mounted_error_style_repaints_and_empty_messages_only_fill() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(ErrorWidget::with_message("oops").into())
        .unwrap();
    let size = Size::new(800., 600.);
    let original = paint(&mut tree, size);
    let color = Color::rgba(0x11, 0x22, 0x33, 0xff);
    let changed = Widget::from(
        ErrorWidget::with_message("oops")
            .minimum_width(800.)
            .background_color(color),
    );
    tree.update(root, changed).unwrap();
    let updated = paint(&mut tree, size);
    assert_eq!(updated.0, original.0);
    assert_eq!(updated.1, color);
    assert_eq!(
        original.2.unwrap() - updated.2.unwrap(),
        Offset::new(64., 0.)
    );

    tree.update(root, ErrorWidget::new().into()).unwrap();
    let empty = paint(&mut tree, size);
    assert_eq!(empty, (original.0, default_background(), None));
    tree.layout(Constraints::at_most(f32::INFINITY, f32::INFINITY))
        .unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::new(100_000., 100_000.)));
}

#[cfg(panic = "unwind")]
#[test]
fn automatic_build_fallback_relayouts_in_place_and_reports_only_real_builds() {
    use std::{cell::RefCell, rc::Rc};

    use incular_core::FlutterError;
    use incular_widgets::{Builder, Center, SizedBox};

    let message = "pillow";
    let broken = Widget::from(Builder::new(move |_| panic!("{message}")));
    let scene = |width, height, key| {
        let box_widget = Widget::from(SizedBox::from_dimensions(
            width,
            height,
            Some(broken.clone()),
        ));
        let sized = if key {
            box_widget.with_key("replace error subtree")
        } else {
            box_widget
        };
        Center::new(sized).into()
    };
    let mut calibration = WidgetTree::new();
    calibration
        .mount(ErrorWidget::with_message(message).into())
        .unwrap();
    let glyph_origin = paint(&mut calibration, Size::new(100., 100.)).2.unwrap();
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            let mut tree = WidgetTree::new();
            let root = tree.mount(scene(Some(100.), None, false)).unwrap();
            let outer = Size::new(800., 600.);
            let (rect, color, glyph) = paint(&mut tree, outer);
            assert_eq!(
                rect,
                Rect::from_origin_size(Offset::ZERO, Size::new(100., 600.))
            );
            assert_eq!(color, default_background());
            assert_eq!(glyph, Some(glyph_origin + Offset::new(0., 96.)));
            assert_eq!(reports.borrow().as_slice(), ["pillow"]);

            for key in [false, true] {
                tree.update(root, scene(None, Some(100.), key)).unwrap();
                let (rect, color, glyph) = paint(&mut tree, outer);
                assert_eq!(
                    rect,
                    Rect::from_origin_size(Offset::ZERO, Size::new(800., 100.))
                );
                assert_eq!(color, default_background());
                assert_eq!(glyph, Some(glyph_origin + Offset::new(64., 0.)));
                assert_eq!(reports.borrow().len(), if key { 2 } else { 1 });
            }
            let _ = paint(&mut tree, outer);
            assert_eq!(reports.borrow().as_slice(), ["pillow", "pillow"]);
        },
    );
}
