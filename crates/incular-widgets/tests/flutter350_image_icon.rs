use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_image::{ImageError, ImageHandle, ImageProvider};
use incular_rendering::{BlendMode, ColorFilter, PaintCommand};
use incular_widgets::{
    Center, Directionality, IconTheme, ImageIcon, SizedBox, Widget,
    internal::{ElementId, WidgetTree},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct FixedImage(ImageHandle);

impl ImageProvider for FixedImage {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        Ok(self.0.clone())
    }
}

fn source() -> ImageHandle {
    let pixels = (0..100)
        .flat_map(|n| [n + 100, 90, 185, 32 + n])
        .collect::<Vec<u8>>();
    ImageHandle::from_rgba8(10, 10, pixels).expect("source")
}

fn mount(child: impl Into<Widget>) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Center::new(child)).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .expect("layout");
    let icon = tree
        .element_with_key(&"image icon".into())
        .expect("keyed icon");
    (tree, icon)
}

fn icon_widget(icon: ImageIcon) -> Widget {
    Widget::from(icon).with_key("image icon")
}

fn painted_icon(tree: &mut WidgetTree) -> (Option<ColorFilter>, Vec<(ImageHandle, Size)>) {
    let list = tree.paint();
    let filter = list.expanded().commands().iter().find_map(|op| match op {
        PaintCommand::PushColorFilter { filter, .. } => Some(filter.clone()),
        _ => None,
    });
    let images = list
        .expanded()
        .commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::Image {
                image, destination, ..
            } => Some((image.clone(), destination.size)),
            _ => None,
        })
        .collect();
    (filter, images)
}

fn src_in(color: Color) -> Option<ColorFilter> {
    Some(ColorFilter::blend(color, BlendMode::SrcIn))
}

#[test]
fn provider_icon_defaults_to_a_24_pixel_box_without_upscaling_its_image() {
    let source = source();
    let (mut tree, icon) = mount(icon_widget(ImageIcon::provider(FixedImage(source.clone()))));
    assert_eq!(tree.element_bounds(icon).unwrap().size, Size::new(24., 24.));
    assert_eq!(
        painted_icon(&mut tree),
        (src_in(Color::BLACK), vec![(source, Size::new(10., 10.))])
    );
}

#[test]
fn empty_icon_sizes_follow_explicit_theme_then_default_precedence() {
    for (explicit, theme, expected) in [
        (Some(96.), None, 96.),
        (None, Some(Some(36.)), 36.),
        (Some(48.), Some(Some(36.)), 48.),
        (None, Some(None), 24.),
    ] {
        let mut icon = ImageIcon::new(None);
        if let Some(explicit) = explicit {
            icon = icon.size(explicit);
        }
        let mut icon = icon_widget(icon);
        if let Some(theme) = theme {
            let mut scope = IconTheme::new(icon);
            if let Some(size) = theme {
                scope = scope.size(size);
            }
            icon = scope.into();
        }
        let (mut tree, icon) = mount(icon);
        assert_eq!(
            tree.element_bounds(icon).unwrap().size,
            Size::new(expected, expected)
        );
        assert_eq!(painted_icon(&mut tree), (None, vec![]));
    }
}

#[test]
fn image_icon_tint_uses_theme_opacity_and_original_colors_can_opt_out() {
    let blue = Color::rgba(0, 0, 255, 255);
    let source = source();
    for (theme_color, opacity, explicit_color, original, expected) in [
        (None, 0.5, None, false, src_in(Color::rgba(0, 0, 0, 128))),
        (Some(blue), 1., None, false, src_in(blue)),
        (Some(blue), 0.5, None, true, None),
        (
            Some(blue),
            0.5,
            Some(Color::rgba(255, 0, 0, 128)),
            false,
            src_in(Color::rgba(255, 0, 0, 64)),
        ),
    ] {
        let mut icon = ImageIcon::new(source.clone()).use_original_colors(original);
        if let Some(tint) = explicit_color {
            icon = icon.color(tint);
        }
        let mut scope = IconTheme::new(icon_widget(icon)).opacity(opacity);
        if let Some(color) = theme_color {
            scope = scope.color(color);
        }
        let (mut tree, _) = mount(scope);
        assert_eq!(
            painted_icon(&mut tree),
            (expected, vec![(source.clone(), Size::new(10., 10.))])
        );
    }
}

#[test]
fn semantic_label_survives_missing_image_and_inherits_text_direction() {
    for icon in [ImageIcon::new(None), ImageIcon::new(source())] {
        let (mut tree, _) = mount(IconTheme::new(icon_widget(icon.semantic_label("test"))));
        tree.update_semantics();
        let labels = tree
            .semantics()
            .iter()
            .filter_map(|(_, node)| {
                node.label
                    .as_deref()
                    .map(|label| (label, node.state.text_direction))
            })
            .collect::<Vec<_>>();
        assert_eq!(labels, [("test", Some(TextDirection::Ltr))]);
    }
}

#[cfg(debug_assertions)]
#[test]
fn explicit_tint_conflicts_with_preserving_original_colors() {
    assert!(
        std::panic::catch_unwind(|| ImageIcon::new(source())
            .color(Color::WHITE)
            .use_original_colors(true))
        .is_err()
    );
    assert!(
        std::panic::catch_unwind(|| ImageIcon::new(source())
            .use_original_colors(true)
            .color(Color::WHITE))
        .is_err()
    );
}

#[test]
fn a_tight_zero_area_image_icon_does_not_paint() {
    let (mut tree, icon) = mount(SizedBox::shrink().child(icon_widget(ImageIcon::new(source()))));
    assert_eq!(tree.element_bounds(icon).unwrap().size, Size::ZERO);
    let paint = tree.paint();
    assert!(paint.expanded().commands().iter().all(|op| match op {
        PaintCommand::Image { .. } => false,
        PaintCommand::PushColorFilter { bounds, .. } => bounds.size == Size::ZERO,
        _ => true,
    }));
}
