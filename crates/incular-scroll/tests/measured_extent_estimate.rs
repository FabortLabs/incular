use incular_scroll::MeasuredExtentIndex;

#[test]
fn dense_moves_match_remove_then_insert_across_chunk_boundaries() {
    const LEN: usize = 777;
    let index = MeasuredExtentIndex::new(LEN, 20.);
    assert!(index.set_alternating_unmeasured_estimate(20., 0.));
    let mut rows = vec![None; LEN];
    for (i, row) in rows.iter_mut().enumerate() {
        if i % 7 == 0 {
            let exact = if i % 2 == 0 {
                -0.
            } else {
                (i % 31) as f32 * 0.25
            };
            assert!(index.set_measured_extent(i, exact));
            *row = Some(exact);
        }
    }
    for (from, to) in [
        (255, 256),
        (256, 255),
        (0, 776),
        (776, 0),
        (12, 32),
        (32, 12),
        (500, 770),
        (770, 500),
        (768, 776),
        (776, 768),
    ] {
        assert!(index.move_item(from, to));
        let moved = rows.remove(from);
        rows.insert(to, moved);
        let mut edge = 0.;
        for (i, &value) in rows.iter().enumerate() {
            assert_eq!(
                index.measured_extent(i).map(f32::to_bits),
                value.map(f32::to_bits)
            );
            assert_eq!(index.offset_for_index(i), edge);
            let extent = value.unwrap_or(if i % 2 == 0 { 20. } else { 0. });
            if extent > 0. {
                assert_eq!(index.index_at_offset(edge + extent / 2.), Some(i));
            }
            edge += extent;
        }
        assert_eq!(index.total_extent(), edge);
    }
    assert!(!index.move_item(LEN, 2));
    assert!(!index.move_item(2, LEN));
    assert!(!index.move_item(2, 2));
}

#[test]
fn changing_the_provisional_extent_preserves_actual_sizes_and_chunk_lookups() {
    let index = MeasuredExtentIndex::new(620, 48.);
    assert!(index.set_measured_extent(0, 0.));
    assert!(index.set_measured_extent(255, 40.));
    assert!(index.set_measured_extent(256, 12.));
    assert!(index.set_measured_extent(501, 7.));
    let before = index.metrics();
    assert!(index.set_unmeasured_estimate(300.));
    assert!(!index.set_unmeasured_estimate(300.));
    assert!(!index.set_unmeasured_estimate(0.));
    assert!(!index.set_unmeasured_estimate(f32::INFINITY));
    assert_eq!(index.metrics(), before);

    let mut expected = vec![300.; 620];
    for (i, extent) in [(0, 0.), (255, 40.), (256, 12.), (501, 7.)] {
        assert_eq!(index.measured_extent(i), Some(extent));
        expected[i] = extent;
    }
    let check = |expected: &[f32]| {
        let mut edge = 0.;
        for (i, &extent) in expected.iter().enumerate() {
            assert_eq!(index.offset_for_index(i), edge);
            if extent > 0. {
                assert_eq!(index.index_at_offset(edge), Some(i));
                assert_eq!(index.index_at_offset(edge + extent / 2.), Some(i));
            }
            edge += extent;
        }
        assert_eq!(index.total_extent(), edge);
        let edges = index.offsets_for_range(248..264);
        for (i, edge) in edges.into_iter().enumerate() {
            assert_eq!(edge, index.offset_for_index(248 + i));
        }
    };
    check(&expected);
    assert!(index.invalidate_extent(256));
    expected[256] = 300.;
    index.insert(507, 17);
    expected.splice(507..507, [300.; 17]);
    assert!(index.move_item(256, 259));
    let moved = expected.remove(256);
    expected.insert(259, moved);
    index.remove(14..24);
    expected.drain(14..24);
    check(&expected);
}

