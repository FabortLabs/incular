//! Real production allocator and map retirement work; synthetic mask sizes
//! isolate packing from fonts/rasterization, then shaped text exercises the
//! actual raster cache. No GPU needed for these allocation/trim probes.
use super::*;
use incular_text::{TextAlign, TextEngine, TextStyle};
use std::collections::HashSet;
use std::time::Instant;

fn key(i: u32, varied: bool) -> GlyphInstanceKey {
    GlyphInstanceKey {
        base: GlyphCacheKey {
            font: FontId(u64::from(i / 65536) + 1),
            glyph: i as u16,
            physical_size: 24,
            fractional_size: 0,
            phase: [0, 0],
        },
        location: if varied {
            FontLocation::from_normalized_coordinates(&[2048])
        } else {
            FontLocation::default()
        },
    }
}

fn packing(
    atlas: &mut GlyphAtlas,
    sizes: impl Iterator<Item = (u16, u16)>,
) -> (usize, usize, u128) {
    let mut live: Vec<AtlasEntry> = Vec::new();
    let mut elapsed = Vec::new();
    let mut count = 0;
    for (width, height) in sizes {
        let start = Instant::now();
        let entry = atlas
            .allocate(width, height, 0, 0, &HashSet::new())
            .unwrap();
        elapsed.push(start.elapsed().as_nanos());
        if let Some(page) = atlas.pages.get_mut(usize::from(entry.page)) {
            atlas.tick += 1;
            page.last_use = atlas.tick;
        }
        live.retain(|e| atlas.page_generation(e.page) == Some(e.generation));
        let [x, y, w, h] = entry.allocation_rect();
        let side = atlas.page_side(entry.page, entry.generation).unwrap();
        assert!(x + w <= side && y + h <= side);
        for existing in live.iter().filter(|e| e.page == entry.page) {
            let [ox, oy, ow, oh] = existing.allocation_rect();
            assert!(
                x + w <= ox || ox + ow <= x || y + h <= oy || oy + oh <= y,
                "overlapping padded allocations {entry:?} / {existing:?}"
            );
        }
        live.push(entry);
        count += 1;
        for _ in 0..5 {
            atlas.release_frame_protection();
        }
    }
    elapsed.sort_unstable();
    (count, live.len(), elapsed[elapsed.len() * 95 / 100])
}

#[test]
fn packing_measurement() {
    let pattern = [
        (900, 250),
        (200, 900),
        (200, 900),
        (200, 900),
        (200, 900),
        (200, 900),
        (800, 130),
        (800, 130),
        (800, 130),
        (800, 130),
        (800, 130),
        (30, 18),
        (90, 80),
        (510, 510),
        (40, 21),
    ];
    for budget in [1, 4, 16] {
        for (name, sizes) in [
            (
                "mixed",
                pattern.into_iter().cycle().take(90).collect::<Vec<_>>(),
            ),
            ("homogeneous", vec![(126, 126); 90]),
            ("tiny", vec![(12, 12); 90]),
        ] {
            let mut atlas = GlyphAtlas::with_max_pages(budget);
            let (count, live, p95) = packing(&mut atlas, sizes.into_iter());
            let m = atlas.memory();
            let c = atlas.counters();
            if name == "mixed" {
                match budget {
                    1 => assert_eq!(c.glyph_page_evictions, 24),
                    4 => assert!(c.glyph_page_evictions <= 14),
                    16 => assert!(c.glyph_page_evictions <= 2),
                    _ => unreachable!(),
                }
            } else if name == "homogeneous" {
                assert_eq!(c.glyph_page_evictions, u64::from(budget == 1));
            } else {
                assert_eq!(c.glyph_page_evictions, 0);
                assert_eq!(m.normal_pages, 1);
            }
            eprintln!(
                "packing {name} budget={budget} count={count} live={live} pages={}/{} bytes={} waste={} evictions={} slots={} p95_ns={p95}",
                m.normal_pages,
                m.oversize_pages,
                m.normal_bytes + m.oversize_bytes,
                (m.normal_bytes + m.oversize_bytes) as u64
                    - m.normal_allocated_area
                    - m.oversize_allocated_area,
                c.glyph_page_evictions,
                atlas.page_count()
            );
        }
    }
    let mut compact = GlyphAtlas::for_shared_renderer();
    let _ = packing(
        &mut compact,
        [
            (460, 100),
            (200, 450),
            (900, 250),
            (200, 900),
            (800, 130),
            (20, 20),
        ]
        .into_iter(),
    );
    eprintln!("compact packing memory={:?}", compact.memory());
}

