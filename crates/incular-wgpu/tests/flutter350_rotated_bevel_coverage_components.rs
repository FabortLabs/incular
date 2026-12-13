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
        // Use the same field as the widget, with no inflated local
        // rectangle hiding a second edge at fractional clip pixels.
        inner.push(PaintCommand::ClipBacking {
            bounds: square,
            color: RED,
        });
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
                let tessellations = renderer.counters().path_fill_tessellations;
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
                    frame.rgba8.as_chunks::<4>().0.iter().any(|pixel| {
                        if component == Component::Stack {
                            pixel[0] == 255 && pixel[1] != 255
                        } else {
                            (1..255).contains(&pixel[3])
                        }
                    }),
                    "the {mode} {name} {route} edge must not be blank"
                );
                if component == Component::Surface {
                    assert_pinned_bevel_pixels(&frame);
                    if mode == "none" {
                        assert_eq!(renderer.counters().path_fill_tessellations, tessellations);
                    }
                }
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

fn assert_pinned_bevel_pixels(frame: &CapturedFrame) {
    let reference = incular_image::ImageHandle::embedded(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/rotated-fill/bevel-saved-surface.png"
    ))
    .unwrap();
    let reference = reference.decoded();
    assert_eq!(frame.rgba8.len(), reference.pixels().len());
    for (i, (actual, expected)) in frame
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.pixels().as_chunks::<4>().0.iter())
        .enumerate()
    {
        let position = (i % 192, i / 192);
        assert_eq!(actual, expected, "bevel at {position:?}");
    }
}

#[test]
fn a_device_scissor_clips_the_contour_before_coverage_quantization() {
    use incular_rendering::{Canvas, Paint};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for clipped scan readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(EXTENT, EXTENT));
    let square = Rect::from_origin_size(Offset::new(-50., -50.), Size::new(100., 100.));
    let scissor = Rect::from_origin_size(Offset::ZERO, Size::new(98., EXTENT));
    let transform = Transform::translation(Offset::new(96., 96.)).then(Transform::rotation(1.));
    let corners = [(-50., -50.), (50., -50.), (50., 50.), (-50., 50.)]
        .map(|p| transform.to_kurbo() * kurbo::Point::from(p));
    let mut vertices = Vec::new();
    let mut prev = corners[3];
    for next in corners {
        if (prev.x < 98.) != (next.x < 98.) {
            vertices.push(prev.lerp(next, (98. - prev.x) / (next.x - prev.x)));
        }
        if next.x < 98. {
            vertices.push(next);
        }
        prev = next;
    }
    assert_eq!(vertices.len(), 4, "control stays on the four-point scan");
    let mut builder = Path::builder();
    builder.move_to(Offset::new(vertices[0].x as f32, vertices[0].y as f32));
    for p in &vertices[1..] {
        builder.line_to(Offset::new(p.x as f32, p.y as f32));
    }
    builder.close();
    let clipped = Arc::new(builder.build());
    let paint = Paint::new().brush(Color::WHITE);
    let output = std::env::var_os("INCULAR_BEVEL_COMPONENT_CAPTURE").map(PathBuf::from);
    let reference = incular_image::ImageHandle::embedded(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/rotated-fill/hard-scissor.png"
    ))
    .unwrap();
    let reference = reference.decoded();
    for route in ["rect", "path", "preclipped-control"] {
        let mut canvas = Canvas::default();
        canvas.save_clip(scissor);
        if route == "preclipped-control" {
            canvas.draw_path(clipped.clone(), &paint, FillRule::NonZero);
        } else {
            canvas.save_transform(transform);
            if route == "path" {
                let mut path = Path::builder();
                path.add_rect(square);
                canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
            } else {
                canvas.draw_rect(square, &paint);
            }
            canvas.restore();
        }
        canvas.restore();
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(canvas.finish(), frame);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let scene = tree.record_offset_layer_for_image(root, frame, 1.).unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        for row in image.rgba8.as_chunks::<{ 192 * 4 }>().0 {
            assert!(row[98 * 4..].iter().all(|&value| value == 0));
        }
        if let Some(output) = &output {
            std::fs::write(
                output.join(format!("wgpu.hard-{route}.child.rgba")),
                &image.rgba8,
            )
            .unwrap();
        }
        assert_eq!(image.rgba8.len(), reference.pixels().len());
        if let Some((i, (actual, expected))) = image
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.pixels().as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (actual, expected))| actual != expected)
        {
            panic!(
                "{route} at ({}, {}): {actual:?} != {expected:?}",
                i % 192,
                i / 192
            );
        }
    }
}

#[test]
fn clip_backing_covers_the_same_fractional_pixels_as_a_solid_field() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for backing field readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(160., 160.));
    let local = Rect::from_origin_size(Offset::new(-50., -50.), Size::new(100., 100.));
    let outer = Rect::from_origin_size(Offset::new(20., 16.), Size::new(80., 128.));
    let outline = bevel();
    for (angle, x, scale) in [(0.31, 80.25, 1.), (-1., 79.5, 1.25), (1., 80.375, 2.)] {
        let render = |renderer: &mut WgpuRenderer, backing: PaintCommand| {
            let mut tree = LayerTree::new();
            let root = tree.create_transform(Transform::IDENTITY);
            let hard = tree.create_clip_rect_with_coverage(outer, ClipCoverage::HardEdge);
            let affine = tree.create_transform(
                Transform::translation(Offset::new(x, 80.25)).then(Transform::rotation(angle)),
            );
            let isolation = tree.create_clip_path_with_coverage(
                outline.clone(),
                FillRule::NonZero,
                ClipCoverage::AntiAliasWithSaveLayer,
            );
            let mut commands = DisplayList::new();
            commands.push(backing);
            let content = tree.create_picture(commands, local);
            tree.set_children(isolation, vec![content]);
            tree.set_children(affine, vec![isolation]);
            tree.set_children(hard, vec![affine]);
            tree.set_children(root, vec![hard]);
            tree.set_root(root);
            let input = tree
                .record_offset_layer_for_image(root, frame, scale)
                .unwrap();
            renderer.capture_layer_image(&input).unwrap()
        };
        let fixed = render(
            &mut renderer,
            PaintCommand::ClipBacking {
                bounds: local,
                color: RED,
            },
        );
        let field = render(
            &mut renderer,
            PaintCommand::HardEdgeRect {
                rect: Rect::from_origin_size(Offset::new(-160., -160.), Size::new(320., 320.)),
                color: RED,
            },
        );
        assert_eq!(fixed.rgba8, field.rgba8, "angle={angle}, dpr={scale}");
        assert!(
            fixed
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| (1..255).contains(&p[3]))
        );
        let right = (100. * scale) as usize;
        assert!(
            fixed
                .rgba8
                .chunks_exact(fixed.width as usize * 4)
                .all(|row| row[right * 4..].iter().all(|v| *v == 0))
        );
    }
}