#[test]
fn dense_removals_keep_measurements_and_prefixes_across_reused_chunks() {
    const LEN: usize = 1_113;
    let index = MeasuredExtentIndex::new(LEN, 20.);
    assert!(index.set_alternating_unmeasured_estimate(20., 0.));
    let mut rows = vec![None; LEN];
    for (i, row) in rows.iter_mut().enumerate() {
        if i % 3 == 0 {
            let exact = if i % 2 == 0 {
                -0.
            } else {
                (i % 71) as f32 * 0.125
            };
            assert!(index.set_measured_extent(i, exact));
            *row = Some(exact);
        }
    }
    for range in [
        255..256,
        253..262,
        510..770,
        0..1,
        800..900,
        6..usize::MAX,
        0..6,
    ] {
        let start = rows.len().min(range.start);
        let end = rows.len().min(range.end);
        rows.drain(start..end);
        index.remove(range);
        assert_eq!(index.len(), rows.len());
        let mut edge = 0.;
        for (i, &value) in rows.iter().enumerate() {
            assert_eq!(
                index.measured_extent(i).map(f32::to_bits),
                value.map(f32::to_bits)
            );
            assert_eq!(index.offset_for_index(i), edge);
            let extent = value.unwrap_or(if i % 2 == 0 { 20. } else { 0. });
            if extent > 0. {
                assert_eq!(index.index_at_offset(edge + extent / 2.), Some(i));
            }
            edge += extent;
        }
        assert_eq!(index.total_extent(), edge);
    }
    assert!(index.is_empty());
}

#[test]
fn alternating_estimates_keep_prefixes_and_seeks_exact_after_parity_shifts() {
    let index = MeasuredExtentIndex::new(620, 48.);
    let mut actual = vec![None; 620];
    for (i, extent) in [(0, 5.), (253, 11.), (255, 10.), (256, 17.), (501, 22.)] {
        assert!(index.set_measured_extent(i, extent));
        actual[i] = Some(extent);
    }
    let metrics = index.metrics();
    assert!(index.set_alternating_unmeasured_estimate(50., 0.));
    assert!(!index.set_alternating_unmeasured_estimate(50., 0.));
    assert!(!index.set_alternating_unmeasured_estimate(0., 0.));
    assert_eq!(index.metrics(), metrics);
    assert_eq!(index.alternating_unmeasured_estimate(), Some((50., 0.)));

    let check = |sizes: &[Option<f32>], even, odd| {
        let mut running = 0.;
        for (slot, &actual) in sizes.iter().enumerate() {
            let size = actual.unwrap_or(if slot % 2 == 0 { even } else { odd });
            assert_eq!(index.offset_for_index(slot), running, "slot {slot}");
            if size > 0. {
                assert_eq!(index.index_at_offset(running + size / 2.), Some(slot));
            }
            running += size;
        }
        assert_eq!(index.total_extent(), running);
        for (i, extent) in index.offsets_for_range(245..272).into_iter().enumerate() {
            assert_eq!(extent, index.offset_for_index(245 + i));
        }
    };
    check(&actual, 50., 0.);
    assert!(index.invalidate_extent(255));
    actual[255] = None;
    assert!(index.set_measured_extent(509, 13.));
    actual[509] = Some(13.);
    check(&actual, 50., 0.);
    index.insert(251, 7);
    actual.splice(251..251, [None; 7]);
    let from = 508;
    let to = 262;
    assert!(index.move_item(from, to));
    let moved = actual.remove(from);
    actual.insert(to, moved);
    index.remove(3..14);
    actual.drain(3..14);
    check(&actual, 50., 0.);
    assert!(index.set_alternating_unmeasured_estimate(0., 23.));
    check(&actual, 0., 23.);
    assert!(index.set_unmeasured_estimate(25.));
    assert_eq!(index.alternating_unmeasured_estimate(), None);
    check(&actual, 25., 25.);
}

