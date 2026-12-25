//! The default slider's size and picture.
use incular_config::{Constraints, TextDirection};
use incular_controls::{ControlTheme, slider::Root as Slider};
use incular_core::{Rect, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{Directionality, IntrinsicHeight, Row, Widget, internal::WidgetTree};

/// The track, the part of it that is filled, and the thumb.
fn painted(widget: Widget, constraints: Constraints) -> Vec<Rect> {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
        .expect("mount slider");
    tree.layout(constraints).expect("layout");
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::RRect { rrect, .. } => Some(rrect.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn a_slider_is_as_long_as_its_parent_lets_it_be() {
    let theme = ControlTheme::light();
    let slider = || Slider::new().value(0.5);
    let loose = Constraints::loose(Size::new(400.0, 300.0));
    let widths = |rects: Vec<Rect>| (rects[0].size.width, rects[1].size.width);

    assert_eq!(
        widths(painted(slider().build(&theme), loose)),
        (400.0, 200.0)
    );
    assert_eq!(
        widths(painted(slider().track_extent(100.0).build(&theme), loose)),
        (100.0, 50.0)
    );
    // Nothing bounds a child of a row: `_minPreferredTrackWidth`.
    assert_eq!(
        widths(painted(Row::new([slider().build(&theme)]).into(), loose)),
        (144.0, 72.0)
    );
    // A box that asks for the slider's own height gets it.
    assert_eq!(
        widths(painted(
            IntrinsicHeight::new(slider().build(&theme)).into(),
            loose
        )),
        (400.0, 200.0)
    );
    let vertical = painted(slider().vertical().build(&theme), loose);
    assert_eq!(vertical[0].size.height, 300.0);
    assert_eq!(vertical[1].origin.y, 150.0, "it fills from the bottom");
}

#[test]
fn no_clip_cuts_into_the_thumb() {
    let theme = ControlTheme::light();
    let thumb = theme.slider.thumb_size;
    for value in [0.0, 0.5, 1.0] {
        let mut tree = WidgetTree::new();
        tree.mount(Slider::new().value(value).build(&theme))
            .expect("mount slider");
        tree.layout(Constraints::loose(Size::new(400.0, 100.0)))
            .expect("layout");
        let list = tree.paint().expanded();
        assert!(list.commands().iter().any(|command| matches!(
            command,
            PaintCommand::RRect { rrect, .. } if rrect.rect.size == Size::new(thumb, thumb)
        )));
        for command in list.commands() {
            if let PaintCommand::PushClip { rect, .. } = command {
                assert!(rect.size.height >= thumb, "{command:?}");
            }
        }
    }
}
