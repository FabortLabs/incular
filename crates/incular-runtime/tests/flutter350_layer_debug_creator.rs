#![cfg(debug_assertions)]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_image::ImageHandle;
use incular_rendering::{
    BlendMode, Brush, ColorFilter, GaussianBlur, GradientStops, LayerKind, LayerLink, LayerTree,
    RadialGradient, TileMode,
};
use incular_runtime::Runtime;
use incular_widgets::{
    BackdropFilter, ColorFiltered, CompositedTransformFollower, Directionality, ImageFiltered,
    Opacity, RawImage, ShaderMask, SizedBox, Stack, Widget, internal::ElementId,
};

fn scene(alpha: f32) -> Widget {
    let placeholder = || Widget::box_(Size::new(40., 30.), Color::WHITE);
    let red = Color::rgba(255, 0, 0, 255);
    let green = Color::rgba(0, 255, 0, 255);
    Directionality::new(
        TextDirection::Ltr,
        Stack::new([
            Widget::from(ColorFiltered::new(
                ColorFilter::blend(red, BlendMode::Color),
                placeholder(),
            ))
            .with_key("color"),
            Widget::from(Opacity::new(alpha, placeholder())).with_key("opacity"),
            Widget::from(ImageFiltered::blur(10., placeholder())).with_key("image_filter"),
            Widget::from(BackdropFilter::new(
                GaussianBlur::new(10., 10.),
                placeholder(),
            ))
            .with_key("backdrop"),
            Widget::from(ShaderMask::new(
                move |bounds: Rect| {
                    let mut shader = RadialGradient::new(
                        bounds.origin
                            + Offset::new(bounds.size.width / 2., bounds.size.height / 2.),
                        bounds.size.width.min(bounds.size.height) * 0.05,
                        GradientStops::even(&[red, green]),
                    );
                    shader.tile_mode = TileMode::Mirror;
                    Brush::RadialGradient(shader)
                },
                placeholder(),
            ))
            .with_key("mask"),
            Widget::from(CompositedTransformFollower::new(
                LayerLink::new(),
                SizedBox::shrink(),
            ))
            .with_key("follower"),
        ]),
    )
    .into()
}

fn creator(runtime: &Runtime, key: &str) -> (ElementId, incular_rendering::LayerId) {
    let tree = runtime.tree();
    let element = tree.element_with_key(&key.into()).unwrap();
    let layer = tree.render_compositing_layer(element).unwrap();
    let diagnostics = tree.compositor_layers().debug_creator(layer).unwrap();
    assert_eq!(diagnostics.tree_id, tree.tree_id());
    assert_eq!(tree.compositing_layer_creator(layer), Some(element));
    let expected = tree
        .with_element_context(element, |context| {
            context.current_widget().unwrap().debug_type_name()
        })
        .unwrap();
    assert_eq!(diagnostics.widget_type, expected);
    (element, layer)
}

#[test]
fn each_mounted_effect_layer_records_its_own_widget() {
    let mut runtime = Runtime::new(scene(0.9)).unwrap();
    let extent = Constraints::tight(Size::new(160., 120.));
    runtime.run_frame(extent).unwrap();

    let layers = [
        "color",
        "opacity",
        "image_filter",
        "backdrop",
        "mask",
        "follower",
    ]
    .map(|key| (key, creator(&runtime, key)));
    let tree = runtime.tree().compositor_layers();
    for (key, (_, id)) in layers {
        let kind = tree.layer(id).unwrap().0;
        assert!(
            matches!(
                (key, kind),
                ("color", LayerKind::ColorFilter { .. })
                    | ("opacity", LayerKind::Opacity { .. })
                    | ("image_filter", LayerKind::Blur { .. })
                    | ("backdrop", LayerKind::BackdropFilter { .. })
                    | ("mask", LayerKind::ShaderMask { .. })
                    | ("follower", LayerKind::Follower(_))
            ),
            "{key}: {kind:?}"
        );
    }
    for (index, (_, (element, layer))) in layers.iter().enumerate() {
        assert!(
            !layers[..index]
                .iter()
                .any(|(_, (old, old_layer))| old == element || old_layer == layer)
        );
    }

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(0.6)).unwrap();
    runtime.run_frame(extent).unwrap();
    assert_eq!(creator(&runtime, "opacity"), layers[1].1);
}

#[test]
fn a_new_layer_on_a_retained_image_is_labeled_and_retired_metadata_cannot_leak() {
    let image = ImageHandle::from_rgba8(1, 1, vec![255; 4]).unwrap();
    let widget = |tinted| {
        let mut image = RawImage::new().image(image.clone()).width(16.).height(16.);
        if tinted {
            image = image.color(Color::BLACK);
        }
        Widget::from(image).with_key("image")
    };
    let extent = Constraints::tight(Size::new(16., 16.));
    let mut runtime = Runtime::new(widget(false)).unwrap();
    runtime.run_frame(extent).unwrap();
    let id = runtime.tree().root().unwrap();
    assert!(runtime.tree().render_compositing_layer(id).is_none());
    runtime.schedule_update(id, widget(true)).unwrap();
    runtime.run_frame(extent).unwrap();
    let (retained, former) = creator(&runtime, "image");
    assert_eq!(retained, id);
    runtime.schedule_update(id, widget(false)).unwrap();
    runtime.run_frame(extent).unwrap();
    assert!(
        runtime
            .tree()
            .compositor_layers()
            .debug_creator(former)
            .is_none()
    );
    runtime.schedule_update(id, widget(true)).unwrap();
    runtime.run_frame(extent).unwrap();
    let (_, replacement) = creator(&runtime, "image");
    assert_ne!(replacement, former);
    assert!(runtime.tree().compositing_layer_creator(former).is_none());

    let mut standalone = LayerTree::new();
    let manually_allocated = standalone.create_opacity(0.5);
    assert!(standalone.debug_creator(manually_allocated).is_none());
}