#[test]
fn distant_alternating_seek_never_records_unmeasured_rows() {
    let index = MeasuredExtentIndex::new(100_001, 48.);
    assert!(index.set_alternating_unmeasured_estimate(50., 0.));
    assert_eq!(index.measured_count(), 0);
    assert_eq!(index.offset_for_index(92_000), 2_300_000.);
    assert_eq!(index.index_at_offset(2_300_013.), Some(92_000));
    assert_eq!(index.metrics().extent_updates, 0);
}

#[test]
fn sparse_index_matches_dense_edits_and_zero_extent_boundaries() {
    let dense = MeasuredExtentIndex::new(620, 48.);
    let sparse = MeasuredExtentIndex::new_sparse(620, 48.);
    let check = || {
        assert_eq!(dense.len(), sparse.len());
        assert_eq!(dense.total_extent(), sparse.total_extent());
        assert_eq!(dense.measured_indices(), sparse.measured_indices());
        let count = dense.len();
        assert_eq!(
            dense.offsets_for_range(0..count),
            sparse.offsets_for_range(0..count)
        );
        for index in 0..count {
            let pixels = dense.offset_for_index(index);
            assert_eq!(
                dense.index_at_offset(pixels),
                sparse.index_at_offset(pixels)
            );
            assert_eq!(
                dense.index_at_offset(pixels + 1.),
                sparse.index_at_offset(pixels + 1.)
            );
        }
    };
    for index in [&dense, &sparse] {
        index.set_alternating_unmeasured_estimate(50., 0.);
        for (slot, extent) in [(0, 0.), (255, 14.), (256, 100.), (502, 32.)] {
            assert!(index.set_measured_extent(slot, extent));
        }
    }
    check();
    for index in [&dense, &sparse] {
        assert!(index.invalidate_extent(256));
        index.insert(250, 7);
        assert!(index.move_item(262, 517));
        index.remove(8..43);
        index.set_len(580);
    }
    check();
    for index in [&dense, &sparse] {
        assert!(index.set_unmeasured_estimate(27.));
    }
    check();
}

#[test]
fn window_edges_keep_full_precision_and_saturate_only_on_output() {
    for index in [
        MeasuredExtentIndex::new(520, 0.25),
        MeasuredExtentIndex::new_sparse(520, 0.25),
    ] {
        index.set_measured_extent(0, 16_777_216.);
        index.set_measured_extent(517, f32::MAX);
        index.set_measured_extent(518, f32::MAX);
        let edges = index.offsets_for_range(249..524);
        for (i, edge) in edges.into_iter().enumerate() {
            assert!(edge.is_finite());
            assert_eq!(edge, index.offset_for_index(i + 249));
        }
        assert_eq!(index.offsets_for_range(521..523), [f32::MAX; 3]);
    }
}

#[test]
fn sparse_tail_edits_keep_measurements_until_the_edit_reaches_them() {
    let index = MeasuredExtentIndex::new_sparse(4_000_000_000, 10.);
    index.set_alternating_unmeasured_estimate(10., 2.);
    index.set_measured_extent(2, 5.);
    index.set_measured_extent(6, 0.);
    let revision = index.structure_revision();
    index.set_len(7);
    assert_eq!(index.total_extent(), 31.);
    index.set_len(100);
    index.insert(7, 3);
    assert!(index.move_item(95, 7));
    index.remove(7..100);
    assert_eq!(index.structure_revision(), revision + 5);
    assert_eq!(index.measured_indices(), [2, 6]);
    assert_eq!(index.total_extent(), 45.);
    index.insert(6, 1);
    assert_eq!(index.measured_indices(), [2, 7]);
    assert!(index.move_item(7, 9));
    assert_eq!(index.measured_indices(), [2, 9]);
    index.set_len(9);
    assert_eq!(index.measured_indices(), [2]);
    index.set_len(100);
    assert_eq!(index.total_extent(), 595.);
}

