use super::Bits;

#[test]
fn numbers_cross_bytes_and_end() {
    let mut bits = Bits::new(&[0b1010_0101, 0xff]);
    assert_eq!(bits.number(3), Some(0b101));
    assert_eq!(bits.number(6), Some(0b00_1011));
    assert_eq!(bits.number(0), Some(0));
    assert_eq!(bits.number(7), Some(127));
    assert_eq!(bits.bit(), None);

    let mut bits = Bits::new(&[0xff; 4]);
    assert_eq!(bits.number(32), Some(u32::MAX));
    let mut bits = Bits::new(&[0xff]);
    bits.skip(100);
    assert_eq!(bits.bit(), None);
}

#[test]
fn exp_golomb_as_the_standard_lists_it() {
    // 1, 010, 011, 00100, 00101, 00110, 00111, then padding.
    let bytes = [0b1010_0110, 0b0100_0010, 0b1001_1000, 0b1110_0000];
    let mut bits = Bits::new(&bytes);
    for number in 0..7 {
        assert_eq!(bits.golomb(), Some(number));
    }
    let mut bits = Bits::new(&bytes);
    for number in [0, 1, -1, 2, -2, 3, -3] {
        assert_eq!(bits.signed_golomb(), Some(number));
    }
}

#[test]
fn exp_golomb_at_its_ends() {
    // 31 zeros and then only ones is the largest there is.
    let largest = [0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff];
    assert_eq!(Bits::new(&largest).golomb(), Some(u32::MAX - 1));
    assert_eq!(Bits::new(&largest).signed_golomb(), Some(-i32::MAX));
    assert_eq!(Bits::new(&largest[..7]).golomb(), None);
    // More zeros, or nothing but zeros.
    assert_eq!(
        Bits::new(&[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff]).golomb(),
        None
    );
    assert_eq!(Bits::new(&[0; 3]).golomb(), None);
}

#[test]
fn a_nal_unit_loses_only_its_guards() {
    let mut bits = Bits::of_nal(&[0, 0, 3, 1, 0, 0, 3, 0, 0, 3, 3, 0, 3]);
    let bytes: Vec<u8> = std::iter::from_fn(|| bits.byte()).collect();
    assert_eq!(bytes, [0, 0, 1, 0, 0, 0, 0, 3, 0, 3]);
}
