//! Blurred drop shadows keep only coverage, one byte per texel.
//!
//! A shadow composite reads nothing but the alpha of its blurred source, so
//! the blur runs on single-channel targets. The oracle is a plain Gaussian
//! blur, which keeps every channel: a black shadow of a black silhouette
//! must paint exactly the pixels of that silhouette blurred, while its
//! retained result takes a quarter of the bytes.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    Brush, DisplayList, DropShadowEffect, GaussianBlur, LayerId, LayerTree, PaintCommand, RRect,
};
use incular_wgpu::{FrameOutcome, GpuCounters, WgpuRenderer};

const SIDE: u32 = 160;

fn frame() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(SIDE as f32, SIDE as f32))
}

fn renderer(name: &str) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(SIDE, SIDE));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for {name}: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// A card, a bar and a translucent dot: hard edges, rounded corners and a
/// coverage below one.
fn silhouette(color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::RRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(40., 40.), Size::new(60., 44.)),
            8.,
        ),
        brush: Brush::Solid(color),
    });
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(30., 100.), Size::new(96., 12.)),
        color,
    });
    list.push(PaintCommand::RRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(110., 36.), Size::new(18., 18.)),
            9.,
        ),
        brush: Brush::Solid(Color::rgba(
            color.red,
            color.green,
            color.blue,
            color.alpha / 2,
        )),
    });
    list
}

/// A scene of the silhouette under one effect layer, beside a swatch that
/// can change without touching the effect.
struct Scene {
    tree: LayerTree,
    swatch: LayerId,
}

impl Scene {
    fn new(effect: impl FnOnce(&mut LayerTree) -> LayerId) -> Self {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let effect = effect(&mut tree);
        let picture = tree.create_picture(silhouette(Color::BLACK), frame());
        tree.set_children(effect, vec![picture]);
        let swatch = tree.create_picture(swatch(Color::WHITE), frame());
        tree.set_children(root, vec![effect, swatch]);
        tree.set_root(root);
        Self { tree, swatch }
    }

    /// Repaints only the swatch.
    fn recolor_swatch(&mut self, color: Color) {
        self.tree
            .update_picture(self.swatch, swatch(color), frame());
    }

    fn render(&mut self, gpu: &mut WgpuRenderer) -> Frame {
        let list = self.tree.flatten();
        gpu.request_capture();
        assert!(matches!(
            gpu.render(&list, 1.).unwrap(),
            FrameOutcome::Presented(_)
        ));
        Frame {
            rgba8: gpu
                .take_capture()
                .expect("requested capture")
                .unwrap()
                .rgba8,
            counters: gpu.counters(),
        }
    }
}

fn swatch(color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(140., 140.), Size::new(10., 10.)),
        color,
    });
    list
}

struct Frame {
    rgba8: Vec<u8>,
    counters: GpuCounters,
}

fn shadow(sigma_x: f32, sigma_y: f32, color: Color) -> DropShadowEffect {
    DropShadowEffect::asymmetric(Offset::ZERO, sigma_x, sigma_y, color).shadow_only(true)
}

fn assert_same_pixels(name: &str, actual: &[u8], reference: &[u8]) {
    assert_eq!(actual.len(), reference.len(), "{name}: frame sizes");
    let differing = actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.as_chunks::<4>().0)
        .position(|(a, b)| a != b);
    if let Some(index) = differing {
        let (x, y) = (index % SIDE as usize, index / SIDE as usize);
        let pixel = |bytes: &[u8]| bytes[index * 4..index * 4 + 4].to_vec();
        panic!(
            "{name}: pixel ({x}, {y}) is {:?}, the reference {:?}",
            pixel(actual),
            pixel(reference)
        );
    }
}

/// Full-resolution kernels, downsampled kernels and one-axis blurs.
const SIGMAS: [(f32, f32); 6] = [
    (1.5, 1.5),
    (3., 3.),
    (8., 8.),
    (20., 20.),
    (0., 6.),
    (10., 2.),
];

#[test]
fn black_shadows_paint_the_blurred_black_silhouette() {
    // Each scene gets its own renderer: the trees share layer ids, and a
    // shadow must not be handed the blur's retained result.
    let fresh = || renderer("alpha shadow parity");
    for (sigma_x, sigma_y) in SIGMAS {
        let name = format!("sigma ({sigma_x}, {sigma_y})");
        let (Some(mut blur_gpu), Some(mut shadow_gpu)) = (fresh(), fresh()) else {
            return;
        };
        let reference = Scene::new(|tree| tree.create_blur(GaussianBlur::new(sigma_x, sigma_y)))
            .render(&mut blur_gpu);
        let shadowed =
            Scene::new(|tree| tree.create_drop_shadow(shadow(sigma_x, sigma_y, Color::BLACK)))
                .render(&mut shadow_gpu);
        assert!(
            reference
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0 && pixel[3] != 255),
            "{name}: the reference paints no blurred edge"
        );
        assert_same_pixels(&name, &shadowed.rgba8, &reference.rgba8);
    }
}

#[test]
fn a_retained_shadow_blur_takes_one_byte_per_texel() {
    let (Some(mut blur_gpu), Some(mut shadow_gpu)) = (
        renderer("alpha shadow bytes"),
        renderer("alpha shadow bytes"),
    ) else {
        return;
    };
    let blurred =
        Scene::new(|tree| tree.create_blur(GaussianBlur::uniform(8.))).render(&mut blur_gpu);
    let shadowed = Scene::new(|tree| tree.create_drop_shadow(shadow(8., 8., Color::BLACK)))
        .render(&mut shadow_gpu);
    let blur_bytes = blurred.counters.effect_cached_bytes;
    let shadow_bytes = shadowed.counters.effect_cached_bytes;
    assert!(blur_bytes > 0, "the blur retains its result");
    assert_eq!(shadow_bytes * 4, blur_bytes);
}

#[test]
fn a_tinted_shadow_reuses_its_retained_blur() {
    let Some(mut gpu) = renderer("alpha shadow reuse") else {
        return;
    };
    let tint = Color::rgba(220, 40, 80, 128);
    let mut scene = Scene::new(|tree| tree.create_drop_shadow(shadow(6., 6., tint)));
    let first = scene.render(&mut gpu);
    scene.recolor_swatch(Color::rgba(0, 0, 255, 255));
    let second = scene.render(&mut gpu);
    assert!(
        second.counters.drop_shadow_blur_reuses > first.counters.drop_shadow_blur_reuses,
        "the unchanged shadow reuses its blur"
    );
    // Everything but the swatch paints as before.
    let mask_swatch = |mut rgba8: Vec<u8>| {
        for y in 140..150 {
            for x in 140..150 {
                let at = (y * SIDE + x) as usize * 4;
                rgba8[at..at + 4].fill(0);
            }
        }
        rgba8
    };
    assert_same_pixels(
        "reused shadow",
        &mask_swatch(second.rgba8),
        &mask_swatch(first.rgba8.clone()),
    );
    let tinted = first
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .find(|pixel| pixel[3] > 32 && pixel[3] < 255)
        .expect("the shadow paints");
    assert!(
        tinted[0] > tinted[1] && tinted[0] > tinted[2],
        "the shadow takes its tint, not the silhouette's black: {tinted:?}"
    );
}
