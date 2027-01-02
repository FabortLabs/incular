use super::*;
use incular_rendering::LayerTree;

fn scene(ratio: f64, color: Color) -> LayerImageScene {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(32., 16.));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect { rect, color });
    let picture = tree.create_picture(list, rect);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, rect, ratio)
        .unwrap()
}

#[test]
fn only_exact_opaque_non_srgb_source_is_proven() {
    let color = Color::rgba(10, 120, 200, 255);
    let valid = scene(1.5, color);
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
    ] {
        assert_eq!(uniform_layer_color(&valid, format, 8192), Some(color));
        assert_eq!(uniform_layer_color(&valid, format, 16), None);
        assert_eq!(uniform_layer_color(&scene(1.1, color), format, 8192), None);
        assert_eq!(
            uniform_layer_color(&scene(1., Color::TRANSPARENT), format, 8192),
            None
        );
    }
    for format in [
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba16Float,
    ] {
        assert_eq!(uniform_layer_color(&valid, format, 8192), None);
    }
}