#[test]
fn sparse_window_edges_follow_gaps_parity_and_the_trailing_clamp() {
    let index = MeasuredExtentIndex::new_sparse(32, 7.);
    index.set_alternating_unmeasured_estimate(7., 0.);
    for row in [0, 2, 11, 12, 17, 31] {
        index.set_measured_extent(row, 1.5);
    }
    for range in [1..6, 11..12, 12..18, 17..17, 18..36, 32..35, 42..46] {
        let expected: Vec<_> = (range.start..=range.end)
            .map(|row| index.offset_for_index(row))
            .collect();
        assert_eq!(index.offsets_for_range(range), expected);
    }
}

#[test]
fn sparse_prefix_growth_preserves_prior_measurements_and_unmeasured_seeks() {
    let dense = MeasuredExtentIndex::new(2051, 8.);
    let sparse = MeasuredExtentIndex::new_sparse(2051, 8.);
    for index in [&dense, &sparse] {
        index.set_alternating_unmeasured_estimate(8., 0.);
    }
    for (row, height) in [(0, 5.), (1, 4.), (63, 3.), (128, 0.), (7, 2.), (2049, 5.)] {
        for index in [&dense, &sparse] {
            assert!(index.set_measured_extent(row, height));
        }
        for i in 0..=dense.len() {
            let edge = dense.offset_for_index(i);
            assert_eq!(sparse.offset_for_index(i), edge);
            assert_eq!(sparse.index_at_offset(edge), dense.index_at_offset(edge));
        }
    }
}

#[test]
fn sparse_tree_handles_a_final_row_beyond_the_largest_power_of_two() {
    let index = MeasuredExtentIndex::new_sparse(usize::MAX, f32::MIN_POSITIVE);
    assert!(index.set_measured_extent(0, 3.));
    assert!(index.set_measured_extent(usize::MAX - 1, 5.));
    assert_eq!(index.total_extent(), 8.);
    assert_eq!(index.index_at_offset(4.), Some(usize::MAX - 1));
    assert!(index.invalidate_extent(usize::MAX - 1));
    assert_eq!(index.total_extent(), 3.);
}

#[test]
fn a_sparse_four_billion_slot_range_only_enumerates_real_measurements() {
    let index = MeasuredExtentIndex::new_sparse(4_000_000_000, 50.);
    assert_eq!(index.len(), 4_000_000_000);
    assert!(index.total_extent() >= 199_999_900_000.);
    assert_eq!(index.measured_count(), 0);
    assert_eq!(index.index_at_offset(100_000_016.), Some(2_000_000));
    assert!(index.set_measured_extent(2_000_000, 100.));
    assert_eq!(index.index_at_offset(100_000_080.), Some(2_000_000));
    assert_eq!(index.measured_indices(), [2_000_000]);
    assert_eq!(
        (
            index.metrics().enumeration_chunks,
            index.metrics().enumeration_slots
        ),
        (0, 1)
    );
    index.set_len(100);
    assert_eq!(index.total_extent(), 5000.);
    assert_eq!(index.measured_count(), 0);
}

#[test]
fn rows_past_the_end_of_two_uneven_chunks_are_out_of_range() {
    // 300 rows fill one chunk and part of a second. Inserting at the front
    // grows the first chunk, so neither chunk is full: two uneven chunks,
    // a power-of-two chunk count, looked up through the count tree.
    let index = MeasuredExtentIndex::new(300, 20.);
    index.insert(0, 10);
    assert_eq!(index.len(), 310);
    assert!(index.set_measured_extent(309, 30.));
    assert_eq!(index.measured_extent(309), Some(30.));
    for past in [310, 311, 360, 1_000] {
        assert_eq!(index.measured_extent(past), None, "row {past}");
        assert!(!index.set_measured_extent(past, 30.), "row {past}");
        assert!(!index.invalidate_extent(past), "row {past}");
    }
    assert_eq!(index.len(), 310);
}

