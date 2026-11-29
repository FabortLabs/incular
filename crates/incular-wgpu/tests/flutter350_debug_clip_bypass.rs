//! Actual retained clip bypass versus a canvas clip in the same scene.
#![cfg(all(debug_assertions, not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{CornerRadii, DisplayList, FillRule, LayerTree, PaintCommand, Path, RRect};
use incular_wgpu::WgpuRenderer;
use std::sync::Arc;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

#[test]
fn all_retained_shape_clips_bypass_but_the_recorded_canvas_clip_still_crops() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU adapter for clip bypass readback: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU adapter unavailable: {error}"),
    };
    let scene = rect(0., 0., 100., 60.);
    let crop = rect(6., 6., 30., 48.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_root(root);
    let opacity = tree.create_opacity(128. / 255.);
    tree.set_children(root, vec![opacity]);
    let mut path = Path::builder();
    path.rounded_rect(crop, CornerRadii::uniform(6.));
    let shape_clips = [
        tree.create_clip_rect(crop),
        tree.create_clip_rrect(RRect::new(crop, CornerRadii::uniform(6.))),
        tree.create_clip_oval(crop),
        tree.create_clip_path(Arc::new(path.build()), FillRule::NonZero),
        tree.create_clip_rsuperellipse(crop, CornerRadii::uniform(6.)),
    ];
    let mut commands = DisplayList::new();
    commands.push(PaintCommand::PushClip {
        rect: rect(0., 0., 80., 60.),
    });
    commands.push(PaintCommand::Rect {
        rect: scene,
        color: Color::rgba(255, 0, 0, 255),
    });
    commands.push(PaintCommand::PopClip);
    let picture = tree.create_picture(commands, scene);

    for (shape_index, clip) in shape_clips.into_iter().enumerate() {
        tree.set_children(opacity, vec![clip]);
        tree.set_children(clip, vec![picture]);
        for bypass in [false, true, false] {
            tree.set_debug_disable_clip_layers(bypass);
            let capture = tree.record_offset_layer_for_image(root, scene, 1.).unwrap();
            let pixels = renderer.capture_layer_image(&capture).unwrap();
            assert_eq!((pixels.width, pixels.height), (100, 60));
            let alpha_at = |x: usize, y: usize| pixels.rgba8[(y * 100 + x) * 4 + 3];
            assert_eq!(alpha_at(20, 20), 128);
            assert_eq!(
                alpha_at(60, 20),
                if bypass { 128 } else { 0 },
                "shape index {shape_index}, bypass {bypass}"
            );
            assert_eq!(alpha_at(90, 20), 0);
        }
        tree.set_children(clip, Vec::new());
    }

    // Equal source extents cannot stand in for a cache-key change.
    let full_oval = tree.create_clip_oval(scene);
    tree.set_children(opacity, vec![full_oval]);
    tree.set_children(full_oval, vec![picture]);
    let mut previous = None;
    for bypass in [false, true, false] {
        tree.set_debug_disable_clip_layers(bypass);
        let display_list = tree.flatten();
        let (generation, bounds) = display_list
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::PushOpacity {
                    generation, bounds, ..
                } => Some((*generation, *bounds)),
                _ => None,
            })
            .expect("retained opacity remains active");
        assert_eq!(bounds, scene);
        assert_ne!(previous, Some(generation));
        previous = Some(generation);
        let capture = tree.record_offset_layer_for_image(root, scene, 1.).unwrap();
        let pixels = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!(
            pixels.rgba8[(2 * 100 + 2) * 4 + 3],
            if bypass { 128 } else { 0 }
        );
    }
}
