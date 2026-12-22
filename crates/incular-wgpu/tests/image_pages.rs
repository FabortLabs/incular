//! Image tables and nearest-sampled icon strips must match independent image bindings exactly.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, ImageSampling, PaintCommand};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut gpu) => {
            gpu.resize(PhysicalSize::new(256, 128));
            Some(gpu)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for image pages: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn frame(gpu: &mut WgpuRenderer, list: &DisplayList) -> (Vec<u8>, u64, u64) {
    let before = gpu.counters();
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    let after = gpu.counters();
    (
        gpu.take_capture().unwrap().unwrap().rgba8,
        after.image_draw_calls - before.image_draw_calls,
        after.image_texture_uploads - before.image_texture_uploads,
    )
}

fn icon(seed: u8) -> ImageHandle {
    let pixels = (0..64u8)
        .flat_map(|i| [seed.wrapping_mul(7), i * 4, 255 - seed, 255 - i * 3])
        .collect::<Vec<_>>();
    ImageHandle::from_rgba8(8, 8, pixels).unwrap()
}

fn scene(images: &[ImageHandle], separate: bool, sampling: ImageSampling) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushClip {
        rect: Rect::from_origin_size(Offset::new(0.5, 1.), Size::new(252., 125.)),
    });
    for (i, image) in images.iter().enumerate() {
        if separate {
            // Distinct clip states outside this quad block both page
            // packing and table coalescing without changing its pixels.
            let left = if i % 2 == 1 { 2. } else { 0. };
            list.push(PaintCommand::PushClip {
                rect: Rect::from_origin_size(Offset::new(left, 0.), Size::new(256., 128.)),
            });
        }
        let origin = Offset::new((i % 8) as f32 * 30. + 0.25, (i / 8) as f32 * 15.);
        list.push(PaintCommand::Image {
            image: image.clone(),
            source: match i % 3 {
                0 => Rect::from_origin_size(Offset::ZERO, Size::new(8., 8.)),
                1 => Rect::from_origin_size(Offset::new(-1., -1.), Size::new(10., 10.)),
                _ => Rect::from_origin_size(Offset::new(1.5, 2.), Size::new(5., 3.)),
            },
            destination: Rect::from_origin_size(origin, Size::new(32., 17.)),
            sampling,
            is_anti_alias: i % 2 == 0,
            opacity: if i % 5 == 0 { 0.62 } else { 1. },
        });
        if separate {
            list.push(PaintCommand::PopClip);
        }
    }
    list.push(PaintCommand::PopClip);
    list
}

#[test]
fn nearest_pages_preserve_local_texel_coordinates_and_device_sharing() {
    let Some(mut gpu) = renderer() else { return };
    let Some(mut independent) = renderer() else {
        return;
    };
    let mut icons: Vec<_> = (0..64).map(icon).collect();
    let sampling = ImageSampling::Nearest;
    let actual = scene(&icons, false, sampling);
    let (expected, reference_draws, _) = frame(&mut independent, &scene(&icons, true, sampling));
    let (pixels, draws, uploads) = frame(&mut gpu, &actual);
    eprintln!("64 unique icons: {draws} draws, {uploads} uploads");
    assert_eq!(reference_draws, 64);
    assert!(pixels == expected && pixels.iter().any(|&byte| byte != 0));
    assert_eq!((draws, uploads), (1, 1));
    let shared = gpu.shared_context();
    let shared_id = shared.image_resource_identity(icons[0].id()).unwrap();
    assert!(
        icons
            .iter()
            .all(|i| shared.image_resource_identity(i.id()) == Some(shared_id))
    );
    assert_eq!(shared.diagnostics().shared_image_resources, 1);
    let mut second =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone())).unwrap();
    second.resize(PhysicalSize::new(256, 128));
    let (other, draws, uploads) = frame(&mut second, &actual);
    assert!(other == expected);
    assert_eq!((draws, uploads), (1, 0));
    icons.reverse();
    let reordered = scene(&icons, false, sampling);
    let (changed, draws, uploads) = frame(&mut gpu, &reordered);
    assert!(changed == frame(&mut independent, &scene(&icons, true, sampling)).0);
    assert_eq!((draws, uploads), (1, 0));
    icons[25] = icon(224);
    let replaced = scene(&icons, false, sampling);
    let (updated, draws, uploads) = frame(&mut gpu, &replaced);
    assert!(
        changed != updated && updated == frame(&mut independent, &scene(&icons, true, sampling)).0
    );
    assert_eq!((draws, uploads), (3, 1));
    assert!(shared.trim_memory_pressure([&mut gpu, &mut second]));
    assert!(shared.shared_memory_usage().is_empty());
    assert_eq!(shared.image_resource_identity(icons[0].id()), None);
    gpu.resize(PhysicalSize::new(274, 140));
    independent.resize(PhysicalSize::new(274, 140));
    let (restored, draws, uploads) = frame(&mut gpu, &replaced);
    assert!(restored == frame(&mut independent, &scene(&icons, true, sampling)).0);
    assert_eq!((draws, uploads), (1, 1));
    assert_ne!(
        shared.image_resource_identity(icons[0].id()).unwrap(),
        shared_id
    );
}

