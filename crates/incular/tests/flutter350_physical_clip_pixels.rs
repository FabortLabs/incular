#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::CornerRadii;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BeveledRectangleBorder, BorderRadius, BorderSide, BoxShape, Center, ColoredBox, Padding,
    PhysicalModel, PhysicalShape, RepaintBoundary, ShapeBorder, SizedBox, Transform, Widget,
    internal::WidgetTree,
};

const RED: Color = Color::rgba(255, 0, 0, 255);

fn fixture(path: bool, clip: Option<Clip>, rotation: f32) -> Widget {
    let child = ColoredBox::new(
        Color::WHITE,
        RepaintBoundary::new(Center::new(
            SizedBox::square(10.).child(ColoredBox::empty(Color::BLACK)),
        )),
    );
    let body: Widget = if path {
        let outline = BeveledRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(20.))
            .outer_path(Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.)));
        let surface = PhysicalShape::new(outline, RED, child);
        clip.map_or_else(
            || surface.clone(),
            |clip| surface.clone().clip_behavior(clip),
        )
        .into()
    } else {
        let surface = PhysicalModel::new(RED, child).border_radius(CornerRadii::uniform(20.));
        clip.map_or_else(
            || surface.clone(),
            |clip| surface.clone().clip_behavior(clip),
        )
        .into()
    };
    RepaintBoundary::new(ColoredBox::new(
        Color::WHITE,
        Padding::all(
            100.,
            SizedBox::square(100.).child(Transform::rotation(rotation, body)),
        ),
    ))
    .into()
}

#[test]
fn physical_clip_modes_have_the_pinned_corner_and_center_pixels() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical clip readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    let mut mismatches = Vec::new();
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(fixture(false, None, 0.)).unwrap();
    for path in [false, true] {
        for rotation in [0., 1.] {
            let mut color_bleed = Vec::new();
            for mode in [
                None,
                Some(Clip::HardEdge),
                Some(Clip::AntiAlias),
                Some(Clip::AntiAliasWithSaveLayer),
            ] {
                tree.update(boundary, fixture(path, mode, rotation))
                    .unwrap();
                tree.layout(Constraints::tight(Size::new(300., 300.)))
                    .unwrap();
                tree.update_compositor(Instant::now()).unwrap();
                let _ = tree.paint();
                let scene = tree
                    .record_repaint_boundary_for_image(boundary, 1.)
                    .unwrap();
                let pixels = renderer.capture_layer_image(&scene).unwrap();
                assert_eq!((pixels.width, pixels.height), (300, 300));
                assert_eq!(&pixels.rgba8[..4], [255; 4], "{path} {rotation} {mode:?}");
                let center = 4 * (150 * 300 + 150);
                assert_eq!(
                    &pixels.rgba8[center..center + 4],
                    [0, 0, 0, 255],
                    "{path} {rotation} {mode:?}"
                );
                color_bleed.push(pixels.rgba8.chunks_exact(4).filter(|p| p[0] > p[1]).count());
            }
            let [_, _, aa, isolated] = *color_bleed.as_slice() else {
                unreachable!()
            };
            if aa <= isolated || (rotation == 0. && isolated != 0) {
                mismatches.push(format!(
                    "path={path}, rotation={rotation}, red fringe counts={color_bleed:?}"
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn elevated_physical_surfaces_mask_the_backing_once_and_still_cast_a_real_shadow() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for physical shadow readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };

    let view = Size::new(100., 100.);
    let surface = Size::new(40., 40.);
    let outline = BeveledRectangleBorder::new(BorderSide::NONE, BorderRadius::circular(11.5))
        .outer_path(Rect::from_origin_size(Offset::ZERO, surface));
    #[derive(Clone, Copy, Debug)]
    enum Surface {
        Path,
        Oval,
        Rounded,
    }

    let scene = |surface, clip, shadow| {
        let child = ColoredBox::empty(Color::WHITE);
        let body: Widget = match surface {
            Surface::Path => PhysicalShape::new(outline.clone(), RED, child)
                .shadow_color(shadow)
                .elevation(8.)
                .clip_behavior(clip)
                .into(),
            Surface::Oval | Surface::Rounded => PhysicalModel::new(RED, child)
                .shape(if matches!(surface, Surface::Oval) {
                    BoxShape::Circle
                } else {
                    BoxShape::Rectangle
                })
                .border_radius(CornerRadii::uniform(11.5))
                .shadow_color(shadow)
                .elevation(8.)
                .clip_behavior(clip)
                .into(),
        };
        RepaintBoundary::new(ColoredBox::new(
            Color::WHITE,
            Center::new(SizedBox::square(40.).child(body)),
        ))
        .into()
    };
    let bounds = Constraints::tight(view);
    let contains_red = |pixels: &[u8]| pixels.chunks_exact(4).any(|p| p[0] > p[1]);
    for kind in [Surface::Path, Surface::Oval, Surface::Rounded] {
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(scene(kind, Clip::AntiAlias, Color::BLACK))
            .unwrap();
        let capture = |tree: &mut WidgetTree, renderer: &mut WgpuRenderer| {
            tree.layout(bounds).unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            renderer
                .capture_layer_image(
                    &tree
                        .record_repaint_boundary_for_image(boundary, 1.)
                        .unwrap(),
                )
                .unwrap()
                .rgba8
        };
        let aa = capture(&mut tree, &mut renderer);
        assert!(
            contains_red(&aa),
            "{kind:?}: non-isolated edge should show the red backing"
        );

        for shadow in [Color::BLACK, Color::TRANSPARENT] {
            tree.update(boundary, scene(kind, Clip::AntiAliasWithSaveLayer, shadow))
                .unwrap();
            let rgba = capture(&mut tree, &mut renderer);
            assert!(
                !contains_red(&rgba),
                "{kind:?}: backing leaked outside the isolated edge"
            );
            let pixel = |x: usize, y: usize| &rgba[4 * (y * 100 + x)..4 * (y * 100 + x) + 4];
            assert_eq!(pixel(50, 50), [255; 4], "{kind:?}");
            assert_eq!(pixel(10, 10), [255; 4], "{kind:?}");
            if shadow == Color::BLACK {
                let dark = pixel(50, 73);
                assert!(
                    dark[0] < 255 && dark[0] == dark[1] && dark[0] == dark[2],
                    "{kind:?}"
                );
            } else {
                assert_eq!(pixel(50, 73), [255; 4], "{kind:?}");
            }
        }
    }
}
