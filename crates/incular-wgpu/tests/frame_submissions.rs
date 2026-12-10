//! A frame submits its offscreen groups' passes together, not one by one,
//! so queue writes land before passes recorded earlier run. Every group's
//! instances and effect parameters must keep bytes of their own until the
//! submission: each blurred card shows its own colors, also when there are
//! more effect passes than the parameter ring first holds.
#![cfg(not(target_arch = "wasm32"))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, GaussianBlur, LayerId, LayerTree, PaintCommand};
use incular_wgpu::WgpuRenderer;

const CARD: f32 = 24.;
const GAP: f32 = 8.;
const COLUMNS: usize = 8;

fn card_rect(card: usize) -> Rect {
    let origin = Offset::new(
        (card % COLUMNS) as f32 * (CARD + GAP) + GAP,
        (card / COLUMNS) as f32 * (CARD + GAP) + GAP,
    );
    Rect::from_origin_size(origin, Size::new(CARD, CARD))
}

fn card_color(card: usize) -> Color {
    let step = card as u8;
    Color::rgba(
        step.wrapping_mul(53),
        200u8.wrapping_sub(step.wrapping_mul(29)),
        step.wrapping_mul(17).wrapping_add(60),
        255,
    )
}

fn frame(cards: usize) -> Rect {
    let rows = cards.div_ceil(COLUMNS);
    Rect::from_origin_size(
        Offset::ZERO,
        Size::new(
            COLUMNS as f32 * (CARD + GAP) + GAP,
            rows as f32 * (CARD + GAP) + GAP,
        ),
    )
}

/// `cards` blurred groups. Each holds its card and a corner square, two
/// shapes, so no blur collapses into an analytic blurred rectangle.
fn blurred_cards(cards: usize) -> (LayerTree, LayerId) {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut groups = Vec::with_capacity(cards);
    for card in 0..cards {
        let rect = card_rect(card);
        let mut content = DisplayList::new();
        content.push(PaintCommand::Rect {
            rect,
            color: card_color(card),
        });
        content.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(rect.origin, Size::new(4., 4.)),
            color: Color::rgba(255, 255, 255, 255),
        });
        let blur = tree.create_blur(GaussianBlur::new(1., 1.));
        let picture = tree.create_picture(content, rect);
        tree.set_children(blur, vec![picture]);
        groups.push(blur);
    }
    tree.set_children(root, groups);
    tree.set_root(root);
    (tree, root)
}

fn renderer(test: &str) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for {test}: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn every_blurred_group_keeps_its_own_instances_and_parameters() {
    let Some(mut gpu) = renderer("blurred group colors") else {
        return;
    };
    // Enough blurs that their passes outgrow the parameter ring's first
    // size within one capture.
    let cards = 48;
    let frame = frame(cards);
    let (mut tree, root) = blurred_cards(cards);
    let scene = tree
        .record_offset_layer_for_image(root, frame, 1.)
        .expect("blurred cards");
    let width = frame.size.width as usize;
    for pass in 0..2 {
        let pixels = gpu.capture_layer_image(&scene).expect("capture").rgba8;
        for card in 0..cards {
            let rect = card_rect(card);
            let x = (rect.origin.x + CARD * 0.75) as usize;
            let y = (rect.origin.y + CARD * 0.75) as usize;
            let start = 4 * (y * width + x);
            let got = &pixels[start..start + 4];
            let want = card_color(card);
            let close = |a: u8, b: u8| a.abs_diff(b) <= 2;
            assert!(
                close(got[0], want.red)
                    && close(got[1], want.green)
                    && close(got[2], want.blue)
                    && got[3] == 255,
                "capture {pass}: card {card} is {got:?}, expected {want:?}"
            );
        }
    }
}
