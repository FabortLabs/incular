//! Full production wgpu captures for the original rotated Flutter clip goldens.
#![cfg(all(target_os = "linux", any(feature = "gl", feature = "vulkan")))]

use std::path::PathBuf;

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BeveledRectangleBorder, BorderRadius, BorderSide, Center, ClipOval, ClipPath, ClipRRect,
    ClipRect, ColoredBox, Padding, Positioned, Radius, RepaintBoundary, ShapeBorder, SizedBox,
    Stack, Transform, Widget, internal::WidgetTree,
};

const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn overlay() -> Widget {
    RepaintBoundary::new(Stack::new([
        Positioned::from_rect(
            rect(0., 0., 100., 100.),
            ClipRect::new(ColoredBox::empty(BLUE)),
        ),
        Positioned::from_rect(
            rect(50., 50., 100., 100.),
            Transform::rotation(1., ColoredBox::empty(RED)),
        ),
    ]))
    .into()
}

fn standalone(clip: &str) -> Widget {
    let content = ColoredBox::new(
        RED,
        ColoredBox::new(
            Color::WHITE,
            RepaintBoundary::new(Center::new(
                SizedBox::square(10.).child(ColoredBox::empty(Color::BLACK)),
            )),
        ),
    );
    let wrapped: Widget = match clip {
        "ClipRect" => ClipRect::new(content).into(),
        "ClipRRect" => ClipRRect::new(
            BorderRadius::only(
                Radius::elliptical(10., 20.),
                Radius::elliptical(5., 30.),
                Radius::elliptical(15., 6.),
                Radius::elliptical(2.5, 12.),
            ),
            content,
        )
        .into(),
        "ClipOval" => ClipOval::new(content).into(),
        "ClipPath" => {
            let outline =
                BeveledRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(20.))
                    .outer_path(rect(0., 0., 100., 100.));
            ClipPath::new(outline, content).into()
        }
        _ => unreachable!("unknown original clip scene"),
    };
    RepaintBoundary::new(ColoredBox::new(
        Color::WHITE,
        Padding::all(
            100.,
            SizedBox::square(100.).child(Transform::rotation(1., wrapped)),
        ),
    ))
    .into()
}

#[test]
fn capture_original_rotated_clips_and_overlay() {
    let Some(directory) = std::env::var_os("INCULAR_CLIP_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for name in [
        "ClipRectOverlay",
        "ClipRect",
        "ClipRRect",
        "ClipOval",
        "ClipPath",
    ] {
        let (view, widget) = if name == "ClipRectOverlay" {
            (Size::new(800., 600.), overlay())
        } else {
            (Size::new(300., 300.), standalone(name))
        };
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(widget).unwrap();
        tree.layout(Constraints::tight(view)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.try_paint().unwrap();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!(
            (pixels.width, pixels.height),
            (view.width as u32, view.height as u32)
        );
        let sample = |x: usize, y: usize| {
            let pos = 4 * (y * pixels.width as usize + x);
            &pixels.rgba8[pos..pos + 4]
        };
        if name == "ClipRectOverlay" {
            assert_eq!(sample(50, 50), [0, 0, 255, 255]);
            assert_eq!(sample(100, 100), [255, 0, 0, 255]);
            assert_eq!(sample(102, 100), [255, 0, 0, 255]);
            assert_eq!(sample(240, 200), [0, 0, 0, 0]);
        } else {
            assert_eq!(sample(0, 0), [255; 4]);
            assert_eq!(sample(150, 150), [0, 0, 0, 255]);
        }
        std::fs::write(directory.join(format!("incular.{name}.rgba")), pixels.rgba8).unwrap();
    }
}
