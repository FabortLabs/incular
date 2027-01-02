#![cfg(feature = "devtools")]

use incular_config::Constraints;
use incular_core::{Color, Rect, Size};
use incular_devtools_protocol::DevWidgetId;
use incular_rendering::{DisplayList, LayerId, LayerTree};
use incular_widgets::{Column, RepaintBoundary, Widget, internal::WidgetTree};
use std::time::Instant;

// Use the exact production helper, including deterministic probe instrumentation.
// The public entry point is exercised separately below, with a mounted tree.
#[path = "../src/tree/retained/picture_owners.rs"]
mod attribution;

type Row = (Option<LayerId>, Option<LayerId>, usize);

fn owner(index: usize) -> Option<DevWidgetId> {
    (!index.is_multiple_of(13)).then(|| DevWidgetId::new(index as u64 + 1, 0))
}

fn baseline(pictures: &[LayerId], rows: &[Row]) -> Vec<Option<DevWidgetId>> {
    baseline_with_probe(pictures, rows, || {})
}

fn baseline_with_probe(
    pictures: &[LayerId],
    rows: &[Row],
    mut probe: impl FnMut(),
) -> Vec<Option<DevWidgetId>> {
    let mut owners = vec![None; pictures.len()];
    let mut found = vec![false; pictures.len()];
    let mut left = pictures.len();
    for &(picture, foreground, render) in rows {
        if left == 0 {
            break;
        }
        for (index, requested) in pictures.iter().enumerate() {
            probe();
            if !found[index] && (picture == Some(*requested) || foreground == Some(*requested)) {
                found[index] = true;
                left -= 1;
                owners[index] = owner(render);
            }
        }
    }
    owners
}

fn fixture(renders: usize, requests: usize) -> (Vec<Row>, Vec<LayerId>) {
    let mut tree = LayerTree::new();
    let mut ids = Vec::new();
    for _ in 0..renders * 2 + 2 {
        ids.push(tree.create_picture(DisplayList::new(), Rect::default()));
    }
    let stale = ids[0];
    tree.remove(stale);
    let recycled = tree.create_picture(DisplayList::new(), Rect::default());
    assert_ne!(stale, recycled);
    assert_eq!(stale.raw() as u32, recycled.raw() as u32);
    ids[0] = recycled;
    let rows = (0..renders)
        .map(|i| (Some(ids[2 * i]), Some(ids[2 * i + 1]), i))
        .collect();
    let pictures = (0..requests)
        .map(|i| match i % 8 {
            0 => stale,
            1 => ids[0],
            2 | 3 => ids[2 * renders - 1],
            4 => ids[2 * renders],
            _ => ids[(i * 97) % (2 * renders)],
        })
        .collect();
    (rows, pictures)
}

#[test]
fn duplicates_missing_generations_and_first_unowned_match() {
    let (mut rows, mut pictures) = fixture(60, 60);
    let first = rows[0].0;
    // First owner has no element. Later owners must not overwrite None,
    // even when one render claims both of its layer slots.
    rows[4] = (first, first, 4);
    pictures.extend([first.unwrap(); 12]);
    assert_eq!(
        attribution::collect(&pictures, rows.iter().copied(), owner, || {}),
        baseline(&pictures, &rows)
    );
    assert_eq!(
        attribution::collect(&[], rows.iter().copied(), owner, || {}),
        vec![]
    );
    for size in [1, 8, 9, 16, 17, 256] {
        let requests: Vec<_> = pictures.iter().copied().cycle().take(size).collect();
        assert_eq!(
            attribution::collect(&requests, rows.iter().copied(), owner, || {}),
            baseline(&requests, &rows)
        );
    }
}

#[test]
fn mounted_picture_ids_keep_visual_order_and_labels() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Column::new(
                (0..24)
                    .map(|_| RepaintBoundary::new(Widget::box_(Size::new(12., 8.), Color::WHITE))),
            )
            .into(),
        )
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 240.)))
        .expect("layout");
    let _ = tree.paint();
    let root_layer = tree.retained_root_layer().expect("retained root");
    let layers = tree.compositor_layers();
    let mut pictures: Vec<_> = layers
        .depth_first_children(root_layer)
        .into_iter()
        .filter(|id| {
            matches!(
                layers.layer(*id),
                Some((incular_rendering::LayerKind::Picture { .. }, _))
            )
        })
        .collect();
    assert!(
        pictures.len() >= 24,
        "expected independently retained pictures"
    );
    let expected: Vec<_> = pictures
        .iter()
        .map(|id| tree.devtools_picture_owners(&[*id])[0])
        .collect();
    assert!(expected.iter().filter(|owner| owner.is_some()).count() >= 24);
    assert_eq!(tree.devtools_picture_owners(&pictures), expected);
    pictures.reverse();
    let expected: Vec<_> = pictures
        .iter()
        .map(|id| tree.devtools_picture_owners(&[*id])[0])
        .collect();
    pictures.extend([pictures[0]; 20]);
    pictures.push(LayerId::canvas_group(12345));
    let mut repeated = expected.clone();
    repeated.extend([expected[0]; 20]);
    repeated.push(None);
    assert_eq!(tree.devtools_picture_owners(&pictures), repeated);
    assert!(tree.element_exists(root));
}

