//! Flattening retained scenes after repaints, scrolling, or moving layers.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_core::time::{Duration, Instant};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    CornerRadii, DisplayList, DropShadowEffect, FollowerLayer, LayerAnchor, LayerId, LayerLink,
    LayerTree, PaintCommand, RRect, SlotTiming,
};

fn row_rect() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(400., 40.))
}

fn picture(shade: u8) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: row_rect(),
        color: Color::rgba(shade, shade, shade, 255),
    });
    list
}

/// A viewport clip over one scrolled transform holding `rows` placed rows.
fn scrolled_list(rows: usize, faded: bool) -> (LayerTree, LayerId) {
    let mut tree = LayerTree::new();
    let children: Vec<_> = (0..rows)
        .map(|index| {
            let picture = tree.create_picture(picture(index as u8), row_rect());
            let placed =
                tree.create_transform(Transform::translation(Offset::new(0., index as f32 * 40.)));
            let content = if faded {
                let fade = tree.create_opacity(0.8);
                tree.set_children(fade, vec![picture]);
                fade
            } else {
                picture
            };
            tree.set_children(placed, vec![content]);
            placed
        })
        .collect();
    let scroll = tree.create_transform(Transform::IDENTITY);
    tree.set_children(scroll, children);
    let viewport =
        tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(400., 600.)));
    tree.set_children(viewport, vec![scroll]);
    tree.set_root(viewport);
    (tree, scroll)
}

/// A fading page (`depth` nested opacity groups, as stacked route and
/// switcher transitions produce) over `cards` cards, each a rounded clip in
/// a drop shadow in an opacity group. Returns the first card's picture.
fn effect_cards(cards: usize, depth: usize) -> (LayerTree, LayerId) {
    let mut tree = LayerTree::new();
    let mut first = None;
    let children: Vec<_> = (0..cards)
        .map(|index| {
            let picture = tree.create_picture(picture(index as u8), row_rect());
            first.get_or_insert(picture);
            let clip = tree.create_clip_rrect(RRect::new(
                row_rect(),
                incular_rendering::CornerRadii::uniform(8.),
            ));
            tree.set_children(clip, vec![picture]);
            let shadow = tree.create_drop_shadow(DropShadowEffect::new(
                Offset::new(0., 2.),
                4.,
                Color::rgba(0, 0, 0, 80),
            ));
            tree.set_children(shadow, vec![clip]);
            let fade = tree.create_opacity(0.9);
            tree.set_children(fade, vec![shadow]);
            let placed = tree.create_transform(Transform::translation(Offset::new(
                (index % 4) as f32 * 410.,
                (index / 4) as f32 * 50.,
            )));
            tree.set_children(placed, vec![fade]);
            placed
        })
        .collect();
    let mut root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, children);
    for _ in 0..depth {
        let fade = tree.create_opacity(0.5);
        tree.set_children(fade, vec![root]);
        root = fade;
    }
    tree.set_root(root);
    (tree, first.expect("at least one card"))
}

/// `count` placed pictures of `commands` commands each, as a screen of
/// text-heavy rows records them. Returns the first picture.
fn rich_pictures(count: usize, commands: usize) -> (LayerTree, LayerId) {
    let mut tree = LayerTree::new();
    let mut first = None;
    let children: Vec<_> = (0..count)
        .map(|index| {
            let mut list = DisplayList::new();
            for command in 0..commands {
                list.push(PaintCommand::Rect {
                    rect: Rect::from_origin_size(
                        Offset::new(command as f32 * 10., 0.),
                        Size::new(8., 40.),
                    ),
                    color: Color::rgba(command as u8, 0, 0, 255),
                });
            }
            let picture = tree.create_picture(list, row_rect());
            first.get_or_insert(picture);
            let placed = tree.create_transform(Transform::translation(Offset::new(
                (index % 4) as f32 * 410.,
                (index / 4) as f32 * 50.,
            )));
            tree.set_children(placed, vec![picture]);
            placed
        })
        .collect();
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, children);
    tree.set_root(root);
    (tree, first.expect("at least one picture"))
}

