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
    for command in list.commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop().unwrap();
            }
            PaintCommand::Rect { rect, color } => {
                assert!(
                    background.replace((*rect, *color)).is_none(),
                    "only one background"
                );
            }
            PaintCommand::GlyphRun { run, .. } if first_glyph.is_none() => {
                first_glyph = Some(transforms.last().unwrap().transform_point(run.origin));
            }
            _ => {}
        }
    }
    let (rect, color) = background.expect("painted error backdrop");
    (rect, color, first_glyph)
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
