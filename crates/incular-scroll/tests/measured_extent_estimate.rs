use incular_scroll::MeasuredExtentIndex;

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