/// `depth` moved transforms inside each other around one picture, under a
/// clip, as deeply composed widgets record them. Returns the picture.
fn nested_layers(depth: usize) -> (LayerTree, LayerId) {
    let mut tree = LayerTree::new();
    let content = tree.create_picture(picture(0), row_rect());
    let innermost = tree.create_transform(Transform::translation(Offset::new(1., 0.)));
    tree.set_children(innermost, vec![content]);
    let mut root = innermost;
    for _ in 1..depth {
        let outer = tree.create_transform(Transform::translation(Offset::new(0., 1.)));
        tree.set_children(outer, vec![root]);
        root = outer;
    }
    let viewport =
        tree.create_clip_rect(Rect::from_origin_size(Offset::ZERO, Size::new(400., 600.)));
    tree.set_children(viewport, vec![root]);
    tree.set_root(viewport);
    (tree, content)
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("flatten");
    for depth in [8_usize, 64] {
        let (mut tree, content) = nested_layers(depth);
        let mut wide = false;
        group.bench_with_input(BenchmarkId::new("nested", depth), &depth, |b, _| {
            b.iter(|| {
                // New bounds make the next flatten walk every layer above
                // the picture and work out where each one is again.
                wide = !wide;
                let size = Size::new(if wide { 300. } else { 200. }, 40.);
                tree.update_picture(
                    content,
                    picture(0),
                    Rect::from_origin_size(Offset::ZERO, size),
                );
                std::hint::black_box(tree.flatten())
            });
        });
    }
    for (count, commands) in [(1_000_usize, 1_usize), (1_000, 30)] {
        let (mut tree, first) = rich_pictures(count, commands);
        let mut shade = 0_u8;
        group.bench_with_input(
            BenchmarkId::new("pictures", format!("{count}x{commands}")),
            &count,
            |b, _| {
                b.iter(|| {
                    shade = shade.wrapping_add(1);
                    tree.update_picture(first, picture(shade), row_rect());
                    std::hint::black_box(tree.flatten())
                });
            },
        );
    }
    for rows in [200_usize, 5_000] {
        let (mut tree, scroll) = scrolled_list(rows, false);
        let mut offset = 0.;
        group.bench_with_input(BenchmarkId::new("scroll", rows), &rows, |b, _| {
            b.iter(|| {
                offset = (offset + 7.) % 2_000.;
                tree.update_transform(scroll, Transform::translation(Offset::new(0., -offset)));
                std::hint::black_box(tree.flatten())
            });
        });
    }
    // First pinch-zoom after layout. An isolated group needs fixed world
    // bounds, so even the first scaled frame should keep viewport culling.
    for faded in [false, true] {
        let name = if faded { "zoom_faded" } else { "zoom_plain" };
        group.bench_function(name, |b| {
            b.iter_batched_ref(
                || {
                    let (mut tree, scroll) = scrolled_list(1000, faded);
                    let _ = tree.flatten();
                    (tree, scroll)
                },
                |(tree, scroll)| {
                    tree.update_transform(*scroll, Transform::scale(1.1));
                    tree.flatten()
                },
                criterion::BatchSize::PerIteration,
            );
        });
    }
    for (cards, depth) in [(200_usize, 1_usize), (200, 3), (1_000, 3)] {
        let (mut tree, card) = effect_cards(cards, depth);
        let mut shade = 0_u8;
        group.bench_with_input(
            BenchmarkId::new("effect_cards", format!("{cards}x{depth}")),
            &cards,
            |b, _| {
                b.iter(|| {
                    // One card repaints; everything else is unchanged.
                    shade = shade.wrapping_add(1);
                    tree.update_picture(card, picture(shade), row_rect());
                    std::hint::black_box(tree.flatten())
                });
            },
        );
    }
    group.finish();
}

