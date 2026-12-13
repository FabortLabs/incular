//! WGPU compositor readback for overlapping retained overlay partitions.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::collections::{HashMap, HashSet};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand, SurfacePartitionId};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let start = (4 * (y * frame.width + x)) as usize;
    frame.rgba8[start..start + 4].try_into().unwrap()
}

#[test]
fn hoisting_an_earlier_overlay_changes_only_the_overlapping_pixels() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for overlay ordering readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let a = SurfacePartitionId::from_parts(1, 1);
    let b = SurfacePartitionId::from_parts(2, 1);
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(32., 32.));
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::BLACK,
    });
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(8., 8.)),
    });
    list.push(PaintCommand::PushSurfacePartition { id: a });
    let patch = Rect::from_origin_size(Offset::ZERO, Size::new(14., 14.));
    list.push(PaintCommand::Rect {
        rect: patch,
        color: red,
    });
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(2., 2.)),
    });
    list.push(PaintCommand::PushSurfacePartition { id: b });
    list.push(PaintCommand::Rect {
        rect: patch,
        color: blue,
    });
    list.push(PaintCommand::PopSurfacePartition);
    list.push(PaintCommand::PopTransform);
    list.push(PaintCommand::PopSurfacePartition);
    list.push(PaintCommand::PopTransform);

    let order = HashMap::from([(a, 2), (b, 1)]);
    let nested = list.clone().lift_surface_partitions_with_order(&order);
    let hoisted = list.lift_surface_partitions_with_hoisted_order(&order, &HashSet::from([b]));
    for dpr in [1, 2] {
        let mut capture = |commands| {
            let mut tree = LayerTree::new();
            let boundary = tree.create_transform(Transform::IDENTITY);
            let picture = tree.create_picture(commands, bounds);
            tree.set_root(boundary);
            tree.set_children(boundary, vec![picture]);
            let scene = tree
                .record_offset_layer_for_image(boundary, bounds, f64::from(dpr))
                .unwrap();
            let frame = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((frame.width, frame.height), (32 * dpr, 32 * dpr));
            frame
        };
        let before = capture(nested.clone());
        let after = capture(hoisted.clone());
        for y in 0..32 * dpr {
            for x in 0..32 * dpr {
                let covers = |left, right| {
                    let range = left * dpr..right * dpr;
                    range.contains(&x) && range.contains(&y)
                };
                let red = covers(8, 22);
                let blue = covers(10, 24);
                let a = [255, 0, 0, 255];
                let b = [0, 0, 255, 255];
                let black = [0, 0, 0, 255];
                let wanted = [
                    if blue {
                        b
                    } else if red {
                        a
                    } else {
                        black
                    },
                    if red {
                        a
                    } else if blue {
                        b
                    } else {
                        black
                    },
                ];
                assert_eq!(
                    [pixel(&before, x, y), pixel(&after, x, y)],
                    wanted,
                    "({x}, {y}), dpr={dpr}",
                );
            }
        }
    }
}
