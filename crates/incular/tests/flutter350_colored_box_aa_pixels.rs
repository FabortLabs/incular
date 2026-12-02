//! Original ColoredBox 4% scale and rotated-edge Flutter golden via WGPU.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{
    Constraints, CrossAxisAlignment, EdgeInsets, MainAxisSize, RuntimeEnvironment, TextDirection,
};
use incular_core::{Color, Size, time::Instant};
use incular_image::ImageHandle;
use incular_text::{TextEngine, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ColoredBox, Column, Directionality, Padding, RepaintBoundary, Row, SizedBox, Text,
    Transform, Widget,
    internal::{Key, WidgetTree},
};

const GOLDEN: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/colored_box_aa_original.png"
);

fn scaled_row(aa: bool) -> Widget {
    let labels = [
        ("Short", 16.),
        ("Just text ", 14.),
        (" Tall text ", 18.),
        ("Medium", 32.),
    ];
    let row = Row::new(labels.map(|(text, size)| {
        let text = Text::new(text).style(
            TextStyle::default()
                .font_family("FlutterTest")
                .font_size(size)
                .color(Color::BLACK),
        );
        ColoredBox::new(Color::WHITE, Padding::all(4., text)).is_anti_alias(aa)
    }))
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::End);
    Transform::scale(
        1.04,
        ColoredBox::new(Color::from_argb32(0xffff9800), Padding::all(2., row)).is_anti_alias(aa),
    )
    .into()
}

fn tilted(color: u32, aa: bool, scale: Option<f32>) -> Widget {
    let patch = ColoredBox::empty(Color::from_argb32(color)).is_anti_alias(aa);
    let patch = match scale {
        Some(scale) => Widget::from(Transform::scale(scale, patch)),
        None => patch.into(),
    };
    let rotated = Transform::rotation(std::f32::consts::PI / 5., patch);
    SizedBox::square(80.)
        .child(Center::new(SizedBox::square(50.).child(rotated)))
        .into()
}

fn scene() -> Widget {
    let rotated = Row::new([
        tilted(0xff2196f3, true, None),
        tilted(0xffffc107, false, None),
        tilted(0xff009688, false, Some(1.2)),
    ])
    .main_axis_size(MainAxisSize::Min);
    let group = Column::new([scaled_row(true), scaled_row(false), rotated.into()])
        .main_axis_size(MainAxisSize::Min)
        .spacing(8.);
    let bounds = Padding::new(EdgeInsets::symmetric(16., 8.), group);
    let boundary = Widget::from(RepaintBoundary::new(bounds)).with_key("capture");
    Center::new(Directionality::new(TextDirection::Ltr, boundary)).into()
}

#[test]
fn colored_box_coverage_under_scale_and_rotation_compares_to_the_pinned_golden() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        eprintln!("Set INCULAR_FLUTTER_TEST_FONT_PATH to the pinned embedded test font");
        return;
    };
    let mut text = TextEngine::with_system_fonts(false);
    assert!(text.register_font_bytes_as("FlutterTest", std::fs::read(font).unwrap()));
    let mut tree = WidgetTree::with_text_engine(text);
    let size = Size::new(800., 600.);
    let _ = tree.set_environment(RuntimeEnvironment {
        viewport: size,
        physical_width: 2400,
        physical_height: 1800,
        scale_factor: 3.,
        ..Default::default()
    });
    tree.mount(scene()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let boundary = tree.element_with_key(&Key::from("capture")).unwrap();
    let recording = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let native = renderer.capture_layer_image(&recording).unwrap();
    let reference = ImageHandle::from_bytes(GOLDEN).unwrap();
    let reference = reference.decoded();
    if let Some(dir) =
        std::env::var_os("INCULAR_COLORBOX_CAPTURE_DIR").map(std::path::PathBuf::from)
    {
        std::fs::write(dir.join("native.rgba"), &native.rgba8).unwrap();
        std::fs::write(
            dir.join("native-size"),
            format!("{} {}", native.width, native.height),
        )
        .unwrap();
    }
    assert_eq!(
        (native.width, native.height),
        (reference.width(), reference.height())
    );
    let width = usize::try_from(native.width).unwrap();
    let reference = reference.pixels();
    let gray = |pixel: &[u8]| pixel[0] == pixel[1] && pixel[1] == pixel[2] && pixel[3] == 255;
    let orange = [255, 152, 0, 255];
    let mut differences = [0; 3];
    let mut fractional = [0; 3];

    for (i, (actual, pinned)) in native
        .rgba8
        .chunks_exact(4)
        .zip(reference.chunks_exact(4))
        .enumerate()
    {
        let (x, y) = (i % width, i / width);
        assert_eq!(actual[3] != 0, pinned[3] != 0, "paint support at {x},{y}");
        let band = if y < 56 {
            0
        } else if y < 110 {
            1
        } else {
            2
        };
        differences[band] += usize::from(actual != pinned);
        fractional[band] += usize::from((1..255).contains(&actual[3]));

        if band < 2 {
            assert_eq!(actual == orange, pinned == orange, "opaque gap at {x},{y}");
            if band == 0 {
                // Both renderers antialias these same scaled edges. Which
                // alpha bytes they use within that fringe can differ.
                assert_eq!(
                    (1..255).contains(&actual[3]),
                    (1..255).contains(&pinned[3]),
                    "scaled AA edge at {x},{y}",
                );
            } else {
                assert_eq!(actual[3], pinned[3], "hard scaled edge at {x},{y}");
                if actual != pinned {
                    assert!(
                        gray(actual) && gray(pinned),
                        "only glyph gray differs at {x},{y}"
                    );
                }
            }
        } else if !(219..299).contains(&x) {
            // The two hard-edged rotated shapes, one also scaled,
            // must both match every color and edge byte.
            assert_eq!(actual, pinned, "hard rotation at {x},{y}");
        }
    }

    let center = 4 * (155 * width + 259);
    assert_eq!(&native.rgba8[center..center + 4], [33, 150, 243, 255]);
    assert!(fractional[0] > 0, "the default scaled row must antialias");
    assert_eq!(fractional[1], 0, "the explicit hard row must not antialias");
    assert!(fractional[2] > 0, "the default rotated box must antialias");
    eprintln!("pixel differences by row: {differences:?}; partial alpha counts: {fractional:?}");
}

#[test]
fn a_translucent_container_captures_uniform_straight_rgba_on_a_clear_surface() {
    use incular_widgets::Container;

    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(Container::new().color(Color::from_argb32(0xaff61145))).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let retained = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let native = renderer.capture_layer_image(&retained).unwrap();
    assert_eq!((native.width, native.height), (800, 600));
    assert_eq!(native.rgba8.len(), 800 * 600 * 4);
    for (index, pixel) in native.rgba8.chunks_exact(4).enumerate() {
        assert_eq!(pixel, [246, 17, 68, 175], "reference pixel {index}");
    }
}
