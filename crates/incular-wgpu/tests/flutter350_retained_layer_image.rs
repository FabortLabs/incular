#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerImageScene, LayerTree, PaintCommand};
use incular_wgpu::{CapturedFrame, FrameOutcome, WgpuRenderer};

fn pixel(image: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let index = (4 * (y * image.width + x)) as usize;
    image.rgba8[index..index + 4].try_into().unwrap()
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn scene(
    commands: impl IntoIterator<Item = PaintCommand>,
    bounds: Rect,
    dpr: f64,
) -> LayerImageScene {
    let mut layers = LayerTree::new();
    let mut picture = DisplayList::new();
    for command in commands {
        picture.push(command);
    }
    let leaf = layers.create_picture(picture, bounds);
    let root = layers.create_transform(Transform::IDENTITY);
    layers.set_children(root, vec![leaf]);
    layers.set_root(root);
    layers
        .record_offset_layer_for_image(root, bounds, dpr)
        .unwrap()
}

#[test]
fn immutable_layer_image_draws_at_multiple_destinations_with_one_gpu_raster() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for retained layer image: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let color = Color::rgba(170, 187, 17, 255);
    let captured = rect(0., 0., 10.25, 8.5);
    let source = Arc::new(scene(
        [PaintCommand::Rect {
            rect: captured,
            color,
        }],
        captured,
        2.,
    ));
    assert_eq!(source.logical_size(), captured.size);
    assert_eq!(source.physical_size(), (21, 17));
    let outer = rect(0., 0., 64., 40.);
    let target = scene(
        [
            PaintCommand::LayerImage {
                image: source.clone(),
                destination: rect(2., 3., 10.25, 8.5),
            },
            PaintCommand::LayerImage {
                image: source.clone(),
                destination: rect(28., 11., 24., 20.),
            },
        ],
        outer,
        1.,
    );

    for _ in 0..2 {
        let frame = renderer.capture_layer_image(&target).unwrap();
        assert_eq!(pixel(&frame, 5, 5), [170, 187, 17, 255]);
        assert_eq!(pixel(&frame, 40, 21), [170, 187, 17, 255]);
        assert_eq!(pixel(&frame, 0, 0), [0; 4]);
        assert_eq!(pixel(&frame, 54, 21), [0; 4]);
        assert_eq!(renderer.owned_layer_image_count(), 1);
    }

    drop(target);
    drop(source);
    renderer.render(&DisplayList::new(), 1.).unwrap();
    assert_eq!(renderer.owned_layer_image_count(), 0);
}

#[test]
fn an_unchanged_scene_holding_a_layer_image_is_presented_once() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for retained layer image: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    renderer.resize(PhysicalSize::new(32, 32));
    let bounds = rect(0., 0., 16., 16.);
    let holding = |color| {
        let fill = PaintCommand::Rect {
            rect: bounds,
            color,
        };
        let mut list = DisplayList::new();
        list.push(PaintCommand::LayerImage {
            image: Arc::new(scene([fill], bounds, 1.)),
            destination: bounds,
        });
        list
    };
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(holding(red), bounds);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let drawn = |renderer: &mut WgpuRenderer, list: &DisplayList| {
        !matches!(renderer.render(list, 1.).unwrap(), FrameOutcome::Unchanged)
    };

    let first = tree.flatten();
    assert!(first.has_layer_images() && first.revision().is_some());
    assert!(drawn(&mut renderer, &first));
    let frames = renderer.counters().frames;
    for _ in 0..3 {
        assert!(!drawn(&mut renderer, &tree.flatten()));
    }
    assert_eq!(renderer.counters().frames, frames);
    renderer.request_capture();
    assert!(drawn(&mut renderer, &first));
    let shown = renderer.take_capture().unwrap().unwrap();
    assert_eq!(pixel(&shown, 8, 8), [255, 0, 0, 255]);

    // Another recording is another scene, though everything else matches.
    tree.update_picture(picture, holding(blue), bounds);
    let second = tree.flatten();
    renderer.request_capture();
    assert!(drawn(&mut renderer, &second));
    let shown = renderer.take_capture().unwrap().unwrap();
    assert_eq!(pixel(&shown, 8, 8), [0, 0, 255, 255]);
    assert!(!drawn(&mut renderer, &second));
    assert!(drawn(&mut renderer, &first));
}