#[test]
fn shaped_raster_measurement() {
    let mut engine = TextEngine::new();
    let mut runs = Vec::new();
    for (s, size) in [
        ("W", 600.),
        ("W", 601.),
        ("l", 1024.),
        ("l", 1023.),
        ("l", 1022.),
        ("l", 1021.),
        ("l", 1020.),
        ("l", 1019.),
        ("l", 1018.),
        ("l", 1017.),
        ("l", 1016.),
        ("l", 1015.),
        ("W", 480.),
        ("W", 680.),
        ("W", 160.),
        ("漢字", 240.),
        ("🙂", 220.),
        ("🎵", 90.),
        ("i", 15.),
        ("•", 92.),
        ("A", 24.),
        (" ", 24.),
    ] {
        let style = TextStyle {
            size,
            ..TextStyle::default()
        };
        runs.extend(
            engine
                .layout(s, &style, None, TextAlign::Start)
                .lines
                .iter()
                .flat_map(|l| l.runs.iter().cloned()),
        );
    }
    for budget in [1, 4, 16] {
        let mut atlas = GlyphAtlas::with_max_pages(budget);
        let mut elapsed = Vec::new();
        let mut unsupported = 0;
        let mut first = Vec::new();
        for epoch in 0..2 {
            for run in &runs {
                for glyph in run.glyphs.iter() {
                    let t = Instant::now();
                    let outcome = atlas.lookup_or_rasterize(run, glyph.id, 1., &HashSet::new());
                    elapsed.push(t.elapsed().as_nanos());
                    if let Some(r) = outcome {
                        if epoch == 0 {
                            first.push((r.entry.width, r.entry.height));
                        }
                    } else {
                        unsupported += 1;
                    }
                    for _ in 0..5 {
                        atlas.release_frame_protection();
                    }
                }
            }
        }
        elapsed.sort_unstable();
        let m = atlas.memory();
        let c = atlas.counters();
        eprintln!(
            "raster budget={budget} masks={first:?} unsupported={unsupported} pages={}/{} bytes={} wasted={} evictions={} raster={} uploads={} hits={} p95_ns={}",
            m.normal_pages,
            m.oversize_pages,
            m.normal_bytes + m.oversize_bytes,
            (m.normal_bytes + m.oversize_bytes) as u64
                - m.normal_allocated_area
                - m.oversize_allocated_area,
            c.glyph_page_evictions,
            c.glyphs_rasterized,
            c.glyph_atlas_uploads,
            c.glyph_cache_hits,
            elapsed[elapsed.len() * 95 / 100]
        );
    }
}

fn trim_fixture(n: usize, per_page: usize, sparse: bool) -> GlyphAtlas {
    let mut atlas = GlyphAtlas::with_max_pages(n);
    atlas.pages = (0..n)
        .map(|i| {
            let mut p = AtlasPage::normal();
            p.last_use = ((i * 17) % n) as u64;
            p.generation = 5;
            p
        })
        .collect();
    for i in 0..n * per_page {
        let k = key(i as u32, i % 3 == 0);
        let page = (i % n) as u16;
        atlas.entries.insert(
            k,
            AtlasEntry {
                page,
                x: 1,
                y: 1,
                width: 2,
                height: 2,
                atlas_class: GlyphAtlasClass::Normal,
                bearing_x: 0,
                bearing_y: 0,
                generation: 5,
            },
        );
    }
    // Preserve a high-capacity table while most entries have disappeared.
    if sparse {
        for i in 0..(n * per_page) {
            if i % 8 != 0 {
                atlas.entries.remove(&key(i as u32, i % 3 == 0));
            }
        }
    }
    atlas.entries.insert(
        key(1_000_000, false),
        AtlasEntry {
            page: 0,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            atlas_class: GlyphAtlasClass::Normal,
            bearing_x: 0,
            bearing_y: 0,
            generation: 5,
        },
    );
    atlas
}

