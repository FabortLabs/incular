//! Separate anti-aliased coverage of the surface, child and combined draw.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::{path::PathBuf, sync::Arc};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{ClipCoverage, DisplayList, FillRule, LayerTree, PaintCommand, Path};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const EXTENT: f32 = 192.;
const RED: Color = Color::rgba(255, 0, 0, 255);

fn bevel() -> Arc<Path> {
    let points = [
        (-30., -50.),
        (30., -50.),
        (50., -30.),
        (50., 30.),
        (30., 50.),
        (-30., 50.),
        (-50., 30.),
        (-50., -30.),
    ];
    let mut path = Path::builder();
    path.move_to(Offset::new(points[0].0, points[0].1));
    for (x, y) in points.into_iter().skip(1) {
        path.line_to(Offset::new(x, y));
    }
    path.close();
    Arc::new(path.build())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Component {
    Surface,
    Child,
    Stack,
}

fn capture(
    renderer: &mut WgpuRenderer,
    path: Arc<Path>,
    coverage: Option<ClipCoverage>,
    component: Component,
    contour_child: bool,
) -> CapturedFrame {
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(EXTENT, EXTENT));
    let square = Rect::from_origin_size(Offset::new(-50., -50.), Size::new(100., 100.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let rotated = tree.create_transform(
        Transform::translation(Offset::new(96., 96.)).then(Transform::rotation(1.)),
    );
    let rect = |rect, color| PaintCommand::Rect { rect, color };
    if component == Component::Stack {
        let mut backdrop = DisplayList::new();
        backdrop.push(rect(frame, Color::WHITE));
        let picture = tree.create_picture(backdrop, frame);
        tree.set_children(root, vec![picture, rotated]);
    } else {
        tree.set_children(root, vec![rotated]);
    }
    let mut outer_children = Vec::new();
    let isolate = coverage == Some(ClipCoverage::AntiAliasWithSaveLayer);
    if component != Component::Child && !isolate {
        let mut backing = DisplayList::new();
        backing.push(PaintCommand::FillPath {
            path: path.clone(),
            brush: incular_rendering::Brush::Solid(RED),
            fill_rule: FillRule::NonZero,
        });
        outer_children.push(tree.create_picture(backing, square));
    }
    let mut inner = DisplayList::new();
    if component != Component::Child && isolate {
        // Fill beyond the whole bevel, so only the isolation mask shades
        // the red edge. This is the bounded equivalent of drawPaint.
        inner.push(rect(
            Rect::from_origin_size(Offset::new(-52., -52.), Size::new(104., 104.)),
            RED,
        ));
    }
    if component != Component::Surface {
        inner.push(if contour_child {
            PaintCommand::CanvasRect {
                rect: square,
                color: Color::WHITE,
            }
        } else {
            rect(square, Color::WHITE)
        });
    }
    let paint = tree.create_picture(inner, square);
    if let Some(coverage) = coverage {
        let clip = tree.create_clip_path_with_coverage(path, FillRule::NonZero, coverage);
        tree.set_children(clip, vec![paint]);
        outer_children.push(clip);
    } else {
        outer_children.push(paint);
    }
    tree.set_children(rotated, outer_children);
    tree.set_root(root);
    let scene = tree.record_offset_layer_for_image(root, frame, 1.).unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn rotated_bevel_exposes_surface_child_and_composited_edges_separately() {
    let output = std::env::var_os("INCULAR_BEVEL_COMPONENT_CAPTURE").map(PathBuf::from);
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for bevel coverage readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let bevel = bevel();
    for (mode, coverage) in [
        ("none", None),
        ("hard", Some(ClipCoverage::HardEdge)),
        ("aa", Some(ClipCoverage::AntiAlias)),
        ("saved", Some(ClipCoverage::AntiAliasWithSaveLayer)),
    ] {
        for (name, component) in [
            ("surface", Component::Surface),
            ("child", Component::Child),
            ("stack", Component::Stack),
        ] {
            for (route, contour_child) in [("retained", false), ("canvas", true)] {
                if contour_child && component == Component::Surface {
                    continue;
                }
                let frame = capture(
                    &mut renderer,
                    bevel.clone(),
                    coverage,
                    component,
                    contour_child,
                );
                assert_eq!((frame.width, frame.height), (192, 192));
                let center = 4 * (96 * frame.width as usize + 96);
                assert_eq!(
                    &frame.rgba8[center..center + 4],
                    if component == Component::Surface {
                        &[255, 0, 0, 255]
                    } else {
                        &[255; 4]
                    },
                    "{mode} {name} {route} center",
                );
                assert_eq!(
                    &frame.rgba8[..4],
                    if component == Component::Stack {
                        &[255; 4]
                    } else {
                        &[0; 4]
                    }
                );
                assert!(
                    frame.rgba8.chunks_exact(4).any(|pixel| {
                        if component == Component::Stack {
                            pixel[0] == 255 && pixel[1] != 255
                        } else {
                            (1..255).contains(&pixel[3])
                        }
                    }),
                    "the {mode} {name} {route} edge must not be blank"
                );
                if let Some(output) = &output {
                    std::fs::write(
                        output.join(format!("wgpu.{mode}.{name}.{route}.rgba")),
                        frame.rgba8,
                    )
                    .unwrap();
                }
            }
        }
    }
}
