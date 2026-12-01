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

#[test]
fn captured_plain_text_uses_matched_semantics_geometry_and_font_thresholds() {
    use incular_config::TextDirection;
    use incular_semantics::TextContrastSettings;
    use incular_text::{FontWeight, TextStyle};
    use incular_widgets::Text;

    let settings = TextContrastSettings::default();
    for (size, bold, expected) in [
        (None, false, 4.5),
        (Some(13.99), true, 4.5),
        (Some(14.), false, 4.5),
        (Some(14.), true, 3.),
        (Some(17.99), false, 4.5),
        (Some(18.), false, 3.),
    ] {
        assert_eq!(settings.minimum_for(size, bold), expected);
    }

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io
        .block_on(WgpuRenderer::new_headless())
        .expect("WGPU text contrast capture");
    let size = Size::new(SIDE, SIDE);
    for (color, fails) in [(Color::BLACK, false), (LIGHT_GREY, true)] {
        let label = Text::new("test").text_direction(TextDirection::Ltr).style(
            TextStyle::default()
                .font_size(14.)
                .font_weight(FontWeight::W400)
                .color(color),
        );
        let widget = RepaintBoundary::new(ColoredBox::new(Color::WHITE, Center::new(label)));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(widget.into()).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.update_semantics();
        let _ = tree.paint();
        let matched = tree.text_contrast_candidates();
        let [candidate] = matched.as_slice() else {
            panic!("one painted Text should match its semantic node: {matched:?}");
        };
        assert_eq!(candidate.font_size, Some(14.));
        assert!(!candidate.bold);
        assert_eq!(
            tree.semantics()
                .node(candidate.node)
                .unwrap()
                .label
                .as_deref(),
            Some("test")
        );
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        let raster = ContrastImage::from_rgba8(frame.width, frame.height, &frame.rgba8).unwrap();
        let sample = raster.sample(candidate.sample_bounds).unwrap();
        assert!(sample.distinct_colors > 1, "there must be real text pixels");
        let found = raster.evaluate_text(tree.semantics(), matched, settings);
        assert_eq!(found.len(), usize::from(fails), "{sample:?}");
        if fails {
            assert_eq!(found[0].minimum, 4.5);
            assert_eq!(found[0].font_size, Some(14.));
            assert!(
                found[0]
                    .to_string()
                    .contains("Expected contrast ratio of at least 4.5")
            );
        }
    }
}

#[test]
fn equally_rendered_scaled_text_uses_the_unscaled_style_threshold() {
    use incular_config::TextDirection;
    use incular_semantics::TextContrastSettings;
    use incular_text::{FontWeight, TextEngine, TextScaler, TextStyle};
    use incular_widgets::Text;

    let Some(path) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        eprintln!("Set INCULAR_FLUTTER_TEST_FONT_PATH to the pinned Ahem.ttf for this control");
        return;
    };
    let font = std::fs::read(path).expect("pinned Ahem font");
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io
        .block_on(WgpuRenderer::new_headless())
        .expect("WGPU text scaling contrast capture");
    let grey = Color::rgba(136, 136, 136, 255);
    let settings = TextContrastSettings::default();

    let mut captures = Vec::new();
    for (size, scale, fails) in [(14., 2., true), (28., 1., false)] {
        let mut font_engine = TextEngine::with_system_fonts(false);
        assert!(font_engine.register_font_bytes_as("Ahem", font.clone()));
        let mut tree = WidgetTree::with_text_engine(font_engine);
        let label = Text::new("x")
            .text_direction(TextDirection::Ltr)
            .text_scaler(TextScaler::linear(scale))
            .style(
                TextStyle::default()
                    .font_family("Ahem")
                    .font_size(size)
                    .font_weight(FontWeight::W400)
                    .color(grey),
            );
        let boundary = tree
            .mount(RepaintBoundary::new(ColoredBox::new(Color::WHITE, Center::new(label))).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(SIDE, SIDE)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.update_semantics();
        let _ = tree.paint();
        let candidates = tree.text_contrast_candidates();
        let [candidate] = candidates.as_slice() else {
            panic!("{candidates:?}")
        };
        assert_eq!(candidate.font_size, Some(size));
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&scene).unwrap();
        let raster = ContrastImage::from_rgba8(frame.width, frame.height, &frame.rgba8).unwrap();
        let colors = raster.sample(candidate.sample_bounds).unwrap();
        assert_eq!((colors.light, colors.dark), (Color::WHITE, grey));
        assert!((colors.ratio - 3.544_886_215_299_400_5).abs() < 1e-12);
        let violations = raster.evaluate_text(tree.semantics(), candidates, settings);
        assert_eq!(violations.len(), usize::from(fails), "{colors:?}");
        if fails {
            assert_eq!(violations[0].minimum, 4.5);
        }
        captures.push(frame.rgba8);
    }
    assert_eq!(
        captures[0], captures[1],
        "the native glyph geometry is identical"
    );
}

#[test]
fn flutter_shaped_request_reports_text_contrast_from_a_captured_runtime_frame() {
    use incular_config::{RuntimeEnvironment, TextDirection};
    use incular_runtime::Runtime;
    use incular_text::TextStyle;
    use incular_widgets::Text;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io
        .block_on(WgpuRenderer::new_headless())
        .expect("runtime contrast capture");
    let label = Text::new("low contrast")
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::default().font_size(14.).color(LIGHT_GREY));
    let root = RepaintBoundary::new(ColoredBox::new(Color::WHITE, Center::new(label)));
    let size = Size::new(160., 100.);
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: size,
        ..Default::default()
    });
    runtime.set_platform_semantics_enabled(true);
    runtime
        .run_frame_at(Constraints::tight(size), Instant::now())
        .unwrap();
    let boundary = runtime.tree().root().unwrap();
    let scene = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    let capture = ContrastImage::from_rgba8(frame.width, frame.height, &frame.rgba8).unwrap();
    let arguments = [
        ("type", "minimumTextContrast"),
        ("minNormalTextContrastRatio", "4.5"),
        ("minLargeTextContrastRatio", "3.0"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    let response = runtime
        .flutter_accessibility_evaluations(&arguments, Some(capture))
        .unwrap();
    let [finding] = response.result.as_slice() else {
        panic!("{response:?}")
    };
    assert!(
        finding
            .message
            .contains("Expected contrast ratio of at least 4.5")
    );
    assert!(finding.node_id.parse::<u64>().is_ok());
}