#[test]
fn trim_measurement() {
    for (n, limit, sparse) in [
        (1, 0, false),
        (16, 1, false),
        (64, 0, false),
        (64, 1, true),
        (64, 63, false),
    ] {
        let mut durations = Vec::new();
        for repetition in 0..5 {
            let mut atlas = trim_fixture(n, 256, sparse);
            let protected: HashSet<_> = if limit == 1 && n > 1 {
                [1].into()
            } else {
                HashSet::new()
            };
            let before = atlas.memory().normal_bytes;
            let mut victims: Vec<_> = atlas
                .pages
                .iter()
                .enumerate()
                .filter(|(i, _)| !protected.contains(&(*i as u16)))
                .map(|(i, p)| (p.last_use, i))
                .collect();
            victims.sort_unstable();
            victims.truncate(n - limit);
            let expected: Vec<_> = victims
                .iter()
                .flat_map(|&(_, i)| {
                    atlas
                        .entries
                        .default_instances
                        .iter()
                        .filter(move |(_, e)| usize::from(e.page) == i)
                        .map(|(k, _)| (*k).into())
                        .chain(
                            atlas
                                .entries
                                .varied_instances
                                .iter()
                                .filter(move |(_, e)| usize::from(e.page) == i)
                                .map(|(k, _)| k.clone()),
                        )
                })
                .collect();
            let start = Instant::now();
            atlas.set_max_pages(limit, &protected);
            durations.push(start.elapsed().as_nanos());
            assert_eq!(atlas.take_retired_instance_keys(), expected);
            assert_eq!(atlas.live_page_count(), limit);
            assert_eq!(atlas.trim_probe.sweeps, 1);
            assert_eq!(
                before - atlas.memory().normal_bytes,
                (n - limit) * 1024 * 1024
            );
            assert_eq!(atlas.eviction_revision(), (n - limit) as u64);
            for (_, i) in victims {
                assert_eq!(atlas.page_generation(i as u16), None);
                assert_eq!(atlas.pages[i].generation, 6);
            }
            for &i in &protected {
                assert_eq!(atlas.page_generation(i), Some(5));
            }
            if repetition == 0 {
                eprintln!(
                    "trim {n}->{limit} sparse={sparse} retired={} bytes={} sweeps={} visits={} capacity_sum={} scratch_peak={}",
                    expected.len(),
                    before - atlas.memory().normal_bytes,
                    atlas.trim_probe.sweeps,
                    atlas.trim_probe.live_visits,
                    atlas.trim_probe.capacity_sum,
                    atlas.trim_probe.scratch_bytes
                );
            }
        }
        durations.sort_unstable();
        eprintln!("trim {n}->{limit} sparse={sparse} p95_ns={}", durations[4]);
    }
}

#[test]
fn full_newest_page_reuses_older_protected_shelf_without_mutating_failed_probe() {
    let mut atlas = GlyphAtlas::with_max_pages(2);
    let first = atlas.allocate(900, 250, 0, 0, &Default::default()).unwrap();
    let mut protected = HashSet::from([first.page]);
    for _ in 0..5 {
        let tall = atlas.allocate(200, 1022, 2, -3, &protected).unwrap();
        assert_eq!(tall.page, 1);
        protected.insert(tall.page);
    }
    let newest = &atlas.pages[1];
    assert_eq!(newest.row_height, 1024);
    let cursor = (
        newest.next_x,
        newest.next_y,
        newest.row_height,
        newest.allocated_area,
    );
    let before = atlas.counters();
    assert!(atlas.prefetch_room());
    atlas.prefetching = true;
    let medium = atlas.allocate(800, 130, 5, -4, &protected).unwrap();
    atlas.prefetching = false;
    assert_eq!(medium.page, first.page);
    assert_eq!(medium.generation, first.generation);
    assert_eq!(medium.allocation_rect(), [0, 252, 802, 132]);
    assert_eq!((medium.bearing_x, medium.bearing_y), (5, -4));
    let newest = &atlas.pages[1];
    assert_eq!(
        (
            newest.next_x,
            newest.next_y,
            newest.row_height,
            newest.allocated_area
        ),
        cursor
    );
    assert_eq!(
        atlas.counters().glyph_page_evictions,
        before.glyph_page_evictions
    );
    assert_eq!(
        atlas.counters().glyph_budget_growths,
        before.glyph_budget_growths
    );
    assert_eq!(atlas.page_count(), 2);
    assert_eq!(atlas.page_generation(first.page), Some(first.generation));
    // A genuinely oversize mask must never take a normal shelf.
    let oversize = atlas.allocate(510, 510, 0, 0, &protected);
    if let Some(entry) = oversize {
        assert_eq!(entry.atlas_class, GlyphAtlasClass::Oversize);
        assert!(!protected.contains(&entry.page));
    }
    assert_eq!(atlas.page_generation(first.page), Some(first.generation));
}