#[test]
fn page_budget_falls_back_then_releases_dead_sources() {
    let Some(mut gpu) = renderer() else { return };
    let shared = gpu.shared_context();
    let large = |seed| ImageHandle::from_rgba8(64, 64, [seed, 1, 91, 255].repeat(64 * 64)).unwrap();
    let icons: Vec<_> = (0..128).map(large).collect();
    let sampling = ImageSampling::Nearest;
    for group in icons.as_chunks::<16>().0 {
        let (_, draws, uploads) = frame(&mut gpu, &scene(group, false, sampling));
        assert_eq!((draws, uploads), (1, 1));
    }
    let usage = shared.shared_memory_usage();
    let pages = usage.iter().find(|e| e.name == "Image textures").unwrap();
    assert_eq!((pages.count, pages.bytes), (8, 2 * 1024 * 1024));
    let more: Vec<_> = (128..136).map(large).collect();
    let (actual, draws, uploads) = frame(&mut gpu, &scene(&more, false, sampling));
    assert_eq!((draws, uploads), (1, 8));
    assert!(actual == frame(&mut gpu, &scene(&more, true, sampling)).0);
    let first = icons[0].downgrade();
    drop(icons);
    drop(more);
    assert!(first.is_dropped());
    frame(&mut gpu, &DisplayList::new());
    let usage = shared.shared_memory_usage();
    eprintln!("After dropping icons: {usage:?}");
    assert!(usage.iter().all(|e| e.name != "Image textures"));
    let next: Vec<_> = (0..8).map(icon).collect();
    let (_, draws, uploads) = frame(&mut gpu, &scene(&next, false, sampling));
    assert_eq!((draws, uploads), (1, 1));
}

#[test]
fn repeated_icons_and_non_nearest_sampling_keep_their_pixel_rules() {
    let Some(mut gpu) = renderer() else { return };
    let Some(mut reference) = renderer() else {
        return;
    };
    let unique: Vec<_> = (0..8).map(icon).collect();
    let icons: Vec<_> = unique.iter().cycle().take(32).cloned().collect();
    for sampling in [
        ImageSampling::Nearest,
        ImageSampling::Linear,
        ImageSampling::LinearClamped,
        ImageSampling::LinearPrecise,
        ImageSampling::MatrixCubic,
    ] {
        let (pixels, draws, _) = frame(&mut gpu, &scene(&icons, false, sampling));
        let expected = frame(&mut reference, &scene(&icons, true, sampling)).0;
        assert!(pixels == expected, "{sampling:?}");
        if matches!(
            sampling,
            ImageSampling::MatrixCubic | ImageSampling::LinearPrecise
        ) {
            assert!(draws >= 8);
        } else {
            assert_eq!(draws, 1);
        }
    }
}

