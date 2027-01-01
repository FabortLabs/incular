use super::*;

/// `pack` appends exactly the bytes of its instances, in order, and keeps
/// what earlier batches of the same stream packed.
#[test]
fn packed_instances_follow_the_bytes_already_in_the_stream() {
    let mut stream = Vec::new();
    let mut expected: Vec<u8> = Vec::new();
    // Two strides share one stream, as both kinds of rounded rectangle do,
    // and batches can be empty.
    for batch in 0..5_u32 {
        let small: Vec<[u32; 5]> = (0..batch).map(|i| [batch, i, !i, 7, u32::MAX]).collect();
        let large: Vec<[f32; 20]> = (0..batch * 3)
            .map(|i| [i as f32 + 0.25 * batch as f32; 20])
            .collect();
        pack(&mut stream, small.iter().copied());
        pack(&mut stream, large.iter().copied());
        expected.extend_from_slice(bytemuck::cast_slice(&small));
        expected.extend_from_slice(bytemuck::cast_slice(&large));
        assert_eq!(stream, expected);
    }
}

/// A cleared stream holds the last frame's bytes in its spare capacity.
#[test]
fn a_reused_stream_shows_nothing_of_its_earlier_bytes() {
    let mut stream = vec![0xff; 4096];
    stream.clear();
    pack(&mut stream, [[1_u32, 2], [3, 4]].into_iter());
    assert_eq!(stream, bytemuck::cast_slice::<u32, u8>(&[1, 2, 3, 4]));
}

/// An iterator may hold fewer instances than it promised: only what was
/// written counts.
#[test]
fn a_short_iterator_adds_only_what_it_yields() {
    struct Short(std::vec::IntoIter<u32>);
    impl Iterator for Short {
        type Item = u32;
        fn next(&mut self) -> Option<u32> {
            self.0.next()
        }
    }
    impl ExactSizeIterator for Short {
        fn len(&self) -> usize {
            100
        }
    }
    let mut stream = vec![9; 4];
    pack(&mut stream, Short(vec![1, 2].into_iter()));
    assert_eq!(
        stream,
        bytemuck::cast_slice::<u32, u8>(&[0x0909_0909, 1, 2])
    );
}
