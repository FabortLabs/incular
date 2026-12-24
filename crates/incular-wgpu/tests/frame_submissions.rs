//! A frame submits its offscreen groups' passes together, not one by one,
//! so queue writes land before passes recorded earlier run. Every group's
//! instances and effect parameters must keep bytes of their own until the
//! submission: each blurred card shows its own colors, also when there are
//! more effect passes than the parameter ring first holds. Passes a
//! failed frame recorded still run, since caches already name their
//! targets. Small writes wait for the submission and those that continue
//! each other go to the queue as one, still in their own places: a wide
//! blur's passes each read the parameters written for them.
#![cfg(not(target_arch = "wasm32"))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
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
    colored_cards(cards, card_color)
}

fn colored_cards(cards: usize, color: impl Fn(usize) -> Color) -> (LayerTree, LayerId) {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut groups = Vec::with_capacity(cards);
    for card in 0..cards {
        let rect = card_rect(card);
        let mut content = DisplayList::new();
        content.push(PaintCommand::Rect {
            rect,
            color: color(card),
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
    for pass in 0..2 {
        let pixels = gpu.capture_layer_image(&scene).expect("capture").rgba8;
        assert_cards(
            &pixels,
            frame.size.width as usize,
            cards,
            &format!("capture {pass}"),
        );
    }
}

#[test]
fn a_failed_frame_still_runs_the_groups_it_recorded() {
    let Some(mut gpu) = renderer("failed frame groups") else {
        return;
    };
    let cards = 16;
    let frame = frame(cards);
    gpu.resize(PhysicalSize::new(
        frame.size.width as u32,
        frame.size.height as u32,
    ));
    let (mut tree, _) = blurred_cards(cards);
    // The groups render before lowering reaches the stray pop and fails.
    let mut failing = tree.flatten();
    failing.push(PaintCommand::PopOpacity);
    assert!(
        gpu.render(&failing, 1.).is_err(),
        "a stray pop fails the frame"
    );
    // The next frame reuses the groups' retained results, so they must
    // hold the failed frame's pixels.
    let before = gpu.counters();
    gpu.request_capture();
    gpu.render(&tree.flatten(), 1.).expect("frame");
    let after = gpu.counters();
    assert_eq!(
        after.offscreen_render_passes, before.offscreen_render_passes,
        "the groups are not rendered again"
    );
    let captured = gpu
        .take_capture()
        .expect("capture requested")
        .expect("capture");
    assert_cards(
        &captured.rgba8,
        captured.width as usize,
        cards,
        "after a failed frame",
    );
}

#[test]
fn recolored_groups_share_their_queue_writes() {
    let Some(mut gpu) = renderer("recolored groups") else {
        return;
    };
    let cards = 16;
    let frame = frame(cards);
    let mut capture = |color: fn(usize) -> Color| {
        let (mut tree, root) = colored_cards(cards, color);
        let scene = tree
            .record_offset_layer_for_image(root, frame, 1.)
            .expect("blurred cards");
        let before = gpu.counters();
        let pixels = gpu.capture_layer_image(&scene).expect("capture").rgba8;
        let after = gpu.counters();
        assert_ne!(after.buffer_uploads, before.buffer_uploads);
        (
            pixels,
            after.queue_buffer_writes - before.queue_buffer_writes,
        )
    };
    capture(|card| card_color(card + 1));
    // Only the colors change, so unchanged bytes lie between the groups'
    // instances. A write still covers the groups of a whole submission.
    let (pixels, writes) = capture(card_color);
    assert!(
        writes < cards as u64,
        "{cards} groups took {writes} queue writes"
    );
    assert_cards(&pixels, frame.size.width as usize, cards, "recolored");
}

#[test]
fn a_wide_blur_reads_each_pass_parameters() {
    let Some(mut gpu) = renderer("wide blur parameters") else {
        return;
    };
    let side = 160.;
    let card = Rect::from_origin_size(Offset::new(48., 48.), Size::new(side, side));
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(side + 96., side + 96.));
    let color = Color::rgba(40, 170, 220, 255);
    let mut tree = LayerTree::new();
    let mut content = DisplayList::new();
    content.push(PaintCommand::Rect { rect: card, color });
    // Wide enough to downsample, blur each axis and upsample: several
    // passes, each with parameters of its own.
    let blur = tree.create_blur(GaussianBlur::new(12., 12.));
    let picture = tree.create_picture(content, card);
    tree.set_children(blur, vec![picture]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![blur]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, frame, 1.)
        .expect("blurred card");
    let before = gpu.counters();
    let pixels = gpu.capture_layer_image(&scene).expect("capture").rgba8;
    let after = gpu.counters();
    let passes = [
        after.blur_downsample_passes - before.blur_downsample_passes,
        after.blur_horizontal_passes - before.blur_horizontal_passes,
        after.blur_vertical_passes - before.blur_vertical_passes,
        after.blur_upsample_passes - before.blur_upsample_passes,
    ];
    assert!(
        passes.iter().sum::<u64>() >= 3,
        "the blur takes several passes, took {passes:?}"
    );
    // Across the card's left edge alpha follows the blur's step response,
    // 255 * cdf(d / sigma), which every pass's parameters shape.
    let width = frame.size.width as usize;
    let y = (card.origin.y + side / 2.) as usize;
    for (d, want) in [
        (-24, 6),
        (-12, 40),
        (-6, 79),
        (0, 128),
        (6, 176),
        (12, 215),
        (24, 249),
    ] {
        let x = (card.origin.x as i32 + d) as usize;
        let alpha = pixels[4 * (y * width + x) + 3];
        assert!(
            alpha.abs_diff(want) <= 8,
            "{d} px from the edge alpha is {alpha}, expected about {want}"
        );
    }
    // The center is beyond the blur's reach from every edge.
    let center = 4 * (y * width + (card.origin.x + side / 2.) as usize);
    let got = &pixels[center..center + 4];
    let close = |a: u8, b: u8| a.abs_diff(b) <= 2;
    assert!(
        close(got[0], color.red)
            && close(got[1], color.green)
            && close(got[2], color.blue)
            && got[3] == 255,
        "the blurred center is {got:?}, expected {color:?}"
    );
}

/// Checks each card's color, sampled away from its white corner and inside
/// the blur's reach.
fn assert_cards(pixels: &[u8], width: usize, cards: usize, when: &str) {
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
            "{when}: card {card} is {got:?}, expected {want:?}"
        );
    }
}