#[test]
fn tinted_sprites_and_hidden_runs_delimit_pages_between_pictures() {
    use incular_core::Color;
    use incular_rendering::{BlendMode, LayerTree};
    let Some(mut gpu) = renderer() else { return };
    let Some(mut independent) = renderer() else {
        return;
    };
    let icons: Vec<_> = (0..34).map(icon).collect();
    let build = |separate: bool| {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let mut pictures = Vec::new();
        for (picture, images) in icons.as_chunks::<17>().0.iter().enumerate() {
            let mut list = DisplayList::new();
            for (i, image) in images.iter().enumerate() {
                if i == 9 {
                    // The first picture is empty during lowering (disjoint
                    // clips); the second is culled later by the GPU scissor.
                    if picture == 0 {
                        list.push(PaintCommand::PushClip {
                            rect: Rect::from_origin_size(Offset::new(40., 40.), Size::new(8., 8.)),
                        });
                    }
                    list.push(PaintCommand::PushClip {
                        rect: Rect::from_origin_size(Offset::ZERO, Size::ZERO),
                    });
                }
                if i == 13 {
                    if picture == 0 {
                        list.push(PaintCommand::PopClip);
                    }
                    list.push(PaintCommand::PopClip);
                }
                if separate {
                    list.push(PaintCommand::PushTransform {
                        transform: Transform::IDENTITY,
                    });
                }
                let source = Rect::from_origin_size(Offset::ZERO, Size::new(8., 8.));
                let destination = Rect::from_origin_size(
                    Offset::new(i as f32 * 14., picture as f32 * 40.),
                    Size::new(16., 30.),
                );
                let sampling = ImageSampling::Nearest;
                list.push(if i == 4 {
                    PaintCommand::TintedAtlasSprite {
                        image: image.clone(),
                        source,
                        destination,
                        sampling,
                        opacity: 0.8,
                        color: Color::rgba(120, 70, 250, 255),
                        mode: BlendMode::SrcIn,
                    }
                } else {
                    PaintCommand::Image {
                        image: image.clone(),
                        source,
                        destination,
                        sampling,
                        is_anti_alias: false,
                        opacity: 1.,
                    }
                });
                if separate {
                    list.push(PaintCommand::PopTransform);
                }
            }
            pictures.push(tree.create_picture(
                list,
                Rect::from_origin_size(Offset::ZERO, Size::new(256., 128.)),
            ));
        }
        tree.set_children(root, pictures);
        tree.set_root(root);
        tree.flatten()
    };
    let actual = build(false);
    let expected = frame(&mut independent, &build(true)).0;
    let (pixels, draws, uploads) = frame(&mut gpu, &actual);
    assert!(pixels == expected);
    // Three visible pages and one separate tinted sprite per picture;
    // only the late scissor cull uploads its hidden page.
    assert_eq!((draws, uploads), (8, 9));
    let shared = gpu.shared_context();
    for (index, images) in icons.as_chunks::<17>().0.iter().enumerate() {
        assert!(
            images[9..13]
                .iter()
                .all(|i| shared.image_resource_identity(i.id()).is_some() == (index == 1))
        );
    }
    let (warm, _, uploads) = frame(&mut gpu, &actual);
    assert!(warm == expected);
    assert_eq!(uploads, 0);
}

fn mixed(images: &[ImageHandle], separate: bool) -> DisplayList {
    let mut list = DisplayList::new();
    for (i, image) in images.iter().enumerate() {
        // Different scissors beyond all destinations force independent draws.
        if separate {
            list.push(PaintCommand::PushClip {
                rect: Rect::from_origin_size(Offset::ZERO, Size::new(248. + (i % 2) as f32, 125.)),
            });
        }
        let sampling = [
            ImageSampling::Linear,
            ImageSampling::Nearest,
            ImageSampling::LinearClamped,
        ][i % 3];
        let origin = Offset::new(1.25 + (i % 8) as f32 * 28., 1.5 + (i / 8) as f32 * 13.);
        list.push(PaintCommand::Image {
            image: image.clone(),
            sampling,
            source: Rect::from_origin_size(Offset::new(0.5, 1.), Size::new(8., 7.)),
            destination: Rect::from_origin_size(origin, Size::new(37., 19.)),
            is_anti_alias: i % 2 == 0,
            opacity: 0.72,
        });
        if separate {
            list.push(PaintCommand::PopClip);
        }
    }
    list
}
fn varied(i: u8) -> ImageHandle {
    let w = 11 + u32::from(i);
    let h = 9 + u32::from(i % 5);
    ImageHandle::from_rgba8(
        w,
        h,
        (0..w * h)
            .flat_map(|n| {
                [
                    i.wrapping_mul(17),
                    n as u8,
                    (n as u8).wrapping_mul(7),
                    255 - (n % 200) as u8,
                ]
            })
            .collect::<Vec<_>>(),
    )
    .unwrap()
}

