//! Compare one warm retained tree to freshly mounted static references.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Offset, Size, Transform as Matrix};
use incular_runtime::{Runtime, Signal};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Center, ColoredBox, ConstrainedBox, Opacity, Transform};

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime) -> Vec<u8> {
    runtime
        .run_frame(Constraints::tight(Size::new(64., 48.)))
        .unwrap();
    let scene = runtime
        .tree_mut()
        .record_painted_view_for_image(1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), (64, 48));
    frame.rgba8
}

#[test]
fn retained_property_sequence_matches_cold_static_pixels() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut gpu = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let fill = Signal::new(Color::BLACK);
    let alpha = Signal::new(1_f32);
    let offset = Signal::new(Offset::ZERO);
    let matrix = Signal::new(Matrix::IDENTITY);
    let bounds = Signal::new(Constraints::tight(Size::new(18., 16.)));
    let sized = ConstrainedBox::bound(&bounds, ColoredBox::bound(&fill));
    let transformed = Transform::bound(&matrix, sized).alignment(Alignment::CENTER);
    let moving = Transform::bound_translation(&offset, transformed);
    let mut retained = Runtime::new(Center::new(Opacity::bound(&alpha, moving)).into()).unwrap();
    let mut previous = Vec::new();
    let mut changes = 0;
    for i in 0..10 {
        match i {
            0 => {}
            1 => {
                offset.set(Offset::new(3.25, -2.5));
            }
            2 => {
                matrix.set(Matrix::rotation(0.4));
            }
            3 => {
                alpha.set(0.5);
            }
            4 => {
                matrix.set(Matrix::scale(0.));
            }
            5 => {
                fill.set(Color::rgba(170, 33, 68, 196));
            }
            6 => {
                matrix.set(Matrix::scale_non_uniform(1.2, 0.8));
            }
            7 => {
                alpha.set(0.001);
            }
            8 => {
                bounds.set(Constraints::tight(Size::new(31., 14.)));
                fill.set(Color::WHITE);
            }
            _ => {
                alpha.set(0.9);
            }
        }
        let sized = ConstrainedBox::new(bounds.get(), ColoredBox::empty(fill.get()));
        let transformed = Transform::new(matrix.get(), sized).alignment(Alignment::CENTER);
        let moved = Transform::translation(offset.get(), transformed);
        let mut reference =
            Runtime::new(Center::new(Opacity::new(alpha.get(), moved)).into()).unwrap();
        let pixels = capture(&mut gpu, &mut retained);
        let expected = capture(&mut gpu, &mut reference);
        assert_eq!(
            pixels.iter().zip(&expected).position(|(a, b)| a != b),
            None,
            "first differing byte in frame {i}"
        );
        assert_eq!(
            pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0),
            !matches!(i, 4 | 5 | 7 | 8),
            "paint visibility in frame {i}"
        );
        changes += usize::from(previous != pixels);
        previous = pixels;
    }
    assert_eq!(changes, 8);
}
