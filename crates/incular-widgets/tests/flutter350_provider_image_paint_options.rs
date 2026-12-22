use incular_animation::{AlwaysStoppedAnimation, DoubleAnimation};
use incular_config::Constraints;
use incular_core::{Color, Size, ValueNotifier, time::Instant};
use incular_rendering::{BlendMode, ColorFilter, DisplayList, PaintCommand};
use incular_widgets::{
    Image, Widget,
    internal::{ElementId, RenderKind, WidgetTree},
};

const TRANSPARENT: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_image_transparent.png"
);
const GREEN: Color = Color::rgba(0, 255, 0, 255);

fn find_image(tree: &WidgetTree, root: ElementId) -> ElementId {
    if matches!(
        tree.render_id(root)
            .and_then(|render| tree.render_object_kind(render)),
        Some(RenderKind::Image { .. })
    ) {
        return root;
    }
    let children = tree.children(root).unwrap();
    assert_eq!(children.len(), 1);
    find_image(tree, children[0])
}

fn frame(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::loose(Size::new(100.0, 100.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.try_paint().unwrap()
}

fn alpha_in_frame(display: &DisplayList) -> Option<f32> {
    display
        .expanded()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushImageOpacity { alpha } => Some(*alpha),
            _ => None,
        })
}

#[test]
fn flutter_memory_png_decodes_mounts_and_uses_the_native_image_command() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Image::memory(TRANSPARENT)
                .exclude_from_semantics(true)
                .into(),
        )
        .unwrap();
    let output = frame(&mut tree);
    let image = find_image(&tree, root);
    assert_eq!(tree.element_layout_size(image), Some(Size::new(1.0, 1.0)));
    assert!(output.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::Image { image, .. }
        if image.decoded().width() == 1 && image.decoded().height() == 1
            && image.decoded().pixels()[3] == 0
    )));
}

#[test]
fn format_independent_color_and_clear_mode_reach_the_retained_image_filter() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Image::memory(TRANSPARENT)
                .color(GREEN)
                .color_blend_mode(BlendMode::Clear)
                .into(),
        )
        .unwrap();
    let output = frame(&mut tree);
    assert!(output.expanded().commands().iter().any(|command| matches!(
        command, PaintCommand::PushImageColorFilter { filter }
            if **filter == ColorFilter::blend(GREEN, BlendMode::Clear)
    )));
    assert_eq!(
        tree.element_layout_size(find_image(&tree, root)),
        Some(Size::new(1.0, 1.0))
    );
}

#[test]
fn constant_and_live_opacity_affect_only_paint_and_keep_the_decoded_image() {
    let mut tree = WidgetTree::new();
    let still: Widget = Image::memory(TRANSPARENT)
        .opacity(AlwaysStoppedAnimation(0.5))
        .into();
    let root = tree.mount(still).unwrap();
    assert_eq!(alpha_in_frame(&frame(&mut tree)), Some(0.5));

    let source = ValueNotifier::new(0.25);
    let live = DoubleAnimation::from_value_listenable(source.clone());
    tree.update(root, Image::memory(TRANSPARENT).opacity(live).into())
        .unwrap();
    let output = frame(&mut tree);
    assert_eq!(alpha_in_frame(&output), Some(0.25));
    let image_id = |display: &DisplayList| {
        display
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::Image { image, .. } => Some(image.id()),
                _ => None,
            })
            .unwrap()
    };
    let original_texture = image_id(&output);
    let retained = find_image(&tree, root);
    let original_layouts = tree.diagnostics().layouts;
    assert!(source.set_value(0.75));
    let output = frame(&mut tree);
    assert_eq!(alpha_in_frame(&output), Some(0.75));
    assert_eq!(image_id(&output), original_texture);
    assert_eq!(find_image(&tree, root), retained);
    assert_eq!(tree.diagnostics().layouts, original_layouts);
    assert_eq!(
        tree.element_layout_size(retained),
        Some(Size::new(1.0, 1.0))
    );
    assert!(source.set_value(1.0));
    let output = frame(&mut tree);
    assert!(matches!(alpha_in_frame(&output), None | Some(1.0)));
    assert_eq!(image_id(&output), original_texture);
    assert_eq!(tree.diagnostics().layouts, original_layouts);
}
