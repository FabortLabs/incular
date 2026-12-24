//! A clip stays soft in a scene that reads the destination, also when it sits
//! inside a shared picture, unless the read happens inside the clip.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, ClipCoverage, DisplayList, LayerTree, PaintCommand, RRect};
use incular_wgpu::WgpuRenderer;

fn frame() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(40., 40.))
}

fn clipped_square() -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushClipRRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(4., 4.), Size::new(20., 20.)),
            6.,
        ),
        coverage: ClipCoverage::AntiAlias,
        isolation: None,
    });
    list.push(PaintCommand::Rect {
        rect: frame(),
        color: Color::WHITE,
    });
    list.push(PaintCommand::PopClip);
    list
}

fn square(color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(20., 20.), Size::new(16., 16.)),
        color,
    });
    list
}

/// Where a multiply blend goes, which reads the destination.
#[derive(Clone, Copy, PartialEq)]
enum Blend {
    Nowhere,
    AfterTheClip,
    InsideAClip,
}

/// Renders the clipped picture with such a blend, and returns how many
/// stencil masks the frame drew.
fn stencil_masks(gpu: &mut WgpuRenderer, place: Blend) -> u64 {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let clipped = tree.create_picture(clipped_square(), frame());
    let mut children = vec![clipped];
    if place != Blend::Nowhere {
        let blend = tree.create_blend(BlendMode::Multiply);
        let content = tree.create_picture(square(Color::rgba(0, 128, 255, 255)), frame());
        tree.set_children(blend, vec![content]);
        children.push(if place == Blend::InsideAClip {
            let clip = tree.create_clip_rrect(RRect::uniform(frame(), 6.));
            tree.set_children(clip, vec![blend]);
            clip
        } else {
            blend
        });
    }
    tree.set_children(root, children);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, frame(), 1.)
        .unwrap();
    assert!(
        scene.display_list().has_pictures(),
        "the clip must reach the renderer inside a shared picture"
    );
    let before = gpu.counters().stencil_mask_draws;
    gpu.capture_layer_image(&scene).unwrap();
    gpu.counters().stencil_mask_draws - before
}

#[test]
fn only_a_clip_around_a_destination_effect_is_hard() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for picture destination clips: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    assert_eq!(
        stencil_masks(&mut gpu, Blend::Nowhere),
        0,
        "an anti-aliased clip is analytic when nothing reads the destination"
    );
    assert_eq!(
        stencil_masks(&mut gpu, Blend::AfterTheClip),
        0,
        "a blend after the clip leaves its edges soft"
    );
    assert!(
        stencil_masks(&mut gpu, Blend::InsideAClip) > 0,
        "the blend inside cannot apply a soft mask"
    );
}