#[test]
fn dense_measurements_preserve_all_finite_values_and_reject_nonfinite_samples() {
    let index = MeasuredExtentIndex::new(520, 12.);
    for (slot, extent) in [
        (0, -0.0_f32),
        (255, f32::from_bits(1)),
        (256, 0.),
        (519, f32::MAX),
    ] {
        assert!(index.set_measured_extent(slot, extent));
        assert_eq!(
            index.measured_extent(slot).unwrap().to_bits(),
            extent.to_bits()
        );
        for rejected in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.] {
            assert!(!index.set_measured_extent(slot, rejected));
            assert_eq!(
                index.measured_extent(slot).unwrap().to_bits(),
                extent.to_bits()
            );
        }
    }
    assert_eq!(index.measured_indices(), [0, 255, 256, 519]);
    assert!(index.move_item(255, 257));
    assert_eq!(index.measured_extent(257).unwrap().to_bits(), 1);
    assert_eq!(index.measured_extent(255), Some(0.));
    assert_eq!(index.measured_extent(256), None);
    assert!(index.invalidate_extent(255));
    assert!(!index.invalidate_extent(255));
    assert_eq!(index.measured_indices(), [0, 257, 519]);
    assert!(index.set_measured_extent(255, 0.));
    assert_eq!(index.measured_count(), 4);
}

#[test]
fn edits_of_non_uniform_chunks_match_a_vector_of_rows() {
    // Interior insertions leave chunks of uneven length; removals and moves
    // then edit those chunks in place.
    let index = MeasuredExtentIndex::new(1_500, 20.);
    assert!(index.set_alternating_unmeasured_estimate(20., 3.));
    let mut rows: Vec<Option<f32>> = vec![None; 1_500];
    for i in (0..1_500).step_by(5) {
        let exact = (i % 37) as f32 * 0.5;
        assert!(index.set_measured_extent(i, exact));
        rows[i] = Some(exact);
    }
    let check = |rows: &[Option<f32>]| {
        assert_eq!(index.len(), rows.len());
        let mut edge = 0.;
        for (i, &value) in rows.iter().enumerate() {
            assert_eq!(
                index.measured_extent(i).map(f32::to_bits),
                value.map(f32::to_bits),
                "row {i}"
            );
            assert_eq!(index.offset_for_index(i), edge, "row {i}");
            let extent = value.unwrap_or(if i % 2 == 0 { 20. } else { 3. });
            if extent > 0. {
                assert_eq!(index.index_at_offset(edge + extent / 2.), Some(i));
            }
            edge += extent;
        }
        assert_eq!(index.total_extent(), edge);
    };
    // A deterministic mix of edits, each followed by a full comparison.
    let mut seed = 0x2545_f491_u32;
    let mut next = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % bound
    };
    for step in 0..120 {
        let len = rows.len();
        match step % 4 {
            0 => {
                let at = next(len + 1);
                let count = 1 + next(700);
                index.insert(at, count);
                rows.splice(at..at, std::iter::repeat_n(None, count));
            }
            1 => {
                let start = next(len);
                let end = (start + 1 + next(600)).min(len);
                index.remove(start..end);
                rows.drain(start..end);
            }
            _ => {
                let (from, to) = (next(len), next(len));
                assert_eq!(index.move_item(from, to), from != to);
                if from != to {
                    let row = rows.remove(from);
                    rows.insert(to, row);
                }
            }
        }
        check(&rows);
    }
}

