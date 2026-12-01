//! Evaluate real retained WGPU pixels rather than declared widget colors.
#![cfg(all(any(feature = "vulkan", feature = "gl"), target_os = "linux"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_semantics::ContrastImage;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ColoredBox, RepaintBoundary, Semantics, SizedBox, Widget, internal::WidgetTree,
};

const LIGHT_GREY: Color = Color::rgba(238, 238, 238, 255);
const SIDE: f32 = 100.;

#[derive(Clone, Copy, Debug)]
enum Control {
    Button,
    Slider,
    TextField,
    Tap,
}

fn control(kind: Control, background: Option<Color>, enabled: bool) -> Widget {
    let inside: Widget = if let Some(background) = background {
        ColoredBox::new(background, SizedBox::square(50.)).into()
    } else {
        SizedBox::square(50.).into()
    };
    let semantics = Semantics::new(inside).container(true);
    let semantics = match kind {
        Control::Button => semantics.button(true),
        Control::Slider => semantics.slider(true),
        Control::TextField => semantics.text_field(true),
        Control::Tap => semantics.on_tap(|| {}),
    };
    let semantics = if enabled {
        semantics
    } else {
        semantics.enabled(false)
    };
    ColoredBox::new(Color::WHITE, Center::new(semantics)).into()
}

#[test]
fn the_reference_control_scenes_match_using_wgpu_pixels() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io
        .block_on(WgpuRenderer::new_headless())
        .expect("WGPU contrast capture");
    let bounds = Size::new(SIDE, SIDE);
    let sample_bounds = Rect::from_origin_size(Offset::new(21., 21.), Size::new(58., 58.));
    for (kind, color, enabled, fails) in [
        (Control::Button, Some(Color::BLACK), true, false),
        (Control::Button, Some(LIGHT_GREY), true, true),
        (Control::Button, None, true, false),
        (Control::Slider, Some(LIGHT_GREY), true, true),
        (Control::TextField, Some(Color::BLACK), true, false),
        (Control::Tap, Some(LIGHT_GREY), true, true),
        (Control::Button, Some(LIGHT_GREY), false, false),
    ] {
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(control(kind, color, enabled)).into())
            .unwrap();
        tree.layout(Constraints::tight(bounds)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.update_semantics();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((frame.width, frame.height), (100, 100));
        let raster = ContrastImage::from_rgba8(frame.width, frame.height, &frame.rgba8).unwrap();
        let sample = raster.sample(sample_bounds).unwrap();
        assert_eq!(sample.light, Color::WHITE, "{kind:?}");
        assert_eq!(sample.dark, color.unwrap_or(Color::WHITE), "{kind:?}");
        let violations = raster.evaluate_non_text(tree.semantics());
        assert_eq!(
            violations.len(),
            usize::from(fails),
            "{kind:?}, {sample:?}\n{}",
            tree.semantics_debug_dump()
        );
        if fails {
            let violation = violations[0];
            assert_eq!(violation.minimum, 3.);
            assert_eq!(violation.sample, sample);
            assert!((violation.sample.ratio - 1.160_230_471_027_074).abs() < 1e-12);
            assert!(
                violation
                    .to_string()
                    .contains("Expected non-text control contrast ratio of at least 3.0")
            );
            assert_eq!(
                tree.semantics().node(violation.node).unwrap().bounds.size,
                Size::new(50., 50.)
            );
        }
    }
}