/// Several labels repaint in one frame among static siblings, as when a few
/// counters tick. `held` keeps the previous frame alive, as a slow presenter
/// does, so nothing can be replaced in place.
fn repaints(c: &mut Criterion) {
    let mut group = c.benchmark_group("repaints");
    for count in [100_usize, 10_000] {
        let mut tree = LayerTree::new();
        let labels: Vec<LayerId> = (0..count)
            .map(|i| tree.create_picture(picture(i as u8), row_rect()))
            .collect();
        let rows = labels.iter().enumerate().map(|(i, &label)| {
            let place = Transform::translation(Offset::new(0., i as f32 * 40.));
            let row = tree.create_transform(place);
            tree.set_children(row, vec![label]);
            row
        });
        let rows: Vec<_> = rows.collect();
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, rows);
        tree.set_root(root);
        let mut shade = 0_u8;
        for changed in [0_usize, 1, 2, 8, 100] {
            for held in [false, true] {
                let name = if held { "held_" } else { "" };
                group.bench_function(format!("{name}{changed}_of_{count}"), |b| {
                    let mut last = None;
                    b.iter(|| {
                        shade = shade.wrapping_add(1);
                        for i in 0..changed {
                            let id = labels[i * (count / changed)];
                            tree.update_picture(id, picture(shade), row_rect());
                        }
                        let list = tree.flatten();
                        last = held.then_some(list);
                    });
                    drop(last);
                });
            }
        }
        // A counter ticks while a neighbour slides.
        let knob = tree.create_picture(picture(1), row_rect());
        let slide = tree.create_transform(Transform::IDENTITY);
        tree.set_children(slide, vec![knob]);
        let scene = tree.create_transform(Transform::IDENTITY);
        tree.set_children(scene, vec![root, slide]);
        tree.set_root(scene);
        group.bench_function(format!("1_beside_slot_of_{count}"), |b| {
            b.iter(|| {
                shade = shade.wrapping_add(1);
                let offset = Offset::new(f32::from(shade), 0.);
                tree.update_transform(slide, Transform::translation(offset));
                tree.update_picture(labels[count / 2], picture(shade), row_rect());
                std::hint::black_box(tree.flatten());
            });
        });
        // A filter can leave the benchmark above out, so move it here too.
        for x in [1., 2.] {
            tree.update_transform(slide, Transform::translation(Offset::new(x, 0.)));
            let _ = tree.flatten();
        }
        assert_eq!(tree.flatten().slot_table().unwrap().entries().len(), 2);
    }
    group.finish();
}

fn moving_rows(count: usize) -> (LayerTree, Vec<LayerId>) {
    let mut tree = LayerTree::new();
    let rows: Vec<_> = (0..count)
        .map(|i| {
            let content = tree.create_picture(picture(i as u8), row_rect());
            let row = tree.create_transform(Transform::IDENTITY);
            tree.set_children(row, vec![content]);
            row
        })
        .collect();
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, rows.clone());
    tree.set_root(root);
    for x in [1., 2.] {
        for (i, &row) in rows.iter().enumerate() {
            tree.update_transform(row, Transform::translation(Offset::new(x, i as f32 * 40.)));
        }
        let _ = tree.flatten();
    }
    assert_eq!(
        tree.flatten().slot_table().unwrap().entries().len(),
        count + 1
    );
    (tree, rows)
}