#[test]
fn inserting_more_than_a_chunk_inside_one_keeps_the_rows_after_it_in_order() {
    for (at, count) in [(5, 300), (100, 257), (250, 1_000), (0, 513)] {
        let index = MeasuredExtentIndex::new(600, 20.);
        let mut rows: Vec<Option<f32>> = vec![None; 600];
        for i in [4, 5, 10, 100, 255, 256, 300, 599] {
            let exact = 1. + i as f32;
            assert!(index.set_measured_extent(i, exact));
            rows[i] = Some(exact);
        }
        index.insert(at, count);
        rows.splice(at..at, std::iter::repeat_n(None, count));
        assert_eq!(index.len(), rows.len());
        let mut edge = 0.;
        for (i, &value) in rows.iter().enumerate() {
            assert_eq!(
                index.measured_extent(i),
                value,
                "row {i} after inserting {count} at {at}"
            );
            assert_eq!(index.offset_for_index(i), edge, "row {i}");
            edge += value.unwrap_or(20.);
        }
        assert_eq!(index.total_extent(), edge);
    }
}

/// Edits in a fixed pseudorandom order against a plain list of rows. Most rows
/// are never measured, as in a feed whose start the reader looks at.
#[test]
fn repeated_prepends_and_edits_match_a_plain_list() {
    let mut random = 7_u32;
    let mut below = |limit: usize| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) as usize % limit
    };
    // Whole chunks of rows that nobody measured are shared, also between
    // indexes: an edit of one must not show in the other.
    let untouched = MeasuredExtentIndex::new(2_048, 24.);
    let index = MeasuredExtentIndex::new(2_048, 24.);
    let mut rows = vec![None; 2_048];
    for step in 0..600 {
        match below(8) {
            0..4 => {
                index.insert(0, 1);
                rows.insert(0, None);
            }
            4 => {
                let (at, count) = (below(rows.len()), 1 + below(300));
                index.insert(at, count);
                rows.splice(at..at, vec![None; count]);
            }
            5 => {
                let start = below(rows.len());
                let end = (start + 1 + below(300)).min(rows.len());
                index.remove(start..end);
                rows.drain(start..end);
            }
            6 => {
                let (from, to) = (below(rows.len()), below(rows.len()));
                assert_eq!(index.move_item(from, to), from != to);
                let moved = rows.remove(from);
                rows.insert(to, moved);
            }
            _ => {
                let at = below(rows.len());
                index.invalidate_extent(at);
                rows[at] = None;
            }
        }
        for row in 0..12.min(rows.len()) {
            let extent = 20. + ((row + step) % 9) as f32 * 0.25;
            index.set_measured_extent(row, extent);
            rows[row] = Some(extent);
        }
        assert_eq!(index.len(), rows.len());
        assert_eq!(index.measured_count(), rows.iter().flatten().count());
        let mut edge = 0_f64;
        for (row, &extent) in rows.iter().enumerate() {
            assert_eq!(index.measured_extent(row), extent);
            if row % 37 == 0 {
                assert_eq!(index.offset_for_index(row), edge as f32);
                assert_eq!(index.index_at_offset(edge as f32 + 1.), Some(row));
            }
            edge += f64::from(extent.unwrap_or(24.));
        }
        assert_eq!(index.total_extent(), edge as f32);
    }
    assert_eq!(untouched.measured_count(), 0);
    assert_eq!(untouched.total_extent(), 2_048. * 24.);
}

#[test]
fn rows_nobody_measured_take_little_memory() {
    use incular_tests::alloc::LIVE;
    use std::sync::atomic::Ordering::Relaxed;

    const ROWS: isize = 1_000_000;
    let before = LIVE.load(Relaxed);
    let index = MeasuredExtentIndex::new(ROWS as usize, 24.);
    let unmeasured = LIVE.load(Relaxed) - before;
    // One slot per row took four bytes.
    assert!(unmeasured < ROWS / 2, "{unmeasured} bytes");
    for row in 500_000..500_020 {
        index.set_measured_extent(row, 30.);
    }
    let measured = LIVE.load(Relaxed) - before - unmeasured;
    assert!(measured < 4_096, "{measured} bytes for twenty rows");
    assert_eq!(index.offset_for_index(500_020), 500_000. * 24. + 600.);
}