#[test]
fn early_duplicate_matches_and_large_late_matches_do_not_repeat_owner_lookups() {
    let (rows, _) = fixture(1_000, 0);
    // Early matches do not allocate the index; one lookup suffices even
    // though every result has the same first-unowned owner.
    let requests = vec![rows[0].0.unwrap(); 1_000];
    let mut probes = 0;
    let mut lookups = 0;
    let actual = attribution::collect(
        &requests,
        rows.iter().copied(),
        |i| {
            lookups += 1;
            owner(i)
        },
        || probes += 1,
    );
    assert_eq!(actual, baseline(&requests, &rows));
    assert_eq!((probes, lookups), (1_000, 1));

    let requests = vec![rows[999].1.unwrap(); 1_000];
    let mut probes = 0;
    let mut lookups = 0;
    let actual = attribution::collect(
        &requests,
        rows.iter().copied(),
        |i| {
            lookups += 1;
            owner(i)
        },
        || probes += 1,
    );
    assert_eq!(actual, baseline(&requests, &rows));
    assert!(probes < 8_000, "{probes}");
    assert_eq!(lookups, 1);
}

#[test]
fn indexed_first_unmounted_owner_is_terminal_and_exits_before_later_owner() {
    let (mut rows, _) = fixture(50, 0);
    let target = rows[13].1.unwrap();
    rows[6] = (None, None, 6);
    rows[13] = (Some(target), Some(target), 13);
    rows[14] = (Some(target), None, 14);
    let requests = vec![target; 32];
    let mut visited = 0;
    let mut lookups = 0;
    let actual = attribution::collect(
        &requests,
        rows.iter().copied().inspect(|_| visited += 1),
        |i| {
            lookups += 1;
            owner(i)
        },
        || {},
    );
    assert_eq!(actual, vec![None; requests.len()]);
    assert_eq!(actual, baseline(&requests, &rows));
    assert_eq!(lookups, 1);
    assert_eq!(visited, 14);
}

fn sampled_heap(run: impl FnOnce(&mut dyn FnMut())) -> Option<u64> {
    let before = incular_core::memory::heap_stats()?.live_bytes;
    let mut peak = before;
    run(&mut || {
        peak = peak.max(incular_core::memory::heap_stats().unwrap().live_bytes);
    });
    Some(peak - before)
}

#[test]
#[ignore = "deterministic probe counts and process-local timings for engineering"]
fn attribution_cost() {
    for renders in [1_000, 10_000] {
        for count in [1, 8, 256, 1_000] {
            let (rows, pictures) = fixture(renders, count);
            let mut probes = 0usize;
            let mut lookups = 0usize;
            let result = attribution::collect(
                &pictures,
                rows.iter().copied(),
                |i| {
                    lookups += 1;
                    owner(i)
                },
                || probes += 1,
            );
            assert_eq!(result, baseline(&pictures, &rows));
            let baseline_bytes = sampled_heap(|probe| {
                std::hint::black_box(baseline_with_probe(&pictures, &rows, probe));
            });
            let current_bytes = sampled_heap(|probe| {
                std::hint::black_box(attribution::collect(
                    &pictures,
                    rows.iter().copied(),
                    owner,
                    probe,
                ));
            });
            println!(
                "peak requested output+scratch bytes: {baseline_bytes:?} -> {current_bytes:?}"
            );
            let mut old_samples = Vec::new();
            let mut samples = Vec::new();
            for _ in 0..11 {
                let start = Instant::now();
                std::hint::black_box(baseline(&pictures, &rows));
                old_samples.push(start.elapsed().as_nanos());
                let start = Instant::now();
                std::hint::black_box(attribution::collect(
                    &pictures,
                    rows.iter().copied(),
                    owner,
                    || {},
                ));
                samples.push(start.elapsed().as_nanos());
            }
            old_samples.sort_unstable();
            samples.sort_unstable();
            println!(
                "renders={renders} pictures={count} probes={probes} owner_lookups={lookups} old_p50_ns={} old_p95_ns={} p50_ns={} p95_ns={}",
                old_samples[5], old_samples[10], samples[5], samples[10]
            );
        }
    }
}

#[test]
#[ignore = "mounted DevTools attribution cost, excludes renderer and transport"]
fn mounted_attribution_cost() {
    let mut tree = WidgetTree::new();
    tree.mount(
        Column::new(
            (0..1_000)
                .map(|_| RepaintBoundary::new(Widget::box_(Size::new(12., 8.), Color::WHITE))),
        )
        .into(),
    )
    .expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 8_000.)))
        .expect("layout");
    let _ = tree.paint();
    let root_layer = tree.retained_root_layer().expect("root layer");
    let layers = tree.compositor_layers();
    let pictures: Vec<_> = layers
        .depth_first_children(root_layer)
        .into_iter()
        .filter(|id| {
            matches!(
                layers.layer(*id),
                Some((incular_rendering::LayerKind::Picture { .. }, _))
            )
        })
        .collect();
    assert!(pictures.len() >= 1_000);
    let expected: Vec<_> = pictures
        .iter()
        .map(|id| tree.devtools_picture_owners(&[*id])[0])
        .collect();
    assert!(expected.iter().filter(|id| id.is_some()).count() >= 1_000);
    let mut samples = Vec::new();
    for _ in 0..21 {
        let start = Instant::now();
        let actual = tree.devtools_picture_owners(&pictures);
        samples.push(start.elapsed().as_nanos());
        assert_eq!(actual, expected);
    }
    samples.sort_unstable();
    println!(
        "mounted renders={} pictures={} attribution_p50_ns={} attribution_p95_ns={}",
        tree.render_object_count(),
        pictures.len(),
        samples[10],
        samples[19]
    );
}
