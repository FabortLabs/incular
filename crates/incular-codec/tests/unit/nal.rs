use crate::{
    VideoCodec, VideoFormat,
    bitstream::{Headers, Unpacker, headers, is_parameter_set, sequence, units},
};
use proptest::prelude::*;

fn list(packet: &[u8]) -> Vec<&[u8]> {
    units(packet).collect()
}

#[test]
fn start_codes_of_both_lengths_split_a_packet() {
    let packet = [
        0, 0, 0, 1, 9, 0x10, 0, 0, 1, 0x67, 1, 0, 0, 0, 0, 1, 0x68, 2, 0, 5, 0, 0,
    ];
    assert_eq!(
        list(&packet),
        [&[9, 0x10][..], &[0x67, 1], &[0x68, 2, 0, 5]]
    );
    assert_eq!(list(&[0, 0, 1, 7]), [[7]]);
}

#[test]
fn packets_without_units_have_none() {
    for packet in [
        &[][..],
        &[0, 0],
        &[0, 0, 1],
        &[0, 0, 0, 0, 1, 0, 0, 1],
        &[1, 2, 3, 4],
    ] {
        assert_eq!(list(packet), Vec::<&[u8]>::new(), "{packet:?}");
    }
    // What stands in front of the first start code belongs to no unit.
    assert_eq!(list(&[5, 6, 0, 0, 1, 7]), [[7]]);
}

#[test]
fn parameter_sets_are_told_apart() {
    for (codec, heads) in [
        (VideoCodec::H264, &[0x67, 0x27, 0x68][..]),
        (VideoCodec::H265, &[0x40, 0x42, 0x44]),
    ] {
        assert!(
            heads
                .iter()
                .all(|head| is_parameter_set(codec, &[*head, 1]))
        );
        assert!(!is_parameter_set(codec, &[0x65, 1]) && !is_parameter_set(codec, &[]));
    }
}

/// The `avcC` box of a file that x264 made.
const AVCC: &[u8] = &[
    0x01, 0x64, 0x00, 0x28, 0xff, 0xe1, 0x00, 0x1b, 0x67, 0x64, 0x00, 0x28, 0xac, 0xd9, 0x40, 0x78,
    0x02, 0x27, 0xe5, 0xc0, 0x44, 0x00, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x3c,
    0x60, 0xc6, 0x58, 0x01, 0x00, 0x06, 0x68, 0xeb, 0xe3, 0xcb, 0x22, 0xc0, 0xfd, 0xf8, 0xf8, 0x00,
];

/// The `hvcC` box of a file that x265 made.
const HVCC: &[u8] = &[
    0x01, 0x01, 0x60, 0x00, 0x00, 0x00, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0xf0, 0x00, 0xfc,
    0xfd, 0xf8, 0xf8, 0x00, 0x00, 0x0f, 0x03, 0x20, 0x00, 0x01, 0x00, 0x18, 0x40, 0x01, 0x0c, 0x01,
    0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00,
    0x78, 0x95, 0x98, 0x09, 0x21, 0x00, 0x01, 0x00, 0x2a, 0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00,
    0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x78, 0xa0, 0x03, 0xc0, 0x80, 0x10,
    0xe5, 0x96, 0x56, 0x69, 0x24, 0xca, 0xf0, 0x16, 0x80, 0x80, 0x00, 0x00, 0x03, 0x00, 0x80, 0x00,
    0x00, 0x0f, 0x04, 0x22, 0x00, 0x01, 0x00, 0x07, 0x44, 0x01, 0xc1, 0x72, 0xb4, 0x62, 0x40,
];

fn unpacker(codec: VideoCodec, description: &[u8]) -> Unpacker {
    let format = VideoFormat::new(codec).description(description);
    Unpacker::new(&format).unwrap()
}

#[test]
fn a_packet_tells_what_it_has_of_the_headers() {
    let packet = |units: &[&[u8]]| [&[0, 0, 1][..], &units.join(&[0, 0, 1][..])].concat();
    let h264 = |units: &[&[u8]]| headers(VideoCodec::H264, &packet(units));
    assert_eq!(h264(&[&[0x67, 1], &[0x68, 1]]), Headers::Only);
    assert_eq!(h264(&[&[0x67, 1], &[0x68, 1], &[0x65, 1]]), Headers::Fine);
    assert_eq!(h264(&[&[9, 0x10], &[0x65, 1]]), Headers::Missing);
    assert_eq!(h264(&[&[0x41, 1]]), Headers::Fine);
    let h265 = |units: &[&[u8]]| headers(VideoCodec::H265, &packet(units));
    assert_eq!(h265(&[&[0x40, 1], &[0x42, 1], &[0x44, 1]]), Headers::Only);
    assert_eq!(h265(&[&[0x26, 1]]), Headers::Missing);
    assert_eq!(h265(&[&[0x02, 1]]), Headers::Fine);
    assert_eq!(headers(VideoCodec::Vp9, &[1, 2]), Headers::Fine);
}

