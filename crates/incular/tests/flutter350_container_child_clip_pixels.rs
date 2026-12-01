#![cfg(all(any(feature = "gl", feature = "vulkan"), target_os = "linux"))]

//! WGPU readback of the neutral Container's independently scoped child clip.

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderRadius, BoxDecoration, BoxShadow, BoxShape, ClipPath, ColoredBox, Container, Padding,
    RepaintBoundary, SizedBox, Widget, internal::WidgetTree,
};

fn renderer() -> Option<WgpuRenderer> {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Container readback: {error}");
            None
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    }
}

fn capture(renderer: &mut WgpuRenderer, size: (u32, u32), contents: impl Into<Widget>) -> Vec<u8> {
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(RepaintBoundary::new(contents).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(size.0 as f32, size.1 as f32)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), size);
    frame.rgba8
}

fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let start = (width * y + x) * 4;
    frame[start..start + 4].try_into().unwrap()
}

#[test]
fn hard_clipping_only_masks_the_child_without_adding_a_border() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let flutter_left = [
        45, 41, 38, 36, 34, 33, 32, 30, 29, 28, 27, 27, 26, 25, 24, 24, 23, 23, 22, 22, 22, 21, 21,
        21, 21, 20, 20, 20, 20, 20,
    ];
    let known_raster_edges = [
        (31, 6),
        (68, 6),
        (26, 11),
        (73, 11),
        (26, 48),
        (73, 48),
        (31, 53),
        (68, 53),
    ];
    let decoration = BoxDecoration::new().shape(BoxShape::Circle);
    let child = ColoredBox::empty(Color::rgba(0, 255, 0, 255));
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(100., 60.));
    let path = decoration.clip_path(rect);

    let variants: [(&str, Widget); 3] = [
        (
            "none",
            Container::new()
                .decoration(decoration.clone())
                .child(child.clone())
                .into(),
        ),
        (
            "analytic",
            Container::new()
                .decoration(decoration)
                .clip_behavior(Clip::HardEdge)
                .child(child.clone())
                .into(),
        ),
        (
            "path",
            ClipPath::new(path, child)
                .clip_behavior(Clip::HardEdge)
                .into(),
        ),
    ];
    for (variant, widget) in variants {
        let frame = capture(
            &mut renderer,
            (100, 60),
            ColoredBox::new(Color::WHITE, widget),
        );
        for (y, flutter_left) in flutter_left
            .into_iter()
            .chain(flutter_left.into_iter().rev())
            .enumerate()
        {
            for x in 0..100 {
                let pixel = pixel(&frame, 100, x, y);
                let green = [0, 255, 0, 255];
                let white = [255; 4];
                let inside = variant == "none" || (flutter_left..(100 - flutter_left)).contains(&x);
                let expected = if inside { green } else { white };
                if pixel != expected {
                    // The pinned software mask rounds inwards at these
                    // four scanlines. WGPU's analytic and tessellated
                    // hard clips both include these boundary samples.
                    assert!(
                        !inside && pixel == green && known_raster_edges.contains(&(x, y)),
                        "{variant} pixel ({x},{y}) = {pixel:?}, expected {expected:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn child_clip_leaves_every_decoration_shadow_pixel_unchanged() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // Flutter's golden binding strips the blur mask. Use zero blur to
    // compare that endpoint and separately exercise production blur.
    for blur_radius in [0., 20.] {
        let [unclipped, clipped] = [Clip::None, Clip::HardEdge].map(|clip| {
            capture(
                &mut renderer,
                (110, 110),
                Padding::all(
                    30.,
                    Container::new()
                        .decoration(
                            BoxDecoration::new()
                                .color(Color::from_argb32(0xfff44336))
                                .border_radius(BorderRadius::circular(30.))
                                .box_shadow([BoxShadow {
                                    color: Color::from_argb32(0xff2196f3),
                                    spread_radius: 10.,
                                    blur_radius,
                                    ..BoxShadow::default()
                                }]),
                        )
                        .clip_behavior(clip)
                        .child(SizedBox::square(50.)),
                ),
            )
        });
        assert_eq!(pixel(&clipped, 110, 55, 55), [244, 67, 54, 255]);
        let [r, g, b, a] = pixel(&clipped, 110, 55, 20);
        if blur_radius == 0. {
            assert_eq!([r, g, b, a], [33, 150, 243, 255]);
        } else {
            assert!(
                b > r && (1..255).contains(&a),
                "outside-shadow sample = [{r}, {g}, {b}, {a}]"
            );
        }
        assert!(
            clipped == unclipped,
            "adding the child clip changed {} of 12100 shadow and fill pixels",
            clipped
                .chunks_exact(4)
                .zip(unclipped.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count()
        );
    }
}
