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

fn card(color: Color, radius: f32, shift: f32, clip: bool) -> DisplayList {
    let mut list = DisplayList::new();
    if clip {
        list.push(PaintCommand::PushClip {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(48., 70.)),
        });
    }
    if shift != 0. {
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(shift, 0.)),
        });
    }
    let rect = Rect::from_origin_size(Offset::new(20.25, 28.5), Size::new(54., 42.));
    if radius == 0. {
        list.push(PaintCommand::Rect { rect, color });
    } else {
        list.push(PaintCommand::RRect {
            rrect: RRect::uniform(rect, radius),
            brush: Brush::Solid(color),
        });
    }
    if shift != 0. {
        list.push(PaintCommand::PopTransform);
    }
    if clip {
        list.push(PaintCommand::PopClip);
    }
    list
}

fn draw_card(gpu: &mut WgpuRenderer, list: &DisplayList, scale: f64) -> Vec<u8> {
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, scale).unwrap(),
        FrameOutcome::Presented(_)
    ));
    gpu.take_capture().unwrap().unwrap().rgba8
}

#[test]
fn recoloring_a_card_changes_its_face_without_blurring_its_shadow_again() {
    let (Some(mut gpu), Some(mut reference)) =
        (renderer("shadow reuse"), renderer("forced shadow"))
    else {
        return;
    };
    let mut tree = LayerTree::new();
    let effect = tree.create_drop_shadow(DropShadowEffect::new(
        Offset::new(5., 7.),
        3.,
        Color::rgba(30, 40, 50, 210),
    ));
    let leaf = tree.create_picture(card(Color::BLACK, 9., 0., false), frame());
    tree.set_children(effect, vec![leaf]);
    tree.set_root(effect);
    let scale = 1.5;
    let mut last = draw_card(&mut gpu, &tree.flatten(), scale);
    let before = gpu.counters();
    for i in 1..=16 {
        let color = Color::rgba(12 * i, 240 - i * 10, 15, 255);
        tree.update_picture(leaf, card(color, 9., 0., false), frame());
        let list = tree.flatten();
        let pixels = draw_card(&mut gpu, &list, scale);
        reference
            .shared_context()
            .trim_memory_pressure([&mut reference]);
        let fresh = draw_card(&mut reference, &list, scale);
        assert_same_pixels("RGB-only source edit", &pixels, &fresh);
        assert!(pixels != last);
        last = pixels;
    }
    let after = gpu.counters();
    let passes = after.blur_horizontal_passes - before.blur_horizontal_passes
        + after.blur_vertical_passes
        - before.blur_vertical_passes;
    eprintln!(
        "16 card recolors: {passes} Gaussian passes, {} source repaints",
        after.effect_source_rerenders - before.effect_source_rerenders
    );
    assert_eq!(
        after.effect_source_rerenders - before.effect_source_rerenders,
        16
    );
    assert_eq!(passes, 0);
    assert_eq!(
        after.drop_shadow_blur_reuses - before.drop_shadow_blur_reuses,
        16
    );
    for (alpha, radius, shift, clip) in [
        (125, 9., 0., false),
        (125, 1., 0., false),
        (125, 0., 0., false),
        (125, 0., 0.25, false),
        (125, 0., 0.25, true),
        (125, 9., 0., false),
    ] {
        tree.update_picture(
            leaf,
            card(Color::rgba(95, 111, 38, alpha), radius, shift, clip),
            frame(),
        );
        let list = tree.flatten();
        let misses = gpu.counters().blur_cache_misses;
        let pixels = draw_card(&mut gpu, &list, scale);
        reference
            .shared_context()
            .trim_memory_pressure([&mut reference]);
        assert_same_pixels(
            "different silhouette",
            &pixels,
            &draw_card(&mut reference, &list, scale),
        );
        assert_eq!(gpu.counters().blur_cache_misses, misses + 1);
    }

    // Repeating the exact silhouette still requires a cold blur after trim.
    let current = tree.flatten();
    let expected = draw_card(&mut gpu, &current, scale);
    let misses = gpu.counters().blur_cache_misses;
    assert!(gpu.shared_context().trim_memory_pressure([&mut gpu]));
    assert_same_pixels(
        "trimmed shadow",
        &expected,
        &draw_card(&mut gpu, &current, scale),
    );
    assert_eq!(gpu.counters().blur_cache_misses, misses + 1);

    // Neither extra paints nor arbitrary rotations can take the single-card
    // shortcut, even when the declared bounds and RGB-only edit look safe.
    for rotate in [true, false] {
        for color in [Color::BLACK, Color::WHITE] {
            let mut content = DisplayList::new();
            if rotate {
                content.push(PaintCommand::PushTransform {
                    transform: Transform::rotation(0.125),
                });
            }
            content.extend_from(&card(color, 9., 0., false));
            if rotate {
                content.push(PaintCommand::PopTransform);
            } else {
                content.extend_from(&swatch(Color::WHITE));
            }
            tree.update_picture(leaf, content, frame());
            let list = tree.flatten();
            let misses = gpu.counters().blur_cache_misses;
            let pixels = draw_card(&mut gpu, &list, scale);
            reference
                .shared_context()
                .trim_memory_pressure([&mut reference]);
            assert_same_pixels(
                "complex source",
                &pixels,
                &draw_card(&mut reference, &list, scale),
            );
            assert_eq!(gpu.counters().blur_cache_misses, misses + 1);
        }
    }
}