/// Units as MP4 holds them.
fn packed(units: &[&[u8]]) -> Vec<u8> {
    let length = |unit: &[u8]| (unit.len() as u32).to_be_bytes();
    let units = units.iter().map(|unit| [&length(unit)[..], unit].concat());
    units.collect::<Vec<_>>().concat()
}

#[test]
fn a_key_frame_of_a_file_gets_the_headers_of_the_file() {
    for (codec, description, key, other, heads) in [
        (
            VideoCodec::H264,
            AVCC,
            [0x65, 1],
            [0x41, 1],
            &[0x67, 0x68][..],
        ),
        (
            VideoCodec::H265,
            HVCC,
            [0x28, 1],
            [0x02, 1],
            &[0x40, 0x42, 0x44],
        ),
    ] {
        let unpacker = unpacker(codec, description);
        let unpacked = unpacker.unpack(&packed(&[&key])).unwrap().unwrap();
        let units = list(&unpacked);
        let found: Vec<u8> = units.iter().map(|unit| unit[0]).collect();
        assert_eq!(found, [heads, &key[..1]].concat());
        assert!(sequence(codec, &unpacked).is_some());

        let unpacked = unpacker.unpack(&packed(&[&other])).unwrap().unwrap();
        assert_eq!(list(&unpacked), [other]);
        assert!(sequence(codec, &unpacked).is_none());
    }
}

#[test]
fn headers_in_the_packet_win() {
    let own = &AVCC[8..35];
    let packet = packed(&[own, &AVCC[38..44], &[0x65, 1]]);
    let unpacked = unpacker(VideoCodec::H264, AVCC).unpack(&packet);
    let unpacked = unpacked.unwrap().unwrap();
    assert_eq!(list(&unpacked), [own, &AVCC[38..44], &[0x65, 1]]);
}

#[test]
fn short_lengths_and_broken_packets() {
    let mut description = AVCC.to_vec();
    description[4] = 0xfd;
    let unpacker = unpacker(VideoCodec::H264, &description);
    let unpacked = unpacker
        .unpack(&[0, 2, 0x41, 1, 0, 1, 0x06])
        .unwrap()
        .unwrap();
    assert_eq!(list(&unpacked), [&[0x41, 1][..], &[0x06]]);
    assert!(unpacker.unpack(&[0, 3, 0x41]).is_err());
    assert!(unpacker.unpack(&[0]).is_err());
}

#[test]
fn packets_without_a_description_stay_as_they_are() {
    for format in [
        VideoFormat::new(VideoCodec::H264),
        VideoFormat::new(VideoCodec::Vp9).description([1, 2, 3]),
    ] {
        let unpacker = Unpacker::new(&format).unwrap();
        assert_eq!(unpacker.unpack(&[1, 2, 3]), Ok(None));
    }
}

#[test]
fn half_a_description_is_an_error() {
    for (codec, description, end) in [
        (VideoCodec::H264, AVCC, 44),
        (VideoCodec::H265, HVCC, HVCC.len()),
    ] {
        for length in 0..end {
            let format = VideoFormat::new(codec).description(&description[..length]);
            assert!(Unpacker::new(&format).is_err(), "{codec:?} {length}");
        }
    }
    // Annex B in the place of a description, as some files have it.
    let format = VideoFormat::new(VideoCodec::H264).description([0, 0, 0, 1, 0x67]);
    assert!(Unpacker::new(&format).is_err());
}

proptest! {
    #[test]
    fn units_come_back_from_annex_b(
        units in prop::collection::vec(prop::collection::vec(1_u8.., 1..20), 1..6),
        long in any::<bool>(),
    ) {
        let start: &[u8] = if long { &[0, 0, 0, 1] } else { &[0, 0, 1] };
        let packet: Vec<u8> = units.iter().flat_map(|unit| [start, unit].concat()).collect();
        prop_assert_eq!(list(&packet), units);
    }

    #[test]
    fn any_bytes_can_be_split(packet in prop::collection::vec(0_u8..4, 0..200)) {
        for unit in units(&packet) {
            prop_assert!(!unit.is_empty() && unit.last() != Some(&0));
        }
    }

    #[test]
    fn any_description_and_packet_can_be_read(
        mut description in prop::collection::vec(any::<u8>(), 0..80),
        packet in prop::collection::vec(any::<u8>(), 0..80),
        is_newer in any::<bool>(),
    ) {
        if let Some(version) = description.first_mut() {
            *version = 1;
        }
        let codec = if is_newer { VideoCodec::H265 } else { VideoCodec::H264 };
        if let Ok(unpacker) = Unpacker::new(&VideoFormat::new(codec).description(description)) {
            _ = unpacker.unpack(&packet);
        }
    }
}
