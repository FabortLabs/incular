//! The thumb of a slider is thicker than its track and shows whole.
use incular_config::Constraints;
use incular_controls::{ControlTheme, slider::Root as Slider};
use incular_core::Size;
use incular_rendering::PaintCommand;
use incular_widgets::internal::WidgetTree;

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
