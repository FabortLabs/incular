//! Backdrop filters inside an isolated opacity group and under a moving clip
//! match Flutter's pinned `backdrop-source-layer` window frames.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    BlendMode, ColorFilter, DisplayList, GaussianBlur, ImageFilter, LayerId, LayerTree,
    PaintCommand, flutter_layer_opacity,
};
use incular_wgpu::{CapturedFrame, FrameOutcome, WgpuRenderer};

fn renderer(width: u32, height: u32) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(width, height));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for backdrop frames: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn frame(renderer: &mut WgpuRenderer, list: &DisplayList) -> CapturedFrame {
    renderer.request_capture();
    assert!(matches!(
        renderer.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    renderer.take_capture().expect("requested capture").unwrap()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn picture(tree: &mut LayerTree, bounds: Rect, argb: u32) -> LayerId {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::from_argb32(argb),
    });
    tree.create_picture(list, bounds)
}

fn first_difference(native: &[u8], flutter: &[u8]) -> Option<(usize, [u8; 4], [u8; 4])> {
    assert_eq!(native.len(), flutter.len());
    native
        .as_chunks::<4>()
        .0
        .iter()
        .zip(flutter.as_chunks::<4>().0)
        .enumerate()
        .find(|(_, (native, flutter))| native != flutter)
        .map(|(index, (native, flutter))| (index, *native, *flutter))
}

#[test]
fn a_flattened_unclipped_backdrop_fills_its_isolated_opacity_target() {
    let expected = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/parent-opacity-unclipped.rgba"
    );
    for (variant, mode) in [BlendMode::Src, BlendMode::Multiply]
        .into_iter()
        .enumerate()
    {
        let mut layers = LayerTree::new();
        let root = layers.create_transform(Transform::IDENTITY);
        let blue = picture(&mut layers, rect(0., 0., 16., 16.), 0xff0000ff);
        let opacity = layers.create_opacity(flutter_layer_opacity(0.5));
        let backdrop = layers.create_backdrop_filter(GaussianBlur::uniform(0.), mode, true);
        let red = ColorFilter::mode(Color::from_argb32(0x80ff0000), BlendMode::Src).unwrap();
        layers.update_backdrop_image_filter(backdrop, Some(ImageFilter::color(red)));
        let marker = rect(7., 6., 3., 4.);
        let green = picture(&mut layers, marker, 0xff00ff00);
        let yellow = picture(&mut layers, marker, 0xffffff00);
        layers.set_children(backdrop, vec![green]);
        layers.set_children(opacity, vec![backdrop, yellow]);
        layers.set_children(root, vec![blue, opacity]);
        layers.set_root(root);
        // Flatten directly, without OffsetLayer.toImage's extra cull rect.
        let scene = layers.flatten();
        assert!(
            !scene
                .commands()
                .iter()
                .any(|op| matches!(op, PaintCommand::PushClip { .. }))
        );
        let Some(mut renderer) = renderer(16, 16) else {
            return;
        };
        let native = frame(&mut renderer, &scene);
        let expected = &expected[variant * 1024..(variant + 1) * 1024];
        assert_eq!(
            first_difference(&native.rgba8, expected),
            None,
            "direct unbounded backdrop {mode:?}"
        );

        // Grow the window without replacing its layers or changing the
        // child pictures. The newly reachable destination also receives
        // the filter; the old backing cannot be reused as-is.
        renderer.resize(PhysicalSize::new(24, 20));
        let grown = frame(&mut renderer, &scene);
        let corner = (18 * 24 + 22) * 4;
        assert_eq!(grown.rgba8[corner..corner + 4], [255, 0, 0, 64]);
    }
}

#[test]
fn a_clipped_backdrop_preserves_its_receiving_rect_on_a_transparent_surface() {
    let expected = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/transparent-surface-clip.rgba"
    );
    for (variant, mode) in [BlendMode::SrcOver, BlendMode::Src].into_iter().enumerate() {
        let mut layers = LayerTree::new();
        let clip = layers.create_clip_rect(rect(3., 3., 10., 10.));
        let backdrop = layers.create_backdrop_filter(GaussianBlur::uniform(0.), mode, true);
        let red = ColorFilter::mode(Color::from_argb32(0x80ff0000), BlendMode::Src).unwrap();
        layers.update_backdrop_image_filter(backdrop, Some(ImageFilter::color(red)));
        let marker = picture(&mut layers, rect(7., 6., 3., 4.), 0xff00ff00);
        layers.set_children(backdrop, vec![marker]);
        layers.set_children(clip, vec![backdrop]);
        layers.set_root(clip);
        let Some(mut renderer) = renderer(16, 16) else {
            return;
        };
        for (step, (x, y, enabled)) in [
            (3., 3., true),
            (1., 4., true),
            (1., 4., false),
            (1., 4., true),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(layers.update_clip(clip, rect(x, y, 10., 10.)), step == 1);
            assert_eq!(
                layers.update_backdrop_filter(backdrop, GaussianBlur::uniform(0.), mode, enabled),
                step >= 2,
            );
            let native = frame(&mut renderer, &layers.flatten());
            let base = (variant * 4 + step) * 1024;
            assert_eq!(
                first_difference(&native.rgba8, &expected[base..base + 1024]),
                None,
                "{mode:?} step {step}"
            );
        }
    }
}