#[test]
fn heterogeneous_images_share_descriptors_not_pixels() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let images: Vec<_> = (0..64).map(varied).collect();
    let list = mixed(&images, false);
    let (actual, draws, uploads) = frame(&mut gpu, &list);
    let cold = gpu.counters();
    assert_eq!((draws, cold.image_binds, uploads), (8, 8, 64));
    assert_eq!(cold.image_table_creations, 8);
    assert_eq!(cold.indexed_image_draws + cold.fixed_image_draws, 8);
    if std::env::var_os("INCULAR_GPU_DISABLE_BINDING_ARRAYS").is_some() {
        assert_eq!(cold.fixed_image_draws, 8);
    }
    eprintln!(
        "64 textures: {} indexed draws, {} static draws",
        cold.indexed_image_draws, cold.fixed_image_draws
    );
    let (warm, draws2, uploads2) = frame(&mut gpu, &list);
    assert_eq!((draws2, uploads2), (8, 0));
    assert_eq!(
        gpu.counters().image_table_creations,
        cold.image_table_creations
    );
    let (reference, reference_draws, _) = frame(&mut gpu, &mixed(&images, true));
    assert_eq!(reference_draws, 64);
    assert!(actual == reference && actual == warm && actual.iter().any(|&v| v != 0));
}

#[test]
fn replacement_and_pressure_release_every_descriptor_generation() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let shared = gpu.shared_context();
    let mut second =
        pollster::block_on(WgpuRenderer::new_headless_with_shared(shared.clone())).unwrap();
    second.resize(PhysicalSize::new(256, 128));
    let mut images: Vec<_> = (0..7).map(varied).collect();
    let first = frame(&mut gpu, &mixed(&images, false)).0;
    let (other, draws, uploads) = frame(&mut second, &mixed(&images, false));
    assert!(other == first);
    assert_eq!((draws, uploads), (1, 0));
    let old = images[3].downgrade();
    images[3] = varied(89);
    assert!(old.is_dropped());
    let (changed, draws, uploads) = frame(&mut gpu, &mixed(&images, false));
    assert_eq!((draws, uploads), (1, 1));
    assert!(changed != first && changed == frame(&mut second, &mixed(&images, true)).0);
    assert_eq!(second.counters().local_image_tables, 0);
    assert_eq!(gpu.counters().local_image_tables, 1);
    assert!(shared.trim_memory_pressure([&mut gpu, &mut second]));
    assert_eq!(gpu.counters().local_image_tables, 0);
    assert!(shared.shared_memory_usage().is_empty());
    let (after, draws, uploads) = frame(&mut gpu, &mixed(&images, false));
    assert!(changed == after);
    assert_eq!((draws, uploads), (1, 7));
    images.reverse();
    let (reordered, draws, uploads) = frame(&mut gpu, &mixed(&images, false));
    assert_eq!((draws, uploads), (1, 0));
    assert!(reordered != changed && reordered == frame(&mut second, &mixed(&images, true)).0);
    drop(images);
    frame(&mut gpu, &DisplayList::new());
    second.reclaim_stale_textures();
    for renderer in [&gpu, &second] {
        assert_eq!(renderer.counters().local_image_tables, 0);
        assert_eq!(renderer.counters().local_image_entries, 0);
    }
}

#[test]
fn mixed_sampling_preserves_nearest_ties_and_rounded_clip_coverage() {
    use incular_rendering::{ClipCoverage, RRect};
    let Some(mut gpu) = renderer() else {
        return;
    };
    let images: Vec<_> = (0..4)
        .map(|_| ImageHandle::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]).unwrap())
        .collect();
    let make = |split: bool, coverage| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClipRRect {
            rrect: RRect::uniform(
                Rect::from_origin_size(Offset::ZERO, Size::new(60., 15.)),
                6.,
            ),
            coverage,
            isolation: None,
        });
        for (i, img) in images.iter().enumerate() {
            if split && i % 2 == 1 {
                list.push(PaintCommand::PushClip {
                    rect: Rect::from_origin_size(Offset::new(1., 0.), Size::new(60., 15.)),
                });
            }
            list.push(PaintCommand::Image {
                image: img.clone(),
                source: Rect::from_origin_size(Offset::ZERO, Size::new(2., 1.)),
                destination: Rect::from_origin_size(
                    Offset::new((i * 15) as f32, 0.),
                    Size::new(15., 15.),
                ),
                sampling: if i % 2 == 0 {
                    ImageSampling::Nearest
                } else {
                    ImageSampling::Linear
                },
                is_anti_alias: false,
                opacity: 1.,
            });
            if split && i % 2 == 1 {
                list.push(PaintCommand::PopClip);
            }
        }
        list.push(PaintCommand::PopClip);
        list
    };
    for coverage in [ClipCoverage::AntiAlias, ClipCoverage::HardEdge] {
        let (pixels, draws, _) = frame(&mut gpu, &make(false, coverage));
        let (expected, separate, _) = frame(&mut gpu, &make(true, coverage));
        assert_eq!((draws, separate), (1, 4));
        assert!(pixels == expected);
        let center = 4 * (7 * 256 + 7);
        assert_eq!(&pixels[center..center + 4], &[255, 0, 0, 255]);
        assert!(pixels[center + 60] > 0 && pixels[center + 61] > 0);
    }
}