fn slots(c: &mut Criterion) {
    let mut group = c.benchmark_group("slots");
    for (count, active) in [(1, 1), (200, 0), (200, 1), (200, 200)] {
        let (mut tree, rows) = moving_rows(count);
        let now = Instant::now() + Duration::from_secs(60);
        let timing = SlotTiming::linear(now, Duration::from_millis(300));
        for &row in &rows[..active] {
            assert!(tree.animate_transform(row, Transform::IDENTITY, timing));
        }
        let list = tree.flatten();
        let table = list.slot_table().unwrap();
        group.bench_function(format!("schedule_{active}_of_{count}"), |b| {
            b.iter(|| {
                let now = std::hint::black_box(now);
                // UI frame demand, renderer presentation, and host replay.
                (
                    std::hint::black_box(&tree).slot_animations_end(),
                    std::hint::black_box(table).is_animating(now),
                    table.next_animation_tick(now, Duration::from_millis(16)),
                )
            })
        });
    }
    for (count, moving, animate) in [
        (1, 1, false),
        (200, 1, false),
        (32, 32, false),
        (200, 200, false),
        (200, 200, true),
    ] {
        let (mut tree, rows) = moving_rows(count);
        let mut x = 0.;
        let mode = if animate { "retarget" } else { "move" };
        group.bench_function(format!("{mode}_{moving}_of_{count}"), |b| {
            b.iter(|| {
                x = 1. - x;
                let timing =
                    animate.then(|| SlotTiming::linear(Instant::now(), Duration::from_millis(300)));
                for (i, &row) in rows[..moving].iter().enumerate() {
                    let transform = Transform::translation(Offset::new(x, i as f32 * 40.));
                    if let Some(timing) = timing {
                        assert!(tree.animate_transform(row, transform, timing));
                    } else {
                        tree.update_transform(row, transform);
                    }
                }
                tree.flatten()
            });
        });
    }
    group.finish();
}

/// Semantics publishes overlay anchors before paint, even in scenes where
/// only one row among many is linked to a follower.
fn leaders(c: &mut Criterion) {
    let mut group = c.benchmark_group("leaders");
    for (count, linked) in [(1, 1), (1000, 1), (1000, 200)] {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let rows: Vec<_> = (0..count)
            .map(|i| {
                let row =
                    tree.create_transform(Transform::translation(Offset::new(0., i as f32 * 40.)));
                let mut content = tree.create_picture(picture(i as u8), row_rect());
                if i % (count / linked) == 0 {
                    let anchor = tree.create_leader(LayerLink::new(), row_rect().size);
                    tree.set_children(anchor, vec![content]);
                    content = anchor;
                }
                tree.set_children(row, vec![content]);
                row
            })
            .collect();
        tree.set_children(root, rows);
        tree.set_root(root);
        tree.publish_leader_links();
        group.bench_function(format!("publish_{linked}_of_{count}"), |b| {
            b.iter(|| tree.publish_leader_links());
        });
    }
    group.finish();
}

/// `rows` visible rows with a popup anchored to the first when `linked`.
/// Returns the first row, the last picture and the popup's picture.
fn anchored_popup(rows: usize, linked: bool) -> (LayerTree, [LayerId; 3]) {
    let mut tree = LayerTree::new();
    let link = LayerLink::new();
    let mut last = None;
    let mut children = Vec::new();
    for index in 0..rows {
        let mut content = tree.create_picture(picture(index as u8), row_rect());
        last = Some(content);
        if linked && index == 0 {
            let anchor = tree.create_leader(link.clone(), row_rect().size);
            tree.set_children(anchor, vec![content]);
            content = anchor;
        }
        let row =
            tree.create_transform(Transform::translation(Offset::new(0., index as f32 * 40.)));
        tree.set_children(row, vec![content]);
        children.push(row);
    }
    let first = children[0];
    let popup = tree.create_picture(picture(9), row_rect());
    children.push(if linked {
        let follower = tree.create_follower(FollowerLayer {
            link,
            show_when_unlinked: false,
            offset: Offset::ZERO,
            target_anchor: LayerAnchor::new(0., 1.),
            follower_anchor: LayerAnchor::TOP_LEFT,
            size: row_rect().size,
        });
        tree.set_children(follower, vec![popup]);
        follower
    } else {
        popup
    });
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, children);
    tree.set_root(root);
    let _ = tree.flatten();
    (tree, [first, last.expect("a row"), popup])
}