#[test]
fn trim_protected_excess_preserves_pending_drain_and_rejects_old_epochs() {
    let mut atlas = trim_fixture(16, 32, false);
    let protect = HashSet::from([0, 3, 7]);
    let expected = |atlas: &GlyphAtlas, filter: &dyn Fn(usize) -> bool| {
        let mut victims: Vec<_> = atlas
            .pages
            .iter()
            .enumerate()
            .filter(|(i, p)| p.resident && filter(*i))
            .map(|(i, p)| (p.last_use, i))
            .collect();
        victims.sort_unstable();
        victims
            .into_iter()
            .flat_map(|(_, i)| {
                atlas
                    .entries
                    .default_instances
                    .iter()
                    .filter(move |(_, e)| usize::from(e.page) == i)
                    .map(|(k, _)| (*k).into())
                    .chain(
                        atlas
                            .entries
                            .varied_instances
                            .iter()
                            .filter(move |(_, e)| usize::from(e.page) == i)
                            .map(|(k, _)| k.clone()),
                    )
            })
            .collect::<Vec<_>>()
    };
    let mut drain = expected(&atlas, &|i| !protect.contains(&(i as u16)));
    atlas.set_max_pages(0, &protect);
    assert_eq!(atlas.live_page_count(), 3);
    assert!(atlas.over_budget);
    assert_eq!(atlas.trim_probe.sweeps, 1);
    assert_eq!(atlas.eviction_revision(), 13);
    // Leave the first batch queued. Retiring the remaining protected
    // pages after presentation must append, not reorder prior keys.
    drain.extend(expected(&atlas, &|_| true));
    atlas.release_frame_protection();
    assert_eq!(atlas.take_retired_instance_keys(), drain);
    assert_eq!(atlas.trim_probe.sweeps, 2);
    assert_eq!(atlas.eviction_revision(), 16);
    assert_eq!(atlas.live_page_count(), 0);
    assert_eq!(atlas.entries.len(), 0);
    assert!(!atlas.over_budget);
    assert!(atlas.take_retired_instance_keys().is_empty());
    atlas.set_max_pages(2, &Default::default());
    let replacement = atlas.allocate(10, 10, 0, 0, &Default::default()).unwrap();
    assert_eq!(replacement.page, 0);
    assert_eq!(replacement.generation, 6);
    assert!(!atlas.touch_pages(&[(0, 5)]));
    assert!(atlas.touch_pages(&[(0, 6)]));
}

#[test]
fn earlier_compact_page_is_reused_without_resizing_or_changing_uvs() {
    let mut atlas = GlyphAtlas::for_shared_renderer();
    atlas.set_max_pages(2, &Default::default());
    let first = atlas.allocate(460, 100, 0, 0, &Default::default()).unwrap();
    assert_eq!(atlas.page_side(first.page, first.generation), Some(512));
    let mut protect = HashSet::from([first.page]);
    for _ in 0..5 {
        let tall = atlas.allocate(200, 900, 0, 0, &protect).unwrap();
        assert_eq!(tall.page, 1);
        protect.insert(tall.page);
    }
    let entry = atlas.allocate(450, 150, 0, 0, &protect).unwrap();
    assert_eq!(entry.page, first.page);
    assert_eq!(entry.generation, first.generation);
    assert_eq!(entry.allocation_rect(), [0, 102, 452, 152]);
    assert_eq!(atlas.page_side(entry.page, entry.generation), Some(512));
    assert_eq!(atlas.memory().normal_bytes, 512 * 512 + 1024 * 1024);
    assert_eq!(atlas.counters().glyph_page_evictions, 0);
    assert_eq!(atlas.counters().glyph_budget_growths, 0);
}
