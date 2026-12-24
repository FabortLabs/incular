//! `Text::color` wins over the color of the nearest `DefaultTextStyle`.
use incular_config::Constraints;
use incular_core::{Color, Size, TextDirection};
use incular_rendering::PaintCommand;
use incular_text::TextStyle;
use incular_widgets::{DefaultTextStyle, Directionality, Text, Widget, internal::WidgetTree};

fn painted(text: Text) -> Vec<Color> {
    let inherited = TextStyle::new().color(Color::rgba(9, 9, 9, 255));
    let themed = DefaultTextStyle::new(inherited, Widget::from(text));
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, themed).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 60.)))
        .expect("layout");
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn a_color_set_on_the_text_wins_over_the_inherited_one() {
    // White is also the color of a style that says nothing.
    for color in [Color::WHITE, Color::BLACK] {
        assert_eq!(painted(Text::new("Pin").color(color)), [color]);
    }
    assert_eq!(painted(Text::new("Pin")), [Color::rgba(9, 9, 9, 255)]);
}