/// Frames of a scene with an open anchored popup, and the same scene
/// without the link.
fn anchored(c: &mut Criterion) {
    let mut group = c.benchmark_group("anchored");
    for rows in [10, 200, 5000] {
        for linked in [true, false] {
            let name = |frame: &str| {
                let scene = if linked { "linked" } else { "plain" };
                format!("{scene}_{frame}_{rows}")
            };
            let (mut tree, [first, last, popup]) = anchored_popup(rows, linked);
            group.bench_function(name("unchanged"), |b| b.iter(|| tree.flatten()));
            let mut shade = 0_u8;
            for (frame, target) in [("repaint_row", last), ("repaint_popup", popup)] {
                group.bench_function(name(frame), |b| {
                    b.iter(|| {
                        shade = shade.wrapping_add(1);
                        tree.update_picture(target, picture(shade), row_rect());
                        tree.flatten()
                    });
                });
            }
            let mut x = 0.;
            group.bench_function(name("move_anchor"), |b| {
                b.iter(|| {
                    x = 1. - x;
                    // Rotation keeps the unlinked control out of a slot.
                    tree.update_transform(first, Transform::rotation(x * 0.01));
                    tree.flatten()
                });
            });
        }
    }
    group.finish();
}

/// Repaints of one card among many, each in the smooth rounded clip that
/// widgets clip to by default.
fn cards(c: &mut Criterion) {
    let mut group = c.benchmark_group("cards");
    for count in [10, 200] {
        let mut tree = LayerTree::new();
        let mut last = None;
        let cards: Vec<_> = (0..count)
            .map(|index| {
                let content = tree.create_picture(picture(index as u8), row_rect());
                last = Some(content);
                let clip = tree.create_clip_rrect(RRect::new(row_rect(), CornerRadii::uniform(4.)));
                tree.set_children(clip, vec![content]);
                let at = Offset::new(0., index as f32 * 40.);
                let card = tree.create_transform(Transform::translation(at));
                tree.set_children(card, vec![clip]);
                card
            })
            .collect();
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, cards);
        tree.set_root(root);
        let _ = tree.flatten();
        let content = last.expect("a card");
        let mut shade = 0_u8;
        group.bench_function(format!("repaint_{count}"), |b| {
            b.iter(|| {
                shade = shade.wrapping_add(1);
                tree.update_picture(content, picture(shade), row_rect());
                tree.flatten()
            });
        });
    }
    group.finish();
}

/// A row leaves the middle of a list and a new one takes its place in the
/// next frame. Every row has the identity placement of a widget that draws
/// nothing itself.
fn replaced_rows(c: &mut Criterion) {
    fn row(tree: &mut LayerTree, shade: u8) -> [LayerId; 3] {
        let content = tree.create_picture(picture(shade), row_rect());
        let wrapper = tree.create_transform(Transform::IDENTITY);
        tree.set_children(wrapper, vec![content]);
        let at = Offset::new(0., f32::from(shade) * 40.);
        let row = tree.create_transform(Transform::translation(at));
        tree.set_children(row, vec![wrapper]);
        [row, wrapper, content]
    }
    let mut group = c.benchmark_group("replaced_rows");
    for count in [10, 200] {
        let mut tree = LayerTree::new();
        let mut rows: Vec<_> = (0..count)
            .map(|index| row(&mut tree, index as u8))
            .collect();
        let mut children: Vec<_> = rows.iter().map(|row| row[0]).collect();
        let root = tree.create_transform(Transform::IDENTITY);
        tree.set_children(root, &children);
        tree.set_root(root);
        let _ = tree.flatten();
        let middle = count / 2;
        group.bench_function(BenchmarkId::from_parameter(count), |b| {
            b.iter(|| {
                for layer in rows[middle].into_iter().rev() {
                    tree.remove(layer);
                }
                children.remove(middle);
                tree.set_children(root, &children);
                let without = tree.flatten();
                rows[middle] = row(&mut tree, middle as u8);
                children.insert(middle, rows[middle][0]);
                tree.set_children(root, &children);
                (without, tree.flatten())
            });
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench,
    repaints,
    slots,
    leaders,
    anchored,
    cards,
    replaced_rows
);
criterion_main!(benches);