#[test]
fn descriptor_churn_inside_a_pass_never_invalidates_earlier_draws() {
    let Some(mut gpu) = renderer() else {
        return;
    };
    let images: Vec<_> = (0..17).map(varied).collect();
    let make = |split: bool| {
        let mut list = DisplayList::new();
        for i in 0..72 {
            let origin = Offset::new((i % 12) as f32 * 20., (i / 12) as f32 * 20.);
            let rect = Rect::from_origin_size(origin, Size::new(18., 18.));
            list.push(PaintCommand::PushClip { rect });
            for j in [i % 9, 9 + i / 9] {
                if split && j >= 9 {
                    list.push(PaintCommand::PushClip {
                        rect: Rect::from_origin_size(origin, Size::new(17., 17.)),
                    });
                }
                list.push(PaintCommand::Image {
                    image: images[j].clone(),
                    sampling: ImageSampling::Linear,
                    source: Rect::from_origin_size(Offset::ZERO, Size::new(10., 8.)),
                    destination: Rect::from_origin_size(origin, Size::new(16., 16.)),
                    opacity: 0.6,
                    is_anti_alias: false,
                });
                if split && j >= 9 {
                    list.push(PaintCommand::PopClip);
                }
            }
            list.push(PaintCommand::PopClip);
        }
        list
    };
    let (actual, draws, uploads) = frame(&mut gpu, &make(false));
    assert_eq!((draws, uploads), (72, 17));
    assert!(gpu.counters().local_image_tables <= 64);
    assert_eq!(gpu.counters().image_table_creations, 72);
    let (independent, count, _) = frame(&mut gpu, &make(true));
    assert_eq!(count, 144);
    assert!(actual == independent);
    gpu.trim_idle();
    assert_eq!(gpu.counters().local_image_tables, 0);
    let (rebuilt, draws, uploads) = frame(&mut gpu, &make(false));
    assert!(rebuilt == actual);
    assert_eq!((draws, uploads), (72, 0));
}

#[test]
fn color_filter_and_mip_barriers_keep_overlapping_images_in_painter_order() {
    use incular_rendering::ColorFilter;
    let Some(mut gpu) = renderer() else {
        return;
    };
    let images: Vec<_> = (15..23).map(varied).collect();
    let make = |split: bool| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushImageOpacity { alpha: 0.8 });
        for (i, image) in images.iter().enumerate() {
            if split && i % 2 == 0 {
                list.push(PaintCommand::PushClip {
                    rect: Rect::from_origin_size(Offset::ZERO, Size::new(180., 100.)),
                });
            }
            if i == 2 {
                list.push(PaintCommand::PushImageColorFilter {
                    filter: ColorFilter::linear_to_srgb_gamma().into(),
                });
            }
            let size = if i == 5 { 5. } else { 26. };
            list.push(PaintCommand::Image {
                image: image.clone(),
                sampling: if i == 5 {
                    ImageSampling::LinearMipmap
                } else {
                    ImageSampling::Linear
                },
                source: Rect::from_origin_size(Offset::ZERO, Size::new(24., 8.)),
                destination: Rect::from_origin_size(
                    Offset::new(i as f32 * 3., 2.),
                    Size::new(size, size),
                ),
                opacity: 0.91,
                is_anti_alias: true,
            });
            if i == 2 {
                list.push(PaintCommand::PopEffect);
            }
            if split && i % 2 == 0 {
                list.push(PaintCommand::PopClip);
            }
        }
        list.push(PaintCommand::PopEffect);
        list
    };
    let (actual, draws, _) = frame(&mut gpu, &make(false));
    let stats = gpu.counters();
    assert_eq!(stats.indexed_image_draws + stats.fixed_image_draws, 3);
    assert_eq!(draws, 5);
    let (expected, independent, _) = frame(&mut gpu, &make(true));
    assert_eq!(independent, 8);
    assert!(actual == expected);
}
