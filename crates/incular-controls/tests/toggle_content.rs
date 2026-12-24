//! A toggle shows the content it was last given.
use incular_config::Constraints;
use incular_controls::{ControlThemeScope, ControlTheme, toggle::Toggle};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{Text, Widget, internal::WidgetTree};

fn toggle(pressed: bool, color: Color) -> Widget {
    ControlThemeScope::new(
        ControlTheme::light(),
        Toggle::new("Pin")
            .child(Text::new("Pin").color(color))
            .pressed(pressed),
    )
    .into()
}

fn text_colors(tree: &mut WidgetTree) -> Vec<Color> {
    tree.layout(Constraints::loose(Size::new(200.0, 60.0)))
        .expect("layout");
    tree.paint()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::GlyphRun { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn a_rebuilt_toggle_repaints_its_child_in_the_new_color() {
    let mut tree = WidgetTree::new();
    let id = tree.mount(toggle(false, Color::BLACK)).expect("mount");
    let before = text_colors(&mut tree);
    assert!(before.iter().all(|color| *color == Color::BLACK), "{before:?}");
    tree.update(id, toggle(true, Color::WHITE)).expect("update");
    let after = text_colors(&mut tree);
    assert!(!after.is_empty());
    assert!(after.iter().all(|color| *color == Color::WHITE), "{after:?}");
}
