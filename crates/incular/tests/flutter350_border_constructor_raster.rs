//! Full retained captures of the two physical border constructors.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_image::{ImageProvider, MemoryImage};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Border, BorderSide, BoxDecoration, Center, ColoredBox, DecoratedBox, RepaintBoundary, SizedBox,
    internal::WidgetTree,
};

#[test]
fn default_and_symmetric_borders_preserve_unrequested_sides() {
    const SIZE: Size = Size {
        width: 120.,
        height: 80.,
    };
    const BACKGROUND: Color = Color::from_argb32(0xff335577);
    const FILL: Color = Color::from_argb32(0xffeaac8b);
    const ACCENT: Color = Color::from_argb32(0xffdc143c);
    const REFERENCE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../audits/flutter-3.50.0-parity/reference-probes/fixtures/border_constructor_raster",
    );
    let strict = std::env::var_os("INCULAR_BORDER_REQUIRE_EXACT").is_some();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if !strict && std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for border constructors: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let default_side = BorderSide::default();
    let thick = BorderSide::solid(ACCENT, 2.);
    let cases = [
        ("all", Border::from_border_side(default_side)),
        (
            "mixed",
            Border::symmetric(BorderSide::solid(Color::WHITE, 1.), default_side),
        ),
        ("vertical", Border::symmetric(thick, BorderSide::NONE)),
        ("horizontal", Border::symmetric(BorderSide::NONE, thick)),
        ("none", Border::default()),
    ];
    let mut failures = Vec::new();
    for (name, border) in cases {
        let box_content = DecoratedBox::new(SizedBox::from_size(Size::new(80., 48.)))
            .decoration(BoxDecoration::new().color(FILL).border(border));
        let root = RepaintBoundary::new(ColoredBox::new(BACKGROUND, Center::new(box_content)));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(SIZE)).unwrap();
        let _ = tree.paint();
        for ratio in [1, 2] {
            let scene = tree
                .record_repaint_boundary_for_image(boundary, f64::from(ratio))
                .unwrap();
            let native = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((native.width, native.height), (120 * ratio, 80 * ratio));
            let expected =
                MemoryImage::new(std::fs::read(format!("{REFERENCE}/{name}-{ratio}.png")).unwrap())
                    .load()
                    .unwrap();
            let expected = expected.decoded();
            assert_eq!(
                (expected.width(), expected.height()),
                (native.width, native.height)
            );
            assert_eq!(native.rgba8.len(), expected.pixels().len());
            let mut differences = 0;
            let mut first = None;
            for (i, (a, e)) in native
                .rgba8
                .chunks_exact(4)
                .zip(expected.pixels().chunks_exact(4))
                .enumerate()
            {
                if a == e {
                    continue;
                }
                let width = native.width as usize;
                let (x, y) = (i % width, i / width);
                let scale = ratio as usize;
                let within =
                    (20 * scale..100 * scale).contains(&x) && (16 * scale..64 * scale).contains(&y);
                let on_corner_join = within && {
                    let dx = (x - 20 * scale).min(100 * scale - 1 - x);
                    let dy = (y - 16 * scale).min(64 * scale - 1 - y);
                    dx == dy && dx < scale
                };
                // The two antialiased colors are resolved separately at
                // the diagonal joins. Only their one-byte RGB rounding
                // differences are permitted, never at a straight edge.
                if !strict
                    && name == "mixed"
                    && on_corner_join
                    && a[3] == e[3]
                    && a[..3]
                        .iter()
                        .zip(&e[..3])
                        .all(|(&a, &e)| a.abs_diff(e) <= 1)
                {
                    continue;
                }
                differences += 1;
                first.get_or_insert((x, y, a, e));
            }
            if differences != 0 {
                failures.push(format!(
                    "{name} at {ratio}x: {differences} differences, first {first:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
