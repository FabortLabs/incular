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
