#![cfg(all(not(incular_d3d11), not(target_arch = "wasm32")))]

use super::*;
#[test]
fn first_fill_requires_exact_grid_opaque_non_srgb_format() {
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(64., 32.));
    let mut batches = Vec::new();
    append_rectangle(
        &mut batches,
        ClipState::Unbounded,
        RectangleInstance {
            rect,
            color: Color::rgba(47, 91, 183, 255),
        },
        1.,
    );
    assert!(first_opaque_fill(&batches, 1., 64, 32, wgpu::TextureFormat::Rgba8Unorm).is_some());
    assert!(first_opaque_fill(&batches, 1., 64, 32, wgpu::TextureFormat::Bgra8Unorm).is_some());
    assert!(first_opaque_fill(&batches, 1., 64, 32, wgpu::TextureFormat::Rgba8UnormSrgb).is_none());
    assert!(first_opaque_fill(&batches, 1., 64, 32, wgpu::TextureFormat::Bgra8UnormSrgb).is_none());
    assert!(first_opaque_fill(&batches, 1., 65, 32, wgpu::TextureFormat::Rgba8Unorm).is_none());
}
